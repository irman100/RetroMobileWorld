//! Detached **evidence-gated** clock-domain control, not a fitted WLAN target.
//! Sources: Broadcom BCM4329 4329-DS105-R p.59, and GPL-published legacy
//! SDIO/gSPI CHIPCLKCSR register facts, including revision-8 bit reversal.
//! No conversion from emulator ticks or guest wait literals; no automatic
//! readiness on a timer, IRQ assertion, fabricated clock value, chip ID or
//! target attachment. Time and physical events enter only as explicit inputs.

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum InitialClockState { ColdUnprogrammed, RetainedUnknown }
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum AvailabilityOrder { AlpBit6HtBit7, Rev8AlpBit7HtBit6 }
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum CrystalEvidence { Unknown, ConditionalDatasheetAssumption, ObservedStable }
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Availability {
    Unknown,
    ConditionalOffBeforeColdFrequencyProgramming,
    ConditionalAlpFromAssumedCrystal,
    ConditionalAlpFromObservedCrystal,
    ConditionalHtFromObservedPllLock,
}
impl Availability {
    fn known(self)->Option<bool> {match self {
        Self::Unknown=>None,Self::ConditionalOffBeforeColdFrequencyProgramming=>Some(false),
        _=>Some(true),
    }}
}

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Gate { Unknown, MatchConditional, RejectConditional }
/// Availability mask ONLY (bits 6/7), never a complete F1 register/status
/// or physical sample. The guest actually consumes these two unknown bits.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct ClockKnowledge {
    pub known_mask:u8,
    pub known_value:u8,
    pub alp:Availability,
    pub ht:Availability,
}
impl ClockKnowledge {
    /// Original RM-614 parser compares both availability bits with 0x40.
    /// Match is only a conditional prediction of that comparison, not boot.
    pub fn rm614_gate(self)->Gate {
        let mask=self.known_mask&0xc0;
        let value=self.known_value&mask;
        if (value^(0x40&mask))!=0 {Gate::RejectConditional}
        else if mask==0xc0 {Gate::MatchConditional}
        else {Gate::Unknown}
    }
}

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum ModelError {
    NotPowered,WrongSignature,TimeWentBackwards,NoSignature,
    WakeNotRequested,MinimumWaitNotMet,NoCrystalEvidence,
    NoAcceptedRequest,FrequencyNotProgrammed,InvalidRequest,
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Stage {
    Off,ResetUnconfirmed,WakeAndSignatureGate,MinimumWait,
    AwaitCrystalEvidence,AwaitFrequencyProgramming,AwaitPllEvidence,
    ConditionalClockEvidenceComplete,
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct RequestIntent {
    /// Verified requested control bits, not proven readback/availability.
    pub value:u8,
    pub accepted_in_control:bool,
}

/// Only an explicit conditional research instance. An accepted write in
/// this object means a caller has separately established/assumed that
/// *transaction* succeeded; the caller must not infer it from F0 status
/// or constructed F1 command, or use it as a guest-ready shortcut.
pub struct ClockDomain {
    initial:InitialClockState,
    order:AvailabilityOrder,
    now_us:u64,
    powered:bool,
    signature_at_us:Option<u64>,
    wake_intent:bool,
    request:Option<RequestIntent>,
    crystal:CrystalEvidence,
    frequency_programmed:bool,
    pll_lock_observed:bool,
}
impl ClockDomain {
    pub fn new(initial:InitialClockState,order:AvailabilityOrder)->Self {
        Self{initial,order,now_us:0,powered:false,signature_at_us:None,wake_intent:false,
            request:None,crystal:CrystalEvidence::Unknown,frequency_programmed:false,pll_lock_observed:false}
    }
    pub fn set_power(&mut self,on:bool) {
        if self.powered==on{return}
        // No stale observation crosses a logical power session, even in
        // the retained-state hypothesis (it remains unknown, not ready).
        *self=Self::new(self.initial,self.order);self.powered=on;
    }
    /// Explicit physical/hypothetical elapsed time only. Advancing it never
    /// changes the crystal/PLL observation or sets any ready bit.
    pub fn set_elapsed_us(&mut self,elapsed:u64)->Result<(),ModelError>{
        if !self.powered{return Err(ModelError::NotPowered)}
        if elapsed<self.now_us {return Err(ModelError::TimeWentBackwards)}
        self.now_us=elapsed;Ok(())
    }
    /// Documented prerequisite: test-register signature establishes out-of-
    /// reset within the selected candidate hypothesis. A scratch test value
    /// is not a measured event in the real phone.
    pub fn record_test_signature(&mut self,value:u32)->Result<(),ModelError>{
        if !self.powered{return Err(ModelError::NotPowered)}
        if value!=0xfeed_bead{return Err(ModelError::WrongSignature)}
        if self.signature_at_us.is_none(){self.signature_at_us=Some(self.now_us)}
        Ok(())
    }
    /// Host may construct this before a verified signature (as in the owner
    /// guest), but neither the request nor its write asserts readiness.
    pub fn record_wake_intent(&mut self)->Result<(),ModelError>{
        if !self.powered{return Err(ModelError::NotPowered)}
        self.wake_intent=true;Ok(())
    }
    /// Minimum wait from the *first verified test signature*. Page 59 says
    /// a little over 8ms; equality is deliberately not sufficient.
    pub fn minimum_wait_elapsed(&self)->bool{
        self.powered&&self.signature_at_us.is_some_and(|at|self.now_us.saturating_sub(at)>8_000)
    }
    fn wake_and_signature(&self)->Result<(),ModelError>{
        if !self.powered{return Err(ModelError::NotPowered)}
        if self.signature_at_us.is_none(){return Err(ModelError::NoSignature)}
        if !self.wake_intent{return Err(ModelError::WakeNotRequested)}
        Ok(())
    }
    /// Record the exact constructed F1 clock-control request. Neither this
    /// intent nor F0 completion proves the F1 write completed.
    pub fn record_request_intent(&mut self,address:u32,value:u8)->Result<(),ModelError>{
        self.wake_and_signature()?;
        if address!=0x1000e||value!=0x1b{return Err(ModelError::InvalidRequest)}
        self.request=Some(RequestIntent{value,accepted_in_control:false});Ok(())
    }
    /// Explicit *conditional* acceptance for a detached trial. The actual
    /// F1 transaction's status is unresolved, so never call this on its
    /// mere constructor or on elapsed time.
    pub fn accept_request_for_control(&mut self)->Result<(),ModelError>{
        self.wake_and_signature()?;
        let Some(request)=self.request.as_mut() else{return Err(ModelError::NoAcceptedRequest)};
        request.accepted_in_control=true;Ok(())
    }
    pub fn request(&self)->Option<RequestIntent>{self.request}
    fn accepted(&self)->bool{self.request.is_some_and(|r|r.accepted_in_control)}
    /// Alternative documented crystal-startup assumption. This explicit
    /// action is not automatically called by the timer, and is not proof of
    /// oscillator behavior in RM-614. Its provenance is retained.
    pub fn assume_crystal_stable_for_control(&mut self)->Result<(),ModelError>{
        self.wake_and_signature()?;
        if !self.minimum_wait_elapsed(){return Err(ModelError::MinimumWaitNotMet)}
        if self.crystal==CrystalEvidence::Unknown {
            self.crystal=CrystalEvidence::ConditionalDatasheetAssumption;
        }
        Ok(())
    }
    /// Explicit externally observed or test-scenario event. Do not call
    /// merely because a timer fired or the guest wants a ready bit.
    pub fn record_crystal_observation(&mut self)->Result<(),ModelError>{
        self.wake_and_signature()?;
        self.crystal=CrystalEvidence::ObservedStable;Ok(())
    }
    pub fn crystal_evidence(&self)->CrystalEvidence{self.crystal}
    /// Record independently established frequency-programming event only.
    /// No frequency value or physical completion is guessed.
    pub fn record_frequency_programming(&mut self)->Result<(),ModelError>{
        self.wake_and_signature()?;
        if !self.minimum_wait_elapsed(){return Err(ModelError::MinimumWaitNotMet)}
        if self.crystal==CrystalEvidence::Unknown{return Err(ModelError::NoCrystalEvidence)}
        self.frequency_programmed=true;Ok(())
    }
    /// PLL lock has no exact documented deadline for this board. It must be
    /// an explicit independently established event, never a delayed toggle.
    pub fn record_pll_lock_observation(&mut self)->Result<(),ModelError>{
        self.wake_and_signature()?;
        if !self.accepted(){return Err(ModelError::NoAcceptedRequest)}
        if self.crystal==CrystalEvidence::Unknown{return Err(ModelError::NoCrystalEvidence)}
        if self.initial==InitialClockState::ColdUnprogrammed&&!self.frequency_programmed {
            return Err(ModelError::FrequencyNotProgrammed)
        }
        self.pll_lock_observed=true;Ok(())
    }
    pub fn stage(&self)->Stage{
        if !self.powered{Stage::Off}
        else if self.signature_at_us.is_none(){Stage::ResetUnconfirmed}
        else if !self.wake_intent{Stage::WakeAndSignatureGate}
        else if !self.minimum_wait_elapsed(){Stage::MinimumWait}
        else if self.crystal==CrystalEvidence::Unknown{Stage::AwaitCrystalEvidence}
        else if self.initial==InitialClockState::ColdUnprogrammed&&!self.frequency_programmed{Stage::AwaitFrequencyProgramming}
        else if !self.pll_lock_observed{Stage::AwaitPllEvidence}
        else{Stage::ConditionalClockEvidenceComplete}
    }
    pub fn knowledge(&self)->Option<ClockKnowledge>{
        if self.wake_and_signature().is_err(){return None}
        // Do not claim even ALP based solely on a host request. The
        // conditional scenario must accept the F1 transaction AND carry an
        // explicit crystal evidence/assumption. No clock-read data is sent.
        let alp=if self.accepted(){match self.crystal{
            CrystalEvidence::Unknown=>Availability::Unknown,
            CrystalEvidence::ConditionalDatasheetAssumption=>Availability::ConditionalAlpFromAssumedCrystal,
            CrystalEvidence::ObservedStable=>Availability::ConditionalAlpFromObservedCrystal,
        }}else{Availability::Unknown};
        let ht=if self.pll_lock_observed{Availability::ConditionalHtFromObservedPllLock}
            else if self.initial==InitialClockState::ColdUnprogrammed&&!self.frequency_programmed{
                // Cold-only documented precondition: PLL not turned on
                // until initial crystal-frequency programming. Not valid
                // for a retained/unknown starting state.
                Availability::ConditionalOffBeforeColdFrequencyProgramming
            }else{Availability::Unknown};
        let (ab,hb)=match self.order{
            AvailabilityOrder::AlpBit6HtBit7=>(0x40,0x80),
            AvailabilityOrder::Rev8AlpBit7HtBit6=>(0x80,0x40),
        };
        let mut k=ClockKnowledge{known_mask:0,known_value:0,alp,ht};
        for (a,bit) in [(alp,ab),(ht,hb)]{
            if let Some(value)=a.known(){k.known_mask|=bit;if value{k.known_value|=bit}}
        }
        Some(k)
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    fn started(initial:InitialClockState,order:AvailabilityOrder)->ClockDomain{
        let mut d=ClockDomain::new(initial,order);
        d.set_power(true);d.record_wake_intent().unwrap();
        d.record_test_signature(0xfeed_bead).unwrap();
        d.record_request_intent(0x1000e,0x1b).unwrap();d
    }
    #[test]
    fn time_alone_never_makes_alp_or_pll_ready(){
        let mut d=started(InitialClockState::ColdUnprogrammed,AvailabilityOrder::AlpBit6HtBit7);
        d.accept_request_for_control().unwrap();
        d.set_elapsed_us(8000).unwrap();
        assert!(!d.minimum_wait_elapsed());assert_eq!(d.stage(),Stage::MinimumWait);
        assert_eq!(d.assume_crystal_stable_for_control(),Err(ModelError::MinimumWaitNotMet));
        d.set_elapsed_us(8001).unwrap();assert!(d.minimum_wait_elapsed());
        d.set_elapsed_us(1_000_000).unwrap();assert_eq!(d.stage(),Stage::AwaitCrystalEvidence);
        let k=d.knowledge().unwrap();assert_eq!((k.known_mask,k.known_value),(0x80,0));
        assert_eq!(k.rm614_gate(),Gate::Unknown);
        assert_eq!(d.record_frequency_programming(),Err(ModelError::NoCrystalEvidence));
    }
    #[test]
    fn conditional_alp_only_matches_exact_native_branch_in_one_bit_order(){
        for (order,expected,gate) in [
            (AvailabilityOrder::AlpBit6HtBit7,0x40,Gate::MatchConditional),
            (AvailabilityOrder::Rev8AlpBit7HtBit6,0x80,Gate::RejectConditional),
        ]{
            let mut d=started(InitialClockState::ColdUnprogrammed,order);
            d.set_elapsed_us(8001).unwrap();d.assume_crystal_stable_for_control().unwrap();
            // Even crystal assumption is insufficient until accepting
            // the hypothetical F1 write explicitly.
            assert_eq!(d.knowledge().unwrap().alp,Availability::Unknown);
            d.accept_request_for_control().unwrap();
            let k=d.knowledge().unwrap();assert_eq!(k.alp,Availability::ConditionalAlpFromAssumedCrystal);
            assert_eq!(k.ht,Availability::ConditionalOffBeforeColdFrequencyProgramming);
            assert_eq!((k.known_mask,k.known_value),(0xc0,expected));assert_eq!(k.rm614_gate(),gate);
            assert_eq!(d.record_pll_lock_observation(),Err(ModelError::FrequencyNotProgrammed));
            d.record_frequency_programming().unwrap();
            d.set_elapsed_us(20_000_000).unwrap();
            assert_eq!(d.knowledge().unwrap().ht,Availability::Unknown);
            d.record_crystal_observation().unwrap();d.record_pll_lock_observation().unwrap();
            let both=d.knowledge().unwrap();assert_eq!((both.known_mask,both.known_value),(0xc0,0xc0));
            assert_eq!(both.rm614_gate(),Gate::RejectConditional);
        }
    }
    #[test]
    fn retained_state_has_unknown_ht_without_explicit_lock_evidence(){
        let mut d=started(InitialClockState::RetainedUnknown,AvailabilityOrder::AlpBit6HtBit7);
        d.accept_request_for_control().unwrap();
        d.set_elapsed_us(8001).unwrap();
        assert_eq!(d.knowledge().unwrap().known_mask,0);
        d.record_crystal_observation().unwrap();
        let k=d.knowledge().unwrap();assert_eq!((k.known_mask,k.known_value),(0x40,0x40));
        assert_eq!(k.ht,Availability::Unknown);assert_eq!(k.rm614_gate(),Gate::Unknown);
    }
    #[test]
    fn power_gates_observations_invalid_time_and_write_never_advance(){
        let mut d=ClockDomain::new(InitialClockState::ColdUnprogrammed,AvailabilityOrder::AlpBit6HtBit7);
        assert_eq!(d.knowledge(),None);d.set_power(true);
        assert_eq!(d.record_test_signature(0),Err(ModelError::WrongSignature));
        assert_eq!(d.knowledge(),None);
        d.record_wake_intent().unwrap();d.record_test_signature(0xfeed_bead).unwrap();
        assert_eq!(d.record_request_intent(0x1000f,0x1b),Err(ModelError::InvalidRequest));
        assert_eq!(d.accept_request_for_control(),Err(ModelError::NoAcceptedRequest));
        d.set_elapsed_us(9_000).unwrap();
        assert_eq!(d.set_elapsed_us(8_999),Err(ModelError::TimeWentBackwards));
        d.set_power(false);d.set_power(true);assert_eq!(d.knowledge(),None);
        assert!(!d.minimum_wait_elapsed());assert_eq!(d.request(),None);
    }
}
