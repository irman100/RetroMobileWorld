//! Explicitly selected **BCM4329 candidate** model, not a fitted Nokia chip.
//! A detached deterministic oscillator and bounded F1 gSPI/backplane control.
//! Does not implement SpiTarget, emit IRQ/packets, claim a chip revision or
//! attach to normal emulator boot. Unknown chip ID upper bits/status stay
//! masked; only the manual probe uses test representatives.
//
//! Primary public facts: BCM4329 data sheet 4329-DS105-R pp.59,67,120;
//! Broadcom GPL legacy CHIPCLKCSR, backplane-window and chipcommon definitions.
//! The reference-frequency choice and elapsed model time are hypotheses, not
//! measurements of the Nokia board. Exact PLL lock delay is NOT documented;
//! it is an explicit caller-selected model parameter, or NeverLocks.
use crate::{bcm4329_clock_domain::AvailabilityOrder,bcm4329_f0::BusSettings,gspi_header::GspiHeader};

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Oscillator { DocumentedDefault8ms, NeverStarts }
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Pll { LocksAfterExplicitModelDelayUs(u64), NeverLocks }
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct ClockProfile {
    pub oscillator:Oscillator,
    pub pll:Pll,
    pub order:AvailabilityOrder,
    /// Selected default-frequency candidate from data sheet p.67, not
    /// identification of the external Nokia reference frequency.
    pub reference_khz:u32,
}
impl ClockProfile {
    pub fn default_reference(order:AvailabilityOrder,oscillator:Oscillator,pll:Pll)->Self{
        Self{oscillator,pll,order,reference_khz:38_400}
    }
}

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum ModelError {
    InvalidProfile,NotPowered,WrongSignature,TimeBackwards,NoValidF0Prefix,
    InvalidClockRequest,CrystalNotReady,WrongReference,IncompleteTransaction,
    InvalidHeader,UnsupportedFunction,UnsupportedRegister,InvalidWidth,
    InvalidPayload,WindowUnknown,AlpUnavailable,ExtraClocks,
}

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct ModelAvailability {pub alp:bool,pub ht:bool,pub register:u8}
/// A functional hypothetical clock-domain object. Availability is MODEL
/// state under a named profile; never an observed hardware fact or timer
/// mapping for the guest. PLL is disabled until a valid configuration event.
#[derive(Clone,Debug)]
pub struct ModelClock {
    profile:ClockProfile,
    powered:bool,
    now_us:u64,
    signature_at_us:Option<u64>,
    wake:bool,
    request:Option<u8>,
    frequency_at_us:Option<u64>,
}
impl ModelClock {
    pub fn new(profile:ClockProfile)->Result<Self,ModelError>{
        // Other references require documented programming and validation;
        // deliberately limit this candidate to the public default reference.
        if profile.reference_khz!=38_400{return Err(ModelError::InvalidProfile)}
        Ok(Self{profile,powered:false,now_us:0,signature_at_us:None,wake:false,
            request:None,frequency_at_us:None})
    }
    pub fn power_changed(&mut self,on:bool){
        if on==self.powered{return}
        *self=Self::new(self.profile).expect("validated profile");self.powered=on;
    }
    pub fn set_elapsed_model_us(&mut self,t:u64)->Result<(),ModelError>{
        if !self.powered{return Err(ModelError::NotPowered)}
        if t<self.now_us{return Err(ModelError::TimeBackwards)}
        self.now_us=t;Ok(())
    }
    // Only called at explicit conditional F0-prefix boundary, not by a timer.
    pub fn record_conditional_f0_prefix(&mut self,settings:BusSettings,signature:u32)->Result<(),ModelError>{
        if !self.powered{return Err(ModelError::NotPowered)}
        if signature!=0xfeed_bead{return Err(ModelError::WrongSignature)}
        if !settings.wake_requested||settings.word_bits!=16||settings.big_endian
            ||settings.response_delay_bytes!=16||!settings.delay_all_functions
            ||!settings.status_enabled{return Err(ModelError::NoValidF0Prefix)}
        if self.signature_at_us.is_none(){self.signature_at_us=Some(self.now_us)}
        self.wake=true;Ok(())
    }
    fn crystal_ready(&self)->bool {
        self.powered&&self.wake&&self.profile.oscillator==Oscillator::DocumentedDefault8ms
            && self.signature_at_us.is_some_and(|start|self.now_us.saturating_sub(start)>8_000)
    }
    fn accept_clock_write(&mut self,value:u8)->Result<(),ModelError>{
        if !self.powered{return Err(ModelError::NotPowered)}
        if !self.wake||self.signature_at_us.is_none(){return Err(ModelError::NoValidF0Prefix)}
        if value!=0x1b{return Err(ModelError::InvalidClockRequest)}
        self.request=Some(value);Ok(())
    }
    /// Explicit test/configuration event, NOT a guessed register write.
    /// Native guest's actual PMU programming has not been modeled yet.
    pub fn configure_reference_for_model(&mut self,khz:u32)->Result<(),ModelError>{
        if !self.powered{return Err(ModelError::NotPowered)}
        if !self.crystal_ready()||self.request.is_none(){return Err(ModelError::CrystalNotReady)}
        if khz!=self.profile.reference_khz{return Err(ModelError::WrongReference)}
        self.frequency_at_us=Some(self.now_us);Ok(())
    }
    pub fn availability(&self)->Option<ModelAvailability>{
        if !self.powered||!self.wake||self.signature_at_us.is_none(){return None}
        let request=self.request.unwrap_or(0);
        let alp=self.crystal_ready()&&(request&0x09)!=0;
        let ht=alp&&(request&0x12)!=0&&match (self.frequency_at_us,self.profile.pll){
            (Some(at),Pll::LocksAfterExplicitModelDelayUs(delay))=>self.now_us.saturating_sub(at)>=delay,
            _=>false,
        };
        let (ab,hb)=match self.profile.order{
            AvailabilityOrder::AlpBit6HtBit7=>(0x40,0x80),
            AvailabilityOrder::Rev8AlpBit7HtBit6=>(0x80,0x40),
        };
        Some(ModelAvailability{alp,ht,register:request|if alp{ab}else{0}|if ht{hb}else{0}})
    }
}

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum SampleOrigin { UndefinedClock, ModeledClockRegister, CandidateIdLow16, CandidateIdUpperMasked,
    ModeledAcceptedWriteStatus, UnknownReadStatus, CandidateCoreIdMasked, CandidateCoreVendor, UnknownChipControlData }
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct Sample {pub origin:SampleOrigin,pub known_mask:u16,pub known_value:u16}
impl Sample {
    fn unknown(origin:SampleOrigin)->Self{Self{origin,known_mask:0,known_value:0}}
    fn bits(origin:SampleOrigin,mask:u16,val:u16)->Self{
        debug_assert_eq!(val&!mask,0);Self{origin,known_mask:mask,known_value:val}
    }
    pub fn representative_for_control(self,unknown:u16)->u16 {self.known_value|(unknown&!self.known_mask)}
}
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub struct Window {
    latches:[Option<u8>;3],
}
impl Window {
    pub fn write(&mut self,address:u32,value:u8)->Result<(),ModelError>{
        match address {
            0x1000a if value&!0x80==0=>self.latches[0]=Some(value),
            0x1000b=>self.latches[1]=Some(value),
            0x1000c=>self.latches[2]=Some(value),
            0x1000a=>return Err(ModelError::InvalidPayload),
            _=>return Err(ModelError::UnsupportedRegister),
        }Ok(())
    }
    pub fn base(self)->Option<u32>{
        Some((self.latches[0]? as u32)<<8|(self.latches[1]? as u32)<<16|(self.latches[2]? as u32)<<24)
    }
    pub fn translate_word(self,f1_address:u32)->Result<u32,ModelError>{
        if f1_address&0x8000==0||f1_address>=0x10000||f1_address&3!=0{return Err(ModelError::InvalidHeader)}
        let base=self.base().ok_or(ModelError::WindowUnknown)?;
        Ok(base|(f1_address&0x7fff))
    }
}

