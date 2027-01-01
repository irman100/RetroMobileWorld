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
    RamUnavailable,UninitializedRam,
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
    ModeledAcceptedWriteStatus, UnknownReadStatus, CandidateCoreIdMasked, CandidateCoreVendor, UnknownChipControlData, ModeledF0ControlMasked, CandidateRamData, ModeledF1ReadStatus }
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
    ArmReset,ArmErrorClear,ArmInitiatorClear,ChipControlSelect,ChipControlRead,ChipControlIdentity,BusControlRead,BusControlWrite,
    SocramReset, SocramErrorClear, SocramInitiatorClear, SocramRelease, RamWrite(u32,u16), RamRead(u32,u16)}
impl Operation {
    fn write(self)->bool{matches!(self,Self::ClockWrite|Self::WindowWrite(_)|Self::ArmReset|Self::ArmErrorClear|Self::ArmInitiatorClear|Self::ChipControlSelect|Self::ChipControlIdentity|Self::BusControlWrite|Self::SocramReset|Self::SocramErrorClear|Self::SocramInitiatorClear|Self::SocramRelease|Self::RamWrite(..))}
    fn payload_words(self)->usize{match self{Self::ClockWrite|Self::WindowWrite(_)|Self::BusControlWrite=>1,Self::RamWrite(_,len)|Self::RamRead(_,len)=>len as usize/2,_=>2}}
    fn words(self)->usize{if self.write(){4+self.payload_words()}else{match self{Self::ClockRead|Self::BusControlRead=>13,Self::RamRead(_,len)=>12+len as usize/2,_=>14}}}
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum Pending {Clock(u8),Window(u32,u8),Backplane(Operation,u32),BusControl(u8),Ram(u32)}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum ControlReadback {
    /// Physical wake/readback and reserved bit remain unknown; stop before
    /// issuing any write of an unresolved sampled bit.
    MaskedWakeReserved,
    /// Explicit logical R/W latch hypothesis from prior accepted write.
    RetainedWrittenWake,
    /// Separately declared self-cleared wake hypothesis; timing is NOT
    /// documented. Do not infer it from actual board/guest behavior.
    ClearedWakeForControl,
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum BackplaneScope {
    IdOnly,CoreResetAndSymbolicChipControl,CoreResetAndF0Control(ControlReadback),CoreResetAndF0ControlRam(ControlReadback),
}
impl BackplaneScope {
    fn core_enabled(self)->bool{!matches!(self,Self::IdOnly)}
    fn control(self)->Option<ControlReadback>{
        match self{Self::CoreResetAndF0Control(x)|Self::CoreResetAndF0ControlRam(x)=>Some(x),_=>None}
    }
}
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
    pub bus_control_reads:usize,
    pub bus_control_writes:usize,
    pub last_control_written:Option<u8>,
    pub socram_reset_asserted:bool,
    pub socram_clock_enabled:bool,
    pub socram_serror_clear_requests:usize,
    pub socram_initiator_clear_requests:usize,
    pub socram_released:bool,
}
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub struct Counters {pub words:usize,pub accepted_writes:usize,pub clock_reads:usize,
    pub candidate_id_low_words:usize,pub candidate_id_upper_unknown_words:usize,
    pub core_id_masked_words:usize,pub core_vendor_words:usize,
    pub ram_write_bytes:usize,pub ram_read_bytes:usize}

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
    // Explicit candidate SRAM; initially unknown, no firmware execution.
    ram:Vec<Option<u16>>,
    ram_pending:Vec<u16>,
    low_payload:Option<u16>,
    symbolic_chipcontrol_token:Option<u32>,
    initial_control_written:Option<u8>,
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
            ram:if matches!(scope,BackplaneScope::CoreResetAndF0ControlRam(_)){vec![None;0x48000/2]}else{Vec::new()},
            ram_pending:Vec::new(),low_payload:None,symbolic_chipcontrol_token:None,initial_control_written:None,powered:false,selected:false,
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
        self.clock.record_conditional_f0_prefix(settings,signature)?;
        // All earlier accepted writes are scoped to little-endian 16-bit
        // mode, wake bit and explicitly chosen speed bucket. Phase/polarity
        // bits were written clear. Keep physical wake/readback separate.
        let value=0x80|if settings.high_speed{0x10}else{0}|if settings.interrupt_active_high{0x20}else{0};
        self.initial_control_written=Some(value);Ok(())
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
        if !self.scope.core_enabled()||self.selected||self.stop.is_some()
            ||self.core.chipcontrol_reads!=self.core.identity_writes+1||self.symbolic_chipcontrol_token.is_some(){
            return Err(ModelError::InvalidHeader)
        }
        self.symbolic_chipcontrol_token=Some(value);Ok(())
    }
    pub fn stop(&self)->Option<ModelError>{self.stop}
    fn fail(&mut self,e:ModelError)->Option<Sample>{self.stop=Some(e);self.pending=None;self.ram_pending.clear();None}
    pub fn select_changed(&mut self,selected:bool){
        if !self.powered||self.selected==selected{return}
        self.selected=selected;
        if self.stop.is_some(){return}
        if selected {self.first=None;self.op=None;self.n=0;self.pending=None;self.low_payload=None;self.ram_pending.clear()}
        else {
            let Some(op)=self.op else{self.fail(ModelError::IncompleteTransaction);return};
            if self.n!=op.words(){self.fail(ModelError::IncompleteTransaction);return}
            if op.write(){
                let result=match self.pending.take(){
                    Some(Pending::Clock(v))=>self.clock.accept_clock_write(v),
                    Some(Pending::Window(a,v))=>self.window.write(a,v),
                    Some(Pending::Backplane(op,v))=>self.commit_backplane(op,v),
                    Some(Pending::BusControl(v))=>{
                        self.core.last_control_written=Some(v);self.core.bus_control_writes+=1;Ok(())
                    }
                    Some(Pending::Ram(address))=>{
                        let at=address as usize/2;
                        for (slot,word) in self.ram[at..at+self.ram_pending.len()].iter_mut().zip(&self.ram_pending){*slot=Some(*word)}
                        self.counters.ram_write_bytes+=self.ram_pending.len()*2;
                        self.ram_pending.clear();Ok(())
                    }
                    None=>Err(ModelError::IncompleteTransaction),
                };
                if let Err(e)=result{self.fail(e);return}
                self.counters.accepted_writes+=1;
            }else if op==Operation::ClockRead{self.counters.clock_reads+=1}
            else if op==Operation::ChipControlRead{self.core.chipcontrol_reads+=1}
            else if op==Operation::BusControlRead{self.core.bus_control_reads+=1}
            else if let Operation::RamRead(_,len)=op{self.counters.ram_read_bytes+=len as usize;}
        }
    }
    fn valid_backplane_write(&self,op:Operation,value:u32)->bool{
        match op {
            Operation::ArmReset=>value==0x30001,
            Operation::SocramReset=>value==0x30001&&self.core.reset_asserted&&self.core.bus_control_writes==1&&!self.core.socram_released,
            Operation::SocramErrorClear|Operation::SocramInitiatorClear=>value==0&&self.core.socram_reset_asserted,
            Operation::SocramRelease=>value==0x30000&&self.core.socram_reset_asserted&&self.core.socram_serror_clear_requests>0&&self.core.socram_initiator_clear_requests>0,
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
            Operation::SocramReset=>{self.core.socram_reset_asserted=true;self.core.socram_clock_enabled=true;}
            Operation::SocramErrorClear=>self.core.socram_serror_clear_requests+=1,
            Operation::SocramInitiatorClear=>self.core.socram_initiator_clear_requests+=1,
            Operation::SocramRelease=>{self.core.socram_reset_asserted=false;self.core.socram_released=true;}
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
    fn control_read_sample(&self)->Option<Sample>{
        let mode=self.scope.control()?;
        let v=self.initial_control_written?;
        let (mask,value)=match mode{
            ControlReadback::MaskedWakeReserved=>(0x3f,v&0x3f),
            ControlReadback::RetainedWrittenWake=>(0xbf,v&0xbf),
            ControlReadback::ClearedWakeForControl=>(0xbf,v&0x3f),
        };
        Some(Sample::bits(SampleOrigin::ModeledF0ControlMasked,mask,value as u16))
    }
    fn valid_control_write(&self,value:u8)->bool{
        let Some(mode)=self.scope.control() else{return false};
        if mode==ControlReadback::MaskedWakeReserved||self.core.bus_control_reads!=1||
            self.core.bus_control_writes!=0||value&0x40!=0{return false}
        let Some(read)=self.control_read_sample() else{return false};
        // Actual RMW may modify only high-speed bit4; all other known
        // fields must be preserved. Unknown reserved bit has explicit zero
        // test representative on writes; do not invent a physical value.
        ((value as u16)^read.known_value)&read.known_mask&!0x10==0
    }
    fn decode(&self,header:GspiHeader)->Result<Operation,ModelError>{
        if header.function()==0&&self.scope.control().is_some() {
            if !header.increment()||header.address()!=0||header.length_field()!=1||
                self.core.identity_writes!=1||self.core.bus_control_writes!=0{
                return Err(ModelError::UnsupportedRegister)
            }
            if header.is_write() {
                if self.core.bus_control_reads!=1||self.scope.control()==Some(ControlReadback::MaskedWakeReserved){
                    return Err(ModelError::UnsupportedRegister)
                }
                return Ok(Operation::BusControlWrite)
            }
            if self.core.bus_control_reads!=0{return Err(ModelError::UnsupportedRegister)}
            return Ok(Operation::BusControlRead)
        }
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
        let translated=self.window.translate_word(a)?;
        // Published F1 limit and exact owner constructor are 64 bytes.
        // No transaction may span a 32-KiB backplane window, request
        // out-of-range memory, uninitialized data, or RAM before release.
        if !self.ram.is_empty()&&translated<0x48000 {
            if len==0||len>64||len%4!=0{return Err(ModelError::InvalidWidth)}
            let end=translated.checked_add(len as u32).ok_or(ModelError::InvalidHeader)?;
            if end>0x48000||(a&0x7fff)+len as u32>0x8000{return Err(ModelError::InvalidHeader)}
            if !self.core.socram_released||!self.core.socram_clock_enabled||!self.core.reset_asserted{return Err(ModelError::RamUnavailable)}
            if header.is_write(){return Ok(Operation::RamWrite(translated,len))}
            if self.ram[translated as usize/2..end as usize/2].iter().any(Option::is_none){return Err(ModelError::UninitializedRam)}
            return Ok(Operation::RamRead(translated,len));
        }
        if len!=4{return Err(ModelError::InvalidWidth)}
        if !header.is_write()&&translated==0x18000000{return Ok(Operation::ChipCommonId)}
        if !self.ram.is_empty()&&header.is_write(){
            match translated{
                0x18003f98 if self.core.socram_reset_asserted=>return Ok(Operation::SocramRelease),
                0x18003f98=>return Ok(Operation::SocramReset),
                0x18003f9c if self.core.socram_reset_asserted=>return Ok(Operation::SocramErrorClear),
                0x18003f90 if self.core.socram_reset_asserted=>return Ok(Operation::SocramInitiatorClear),
                _=>{}
            }
        }
        if self.scope.core_enabled(){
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
                    if let Operation::RamWrite(address,_)=op{
                        self.ram_pending.push(tx);
                        if self.ram_pending.len()==op.payload_words(){self.pending=Some(Pending::Ram(address))}
                    }else if op.payload_words()==1 {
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
                            Operation::BusControlWrite=>{
                                if !self.valid_control_write(value){return self.fail(ModelError::InvalidPayload)}
                                self.pending=Some(Pending::BusControl(value));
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
                (Operation::BusControlRead,10)=>self.control_read_sample().expect("selected readback hypothesis"),
                (Operation::RamRead(address,len),n) if n<10+len as usize/2=>{
                    let word=self.ram[address as usize/2+n-10].expect("validated initialized RAM");
                    Sample::bits(SampleOrigin::CandidateRamData,u16::MAX,word)
                }
                (Operation::RamRead(_,len),n) if n==10+len as usize/2=>{
                    // Table 6 bit1 is current F2/F3 read underflow, not F1.
                    // All other live status stays unknown.
                    Sample::bits(SampleOrigin::ModeledF1ReadStatus,2,0)
                }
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
    fn bus_control_readback_preserves_known_mode_and_requires_explicit_wake_hypothesis(){
        for (mode,mask,value) in [
            (ControlReadback::MaskedWakeReserved,0x3f,0x10),
            (ControlReadback::RetainedWrittenWake,0xbf,0x90),
            (ControlReadback::ClearedWakeForControl,0xbf,0x10),
        ]{
            let mut m=ModeledF1::new_with_scope(profile(AvailabilityOrder::AlpBit6HtBit7,
                Oscillator::DocumentedDefault8ms,Pll::NeverLocks),PackageHypothesis::Package289,
                BackplaneScope::CoreResetAndF0Control(mode)).unwrap();
            m.power_changed(true);
            let mut s=settings();s.high_speed=true; // explicit owner high-speed control configuration
            m.register_conditional_f0_prefix(s,0xfeed_bead).unwrap();
            m.core.identity_writes=1; // isolated unit fixture; native probe establishes this transaction
            let result=transfer(&mut m,0x40000001,&[0;11]);
            assert_eq!(result[10].known_mask,mask);assert_eq!(result[10].known_value,value);
            if mode==ControlReadback::MaskedWakeReserved{
                m.select_changed(true);assert!(m.shift_word(1).is_some());
                assert_eq!(m.shift_word(0xc000),None);assert_eq!(m.stop(),Some(ModelError::UnsupportedRegister));
            }else{
                let status=transfer(&mut m,0xc0000001,&[value,0,0]);
                assert_eq!(status[3].known_mask,4);assert_eq!(m.core.last_control_written,Some(value as u8));
                assert_eq!(m.core.bus_control_writes,1);assert!(!m.clock().availability().unwrap().ht);
            }
        }
    }
    fn ram_ready(release:bool)->ModeledF1 {
        let mut m=ModeledF1::new_with_scope(profile(AvailabilityOrder::AlpBit6HtBit7,
            Oscillator::DocumentedDefault8ms,Pll::NeverLocks),PackageHypothesis::Package289,
            BackplaneScope::CoreResetAndF0ControlRam(ControlReadback::RetainedWrittenWake)).unwrap();
        m.power_changed(true);m.register_conditional_f0_prefix(settings(),0xfeed_bead).unwrap();
        m.set_elapsed_model_us(10_000).unwrap();
        transfer(&mut m,0xd8007001,&[0x1b,0,0]);
        for (hdr,v) in [(0xd8005001,0),(0xd8005801,0),(0xd8006001,0x18)]{transfer(&mut m,hdr,&[v,0,0]);}
        // Isolated unit fixture for previous ARM reset and bus-control
        // completion, which the actual guest probe exercises separately.
        m.core.reset_asserted=true;m.core.bus_control_writes=1;
        if release {
            transfer(&mut m,0xd5fcc004,&[1,3,0,0]); // SOCRAM TMSLOW
            transfer(&mut m,0xd5fce004,&[0,0,0,0]);
            transfer(&mut m,0xd5fc8004,&[0,0,0,0]);
            transfer(&mut m,0xd5fcc004,&[0,3,0,0]);
            assert!(m.core.socram_released&&!m.core.socram_reset_asserted);
        }
        transfer(&mut m,0xd8006001,&[0,0,0]);m
    }
    fn ram_header(write:bool,addr:u32,len:u16)->u32{
        (if write{0xd4000000}else{0x54000000})|((addr&0x7fff)<<11)|len as u32
    }
    fn expect_ram_reject(m:&mut ModeledF1,h:u32,e:ModelError){
        m.select_changed(true);assert!(m.shift_word(h as u16).is_some());
        assert_eq!(m.shift_word((h>>16) as u16),None);assert_eq!(m.stop(),Some(e));
    }
    #[test]
    fn scoped_ram_roundtrip_defined_data_only_after_full_descriptor(){
        let mut m=ram_ready(true);
        let payload:Vec<u16>=(0..32).map(|i|0x9a00+i).collect();
        let mut tail=payload.clone();tail.extend([0,0]);
        let status=transfer(&mut m,ram_header(true,0,64),&tail);
        assert_eq!(status[34],Sample::bits(SampleOrigin::ModeledAcceptedWriteStatus,4,0));
        assert_eq!(m.counters().ram_write_bytes,64);
        let read=transfer(&mut m,ram_header(false,0,64),&[0;42]);
        for (i,v) in payload.iter().enumerate(){
            assert_eq!(read[10+i],Sample::bits(SampleOrigin::CandidateRamData,0xffff,*v));
        }
        assert_eq!(read[42],Sample::bits(SampleOrigin::ModeledF1ReadStatus,2,0));
        assert_eq!(read[43],Sample::unknown(SampleOrigin::UnknownReadStatus));
        assert_eq!(m.counters().ram_read_bytes,64);
        assert!(m.core.reset_asserted);assert!(!m.clock().availability().unwrap().ht);
        m.power_changed(false);assert_eq!(m.shift_word(0),None);
        m.power_changed(true);assert!(m.ram.iter().all(Option::is_none));
        assert!(!m.core.socram_released);assert_eq!(m.counters().ram_write_bytes,0);
    }
    #[test]
    fn scoped_ram_fails_closed_on_reset_bounds_uninitialized_and_partial_transaction(){
        expect_ram_reject(&mut ram_ready(false),ram_header(true,0,64),ModelError::RamUnavailable);
        expect_ram_reject(&mut ram_ready(true),ram_header(false,0,4),ModelError::UninitializedRam);
        expect_ram_reject(&mut ram_ready(true),ram_header(true,0,0),ModelError::InvalidWidth);
        expect_ram_reject(&mut ram_ready(true),ram_header(true,0,68),ModelError::InvalidWidth);
        expect_ram_reject(&mut ram_ready(true),ram_header(true,0x7ffc,8),ModelError::InvalidHeader);
        let mut m=ram_ready(true);let h=ram_header(true,0,64);
        m.select_changed(true);
        for w in [h as u16,(h>>16) as u16,0xa5a5,0x5a5a]{assert!(m.shift_word(w).is_some())}
        m.select_changed(false);assert_eq!(m.stop(),Some(ModelError::IncompleteTransaction));
        assert_eq!(m.counters().ram_write_bytes,0);assert!(m.ram.iter().all(Option::is_none));
        let mut m=ram_ready(true);
        transfer(&mut m,0xd8005801,&[4,0,0]);
        // Last 32-KiB window, last aligned word is within candidate RAM.
        transfer(&mut m,ram_header(true,0x7ffc,4),&[0x1,0x2,0,0]);
        assert_eq!(m.ram[0x48000/2-2],Some(1));assert_eq!(m.ram[0x48000/2-1],Some(2));
        transfer(&mut m,0xd8005001,&[0x80,0,0]);
        expect_ram_reject(&mut m,ram_header(true,0,4),ModelError::UnsupportedRegister);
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