/// Explicit package model alternatives from Broadcom GPL bcmdevs.h.
 // Neither alternative identifies the actual phone, and revision/core count
 // remain unknown in both. The default leaves the package unknown too.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum PackageHypothesis { Unknown, Package289, Package182 }
impl PackageHypothesis {
    fn upper_id_word(self)->Sample {
        match self {
            Self::Unknown=>Sample::unknown(SampleOrigin::CandidateIdUpperMasked),
            Self::Package289=>Sample::bits(SampleOrigin::CandidateIdUpperMasked,0x00f0,0),
            Self::Package182=>Sample::bits(SampleOrigin::CandidateIdUpperMasked,0x00f0,0x10),
        }
    }
}

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum Operation {ClockWrite,WindowWrite(u32),ClockRead,ChipCommonId,ChipCommonCoreId,
    ArmReset,ArmErrorClear,ArmInitiatorClear,ChipControlSelect,ChipControlRead,ChipControlIdentity}
impl Operation {
    fn write(self)->bool{matches!(self,Self::ClockWrite|Self::WindowWrite(_)|Self::ArmReset|Self::ArmErrorClear|Self::ArmInitiatorClear|Self::ChipControlSelect|Self::ChipControlIdentity)}
    fn payload_words(self)->usize{match self{Self::ClockWrite|Self::WindowWrite(_)=>1,_=>2}}
    fn words(self)->usize{if self.write(){4+self.payload_words()}else{match self{Self::ClockRead=>13,_=>14}}}
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum Pending {Clock(u8),Window(u32,u8),Backplane(Operation,u32)}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum BackplaneScope {IdOnly,CoreResetAndSymbolicChipControl}
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub struct CoreEvidence {
    /// Validated candidate target-state register commands, not a CPU run.
    pub reset_asserted:bool,
    pub core_clock_enabled:bool,
    pub force_gated_clocks:bool,
    pub serror_clear_requests:usize,
    pub initiator_error_clear_requests:usize,
    pub chipcontrol_selector:Option<u32>,
    pub chipcontrol_reads:usize,
    pub identity_writes:usize,
}
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub struct Counters {pub words:usize,pub accepted_writes:usize,pub clock_reads:usize,
    pub candidate_id_low_words:usize,pub candidate_id_upper_unknown_words:usize,
    pub core_id_masked_words:usize,pub core_vendor_words:usize}

/// Bounded selected F1 transport over an explicitly hypothetical valid
/// F0 initialization prefix. One transaction at a time, serialized
/// acceptance (no queue accumulation). Accepted F1 writes therefore
/// have modeled *current write* overflow bit2=0, not a full status word.
/// No other response readiness/status/IRQ is invented. Window initial
/// latches remain unknown until actual observed writes populate them.
pub struct ModeledF1 {
    clock:ModelClock,
    package:PackageHypothesis,
    scope:BackplaneScope,
    window:Window,
    core:CoreEvidence,
    low_payload:Option<u16>,
    symbolic_chipcontrol_token:Option<u32>,
    powered:bool,
    selected:bool,
    first:Option<u16>,
    op:Option<Operation>,
    n:usize,
    pending:Option<Pending>,
    stop:Option<ModelError>,
    counters:Counters,
}
impl ModeledF1 {
    pub fn new(profile:ClockProfile)->Result<Self,ModelError>{
        Self::new_with_package(profile,PackageHypothesis::Unknown)
    }
    pub fn new_with_package(profile:ClockProfile,package:PackageHypothesis)->Result<Self,ModelError>{
        Self::new_with_scope(profile,package,BackplaneScope::IdOnly)
    }
    pub fn new_with_scope(profile:ClockProfile,package:PackageHypothesis,scope:BackplaneScope)->Result<Self,ModelError>{
        Ok(Self{clock:ModelClock::new(profile)?,package,scope,window:Window::default(),core:CoreEvidence::default(),
            low_payload:None,symbolic_chipcontrol_token:None,powered:false,selected:false,
            first:None,op:None,n:0,pending:None,stop:None,counters:Counters::default()})
    }
    pub fn power_changed(&mut self,powered:bool){
        if self.powered==powered{return}
        let profile=self.clock.profile;let package=self.package;let scope=self.scope;
        *self=Self::new_with_scope(profile,package,scope).expect("validated profile");
        self.powered=powered;self.clock.power_changed(powered);
    }
    pub fn register_conditional_f0_prefix(&mut self,settings:BusSettings,signature:u32)->Result<(),ModelError>{
        if self.selected||self.stop.is_some(){return Err(ModelError::InvalidHeader)}
        self.clock.record_conditional_f0_prefix(settings,signature)
    }
    pub fn set_elapsed_model_us(&mut self,t:u64)->Result<(),ModelError>{
        if self.selected||self.stop.is_some(){return Err(ModelError::InvalidHeader)}
        self.clock.set_elapsed_model_us(t)
    }
    pub fn clock(&self)->&ModelClock{&self.clock}
    pub fn window(&self)->Window{self.window}
    pub fn counters(&self)->Counters{self.counters}
    pub fn core_evidence(&self)->CoreEvidence{self.core}
    /// Token for a completed masked chipcontrol-data read. A manual adapter
    /// records the representative it delivered, NOT a real register value.
    /// Identity write must return this exact token; unknown bits stay unknown.
    pub fn record_chipcontrol_read_representative_for_control(&mut self,value:u32)->Result<(),ModelError>{
        if self.scope!=BackplaneScope::CoreResetAndSymbolicChipControl||self.selected||self.stop.is_some()
            ||self.core.chipcontrol_reads!=self.core.identity_writes+1||self.symbolic_chipcontrol_token.is_some(){
            return Err(ModelError::InvalidHeader)
        }
        self.symbolic_chipcontrol_token=Some(value);Ok(())
    }
    pub fn stop(&self)->Option<ModelError>{self.stop}
    fn fail(&mut self,e:ModelError)->Option<Sample>{self.stop=Some(e);self.pending=None;None}
    pub fn select_changed(&mut self,selected:bool){
        if !self.powered||self.selected==selected{return}
        self.selected=selected;
        if self.stop.is_some(){return}
        if selected {self.first=None;self.op=None;self.n=0;self.pending=None;self.low_payload=None}
        else {
            let Some(op)=self.op else{self.fail(ModelError::IncompleteTransaction);return};
            if self.n!=op.words(){self.fail(ModelError::IncompleteTransaction);return}
            if op.write(){
                let result=match self.pending.take(){
                    Some(Pending::Clock(v))=>self.clock.accept_clock_write(v),
                    Some(Pending::Window(a,v))=>self.window.write(a,v),
                    Some(Pending::Backplane(op,v))=>self.commit_backplane(op,v),
                    None=>Err(ModelError::IncompleteTransaction),
                };
                if let Err(e)=result{self.fail(e);return}
                self.counters.accepted_writes+=1;
            }else if op==Operation::ClockRead{self.counters.clock_reads+=1}
            else if op==Operation::ChipControlRead{self.core.chipcontrol_reads+=1}
        }
    }
    fn valid_backplane_write(&self,op:Operation,value:u32)->bool{
        match op {
            Operation::ArmReset=>value==0x30001,
            Operation::ArmErrorClear|Operation::ArmInitiatorClear=>value==0&&self.core.reset_asserted,
            Operation::ChipControlSelect=>value==1&&self.core.reset_asserted&&self.core.serror_clear_requests>=1&&self.core.initiator_error_clear_requests>=1,
            Operation::ChipControlIdentity=>self.core.chipcontrol_selector==Some(1)&&
                self.symbolic_chipcontrol_token==Some(value)&&self.core.chipcontrol_reads==self.core.identity_writes+1,
            _=>false,
        }
    }
    fn commit_backplane(&mut self,op:Operation,value:u32)->Result<(),ModelError>{
        if !self.valid_backplane_write(op,value){return Err(ModelError::InvalidPayload)}
        match op {
            Operation::ArmReset=>{
                self.core.reset_asserted=true;self.core.core_clock_enabled=true;self.core.force_gated_clocks=true;
            }
            Operation::ArmErrorClear=>self.core.serror_clear_requests+=1,
            Operation::ArmInitiatorClear=>self.core.initiator_error_clear_requests+=1,
            Operation::ChipControlSelect=>self.core.chipcontrol_selector=Some(value),
            Operation::ChipControlIdentity=>{
                self.core.identity_writes+=1;self.symbolic_chipcontrol_token=None;
                // No unknown chipcontrol bits become known; no PMU/PLL effects.
            }
            _=>return Err(ModelError::UnsupportedRegister),
        }Ok(())
    }
    fn decode(&self,header:GspiHeader)->Result<Operation,ModelError>{
        if header.function()!=1{return Err(ModelError::UnsupportedFunction)}
        if !header.increment(){return Err(ModelError::InvalidHeader)}
        if self.clock.availability().is_none(){return Err(ModelError::NoValidF0Prefix)}
        let a=header.address();let len=header.length_field();
        if a==0x1000e {
            if len!=1{return Err(ModelError::InvalidWidth)}
            return Ok(if header.is_write(){Operation::ClockWrite}else{Operation::ClockRead})
        }
        if !self.clock.availability().is_some_and(|c|c.alp){return Err(ModelError::AlpUnavailable)}
        if matches!(a,0x1000a..=0x1000c)&&header.is_write(){
            if len!=1{return Err(ModelError::InvalidWidth)}return Ok(Operation::WindowWrite(a))
        }
        if len!=4{return Err(ModelError::InvalidWidth)}
        let translated=self.window.translate_word(a)?;
        if !header.is_write()&&translated==0x18000000{return Ok(Operation::ChipCommonId)}
        if self.scope==BackplaneScope::CoreResetAndSymbolicChipControl{
            match (translated,header.is_write()){
                (0x18000ffc,false)=>return Ok(Operation::ChipCommonCoreId),
                (0x18002f98,true)=>return Ok(Operation::ArmReset),
                (0x18002f9c,true) if self.core.reset_asserted=>return Ok(Operation::ArmErrorClear),
                (0x18002f90,true) if self.core.reset_asserted=>return Ok(Operation::ArmInitiatorClear),
                (0x18000650,true) if self.core.reset_asserted=>return Ok(Operation::ChipControlSelect),
                (0x18000654,false) if self.core.chipcontrol_selector==Some(1)&&self.symbolic_chipcontrol_token.is_none()
                    &&self.core.chipcontrol_reads==self.core.identity_writes=>return Ok(Operation::ChipControlRead),
                (0x18000654,true) if self.symbolic_chipcontrol_token.is_some()=>return Ok(Operation::ChipControlIdentity),
                _=>{}
            }
        }
        Err(ModelError::UnsupportedRegister)
    }
    pub fn shift_word(&mut self,tx:u16)->Option<Sample>{
        if !self.powered||!self.selected||self.stop.is_some(){return None}
        let n=self.n;
        let s=if n==0{
            self.first=Some(tx);Sample::unknown(SampleOrigin::UndefinedClock)
        }else if n==1{
            let raw=(self.first? as u32)|((tx as u32)<<16);
            match self.decode(GspiHeader::from_guest_le(raw.to_le_bytes())){
                Ok(op)=>self.op=Some(op),Err(e)=>return self.fail(e),
            }
            Sample::unknown(SampleOrigin::UndefinedClock)
        }else{
            let op=self.op.expect("decoded command");
            if n>=op.words(){return self.fail(ModelError::ExtraClocks)}
            if op.write(){
                if n<2+op.payload_words(){
                    if op.payload_words()==1 {
                        let value=tx as u8;
                        match op {
                            Operation::ClockWrite=>{
                                if value!=0x1b{return self.fail(ModelError::InvalidClockRequest)}
                                self.pending=Some(Pending::Clock(value));
                            }
                            Operation::WindowWrite(a)=>{
                                let mut test=self.window;
                                if let Err(e)=test.write(a,value){return self.fail(e)}
                                self.pending=Some(Pending::Window(a,value));
                            }
                            _=>unreachable!(),
                        }
                    }else if n==2 {self.low_payload=Some(tx)}
                    else{
                        let value=(self.low_payload.expect("first payload word") as u32)|((tx as u32)<<16);
                        if !self.valid_backplane_write(op,value){return self.fail(ModelError::InvalidPayload)}
                        self.pending=Some(Pending::Backplane(op,value));
                    }
                    Sample::unknown(SampleOrigin::UndefinedClock)
                }else{
                    if self.pending.is_none(){return self.fail(ModelError::IncompleteTransaction)}
                    Sample::bits(SampleOrigin::ModeledAcceptedWriteStatus,if n==2+op.payload_words(){4}else{0},0)
                }
            } else if n<10 {Sample::unknown(SampleOrigin::UndefinedClock)}
            else {match (op,n){
                (Operation::ClockRead,10)=>{
                    let val=self.clock.availability().expect("validated prefix").register;
                    Sample::bits(SampleOrigin::ModeledClockRegister,0x00ff,val as u16)
                }
                (Operation::ChipCommonId,10)=>{
                    self.counters.candidate_id_low_words+=1;
                    // Known for the EXPLICIT BCM4329 candidate only.
                    Sample::bits(SampleOrigin::CandidateIdLow16,u16::MAX,0x4329)
                }
                (Operation::ChipCommonId,11)=>{
                    self.counters.candidate_id_upper_unknown_words+=1;
                    self.package.upper_id_word()
                }
                (Operation::ChipCommonCoreId,10)=>{
                    self.counters.core_id_masked_words+=1;
                    // Chipcommon code 0x800: revision split bits0..3/12..14 unknown.
                    Sample::bits(SampleOrigin::CandidateCoreIdMasked,0x8ff0,0x8000)
                }
                (Operation::ChipCommonCoreId,11)=>{
                    self.counters.core_vendor_words+=1;
                    Sample::bits(SampleOrigin::CandidateCoreVendor,0xffff,0x4243)
                }
                (Operation::ChipControlRead,10|11)=>Sample::unknown(SampleOrigin::UnknownChipControlData),
                _=>Sample::unknown(SampleOrigin::UnknownReadStatus),
            }}
        };
        self.n+=1;self.counters.words+=1;Some(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{bcm4329_f0::Bcm4329F0,gspi_header::GspiHeader};
    fn settings()->BusSettings{
        let mut f=Bcm4329F0::default();
        for (h,v) in [([1,0,0,0xc0],0x80),([1,8,0,0xc0],16),([1,0x10,0,0xc0],7)]{
            f.write(GspiHeader::from_guest_le(h),v).unwrap()
        }f.settings()
    }
    fn profile(order:AvailabilityOrder,osc:Oscillator,pll:Pll)->ClockProfile{
        ClockProfile::default_reference(order,osc,pll)
    }
    fn ready(order:AvailabilityOrder,osc:Oscillator)->ModeledF1{
        let mut m=ModeledF1::new(profile(order,osc,Pll::NeverLocks)).unwrap();
        m.power_changed(true);m.register_conditional_f0_prefix(settings(),0xfeed_bead).unwrap();
        m.set_elapsed_model_us(10_000).unwrap();m
    }
    fn transfer(m:&mut ModeledF1,header:u32,tail:&[u16])->Vec<Sample>{
        m.select_changed(true);
        let r=[header as u16,(header>>16) as u16].into_iter().chain(tail.iter().copied())
            .map(|w|m.shift_word(w).unwrap()).collect();
        m.select_changed(false);assert_eq!(m.stop(),None);r
    }
    #[test]
    fn explicit_model_timing_profile_alp_and_pll_are_gated_by_configuration(){
        for order in [AvailabilityOrder::AlpBit6HtBit7,AvailabilityOrder::Rev8AlpBit7HtBit6]{
            let mut c=ModelClock::new(profile(order,Oscillator::DocumentedDefault8ms,Pll::LocksAfterExplicitModelDelayUs(1000))).unwrap();
            c.power_changed(true);c.record_conditional_f0_prefix(settings(),0xfeed_bead).unwrap();
            c.accept_clock_write(0x1b).unwrap();c.set_elapsed_model_us(8000).unwrap();
            assert_eq!(c.availability().unwrap().register,0x1b);
            c.set_elapsed_model_us(8001).unwrap();
            let expected=if order==AvailabilityOrder::AlpBit6HtBit7 {0x40}else{0x80};
            assert_eq!(c.availability().unwrap().register,0x1b|expected);
            c.set_elapsed_model_us(100_000).unwrap();
            assert!(!c.availability().unwrap().ht);
            assert_eq!(c.configure_reference_for_model(26_000),Err(ModelError::WrongReference));
            c.configure_reference_for_model(38_400).unwrap();c.set_elapsed_model_us(100_999).unwrap();
            assert!(!c.availability().unwrap().ht);
            c.set_elapsed_model_us(101_000).unwrap();assert_eq!(c.availability().unwrap().register,0xdb);
        }
    }
    #[test]
    fn clock_never_starts_or_never_locks_is_explicit_failure(){
        for (osc,alp) in [(Oscillator::NeverStarts,false),(Oscillator::DocumentedDefault8ms,true)]{
            let mut c=ModelClock::new(profile(AvailabilityOrder::AlpBit6HtBit7,osc,Pll::NeverLocks)).unwrap();
            c.power_changed(true);c.record_conditional_f0_prefix(settings(),0xfeed_bead).unwrap();
            c.accept_clock_write(0x1b).unwrap();c.set_elapsed_model_us(10_000).unwrap();
            assert_eq!(c.availability().unwrap().alp,alp);
            assert_eq!(c.configure_reference_for_model(38_400).is_ok(),alp);
            c.set_elapsed_model_us(60_000_000).unwrap();assert!(!c.availability().unwrap().ht);
        }
    }
    #[test]
    fn actual_shape_clock_and_window_and_only_known_candidate_id_low_word(){
        let mut m=ready(AvailabilityOrder::AlpBit6HtBit7,Oscillator::DocumentedDefault8ms);
        let s=transfer(&mut m,0xd8007001,&[0x1b,0,0]);assert_eq!(s[3].known_mask,4);
        let s=transfer(&mut m,0x58007001,&[0;11]);assert_eq!(s[10].known_mask,0xff);
        assert_eq!(s[10].known_value,0x5b);assert_eq!(m.window().base(),None);
        for (hdr,v) in [(0xd8005001,0),(0xd8005801,0),(0xd8006001,0x18)]{
            transfer(&mut m,hdr,&[v,0,0]);
        }
        assert_eq!(m.window().base(),Some(0x18000000));
        let s=transfer(&mut m,0x54000004,&[0;12]);
        assert_eq!(s[10],Sample::bits(SampleOrigin::CandidateIdLow16,0xffff,0x4329));
        assert_eq!(s[11],Sample::unknown(SampleOrigin::CandidateIdUpperMasked));
        m.select_changed(true);assert!(m.shift_word(0xe004).is_some());
        assert_eq!(m.shift_word(0x547f),None);assert_eq!(m.stop(),Some(ModelError::UnsupportedRegister));
    }
    #[test]
    fn core_scope_masks_revision_and_requires_validated_reset_and_identity_token(){
        let mut m=ModeledF1::new_with_scope(profile(AvailabilityOrder::AlpBit6HtBit7,
            Oscillator::DocumentedDefault8ms,Pll::NeverLocks),PackageHypothesis::Package289,
            BackplaneScope::CoreResetAndSymbolicChipControl).unwrap();
        m.power_changed(true);m.register_conditional_f0_prefix(settings(),0xfeed_bead).unwrap();
        m.set_elapsed_model_us(10_000).unwrap();
        transfer(&mut m,0xd8007001,&[0x1b,0,0]);
        for (hdr,v) in [(0xd8005001,0),(0xd8005801,0),(0xd8006001,0x18)]{transfer(&mut m,hdr,&[v,0,0]);}
        let core=transfer(&mut m,0x547fe004,&[0;12]);
        assert_eq!(core[10],Sample::bits(SampleOrigin::CandidateCoreIdMasked,0x8ff0,0x8000));
        assert_eq!(core[10].known_mask&0x700f,0);
        assert_eq!(core[11],Sample::bits(SampleOrigin::CandidateCoreVendor,0xffff,0x4243));
        assert!(!m.core_evidence().reset_asserted);
        let reset=transfer(&mut m,0xd57cc004,&[1,3,0,0]);
        assert_eq!(reset[4].known_mask,4);
        assert!(m.core_evidence().reset_asserted);assert!(m.core_evidence().core_clock_enabled);
        assert!(m.core_evidence().force_gated_clocks);
        transfer(&mut m,0xd57ce004,&[0,0,0,0]);
        transfer(&mut m,0xd57c8004,&[0,0,0,0]);
        assert_eq!(m.core_evidence().serror_clear_requests,1);
        assert_eq!(m.core_evidence().initiator_error_clear_requests,1);
        transfer(&mut m,0xd4328004,&[1,0,0,0]);
        let control=transfer(&mut m,0x5432a004,&[0;12]);
        assert_eq!(control[10].known_mask,0);assert_eq!(control[11].known_mask,0);
        assert_eq!(m.core_evidence().chipcontrol_reads,1);
        m.record_chipcontrol_read_representative_for_control(0xa55a_33cc).unwrap();
        transfer(&mut m,0xd432a004,&[0x33cc,0xa55a,0,0]);
        assert_eq!(m.core_evidence().identity_writes,1);
        assert!(m.core_evidence().reset_asserted);
        assert!(!m.clock().availability().unwrap().ht);
        assert_eq!(m.record_chipcontrol_read_representative_for_control(0),Err(ModelError::InvalidHeader));
    }
    #[test]
    fn package_hypotheses_are_explicit_and_never_assign_revision_or_core_count(){
        for (package,mask,val) in [(PackageHypothesis::Unknown,0,0),
            (PackageHypothesis::Package289,0xf0,0),(PackageHypothesis::Package182,0xf0,0x10)]{
            let sample=package.upper_id_word();
            assert_eq!((sample.known_mask,sample.known_value),(mask,val));
            assert_eq!(sample.known_mask&0xff0f,0);
            assert_eq!(sample.representative_for_control(0xffff)&mask,val);
        }
    }
    #[test]
    fn unpowered_deselected_and_truncated_window_are_not_responses(){
        let mut m=ModeledF1::new(profile(AvailabilityOrder::AlpBit6HtBit7,Oscillator::DocumentedDefault8ms,Pll::NeverLocks)).unwrap();
        assert_eq!(m.shift_word(0),None);m.power_changed(true);
        assert_eq!(m.shift_word(0),None);
        m.power_changed(false);m=ready(AvailabilityOrder::AlpBit6HtBit7,Oscillator::DocumentedDefault8ms);
        transfer(&mut m,0xd8007001,&[0x1b,0,0]);
        m.select_changed(true);for w in [0x6001,0xd800,0x18]{assert!(m.shift_word(w).is_some())}
        m.select_changed(false);assert_eq!(m.window().base(),None);
        assert_eq!(m.stop(),Some(ModelError::IncompleteTransaction));
    }
}
