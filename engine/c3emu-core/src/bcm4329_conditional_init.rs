//! Conditional, detached symbolic exploration of the exact RM-614 F0 startup
//! prefix. **Not** an actual target, fitted chip, or successful initialization.
//! The normal candidate must still stop on unsupported live status/extra clocks.
//! This control explicitly assumes the observed early host transfer can finish,
//! while its physical effects beyond the documented frame remain UNKNOWN.
//!
//! A valid Function-0 write's status bit 2 is known clear by BCM4329
//! 4329-DS105-R Table 6 (overflow on current F1/F2/F3 write); no other live
//! status bits are asserted. Values chosen for unknown bits are EXPLICIT test
//! representatives only, not device responses. No automatic attachment.
use crate::{
    bcm4329_f0::{AccessError,Bcm4329F0,ReadPhase,ReadPlan,BusSettings},
    gspi_header::GspiHeader,
};

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Origin {
    UndefinedCompletedClock,
    LogicalF0Data,
    UnknownReadStatus,
    UnknownResyncStatus,
    ConditionalWriteStatus,
    UnsupportedEarlyPostFrame,
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct MaskedWord {
    pub origin:Origin,
    pub known_mask:u16,
    pub known_value:u16,
}
impl MaskedWord {
    fn unknown(origin:Origin)->Self {Self{origin,known_mask:0,known_value:0}}
    fn known_data(value:u16)->Self {Self{origin:Origin::LogicalF0Data,known_mask:u16::MAX,known_value:value}}
    // This is a representative of the set, never a claimed physical sample.
    pub fn representative_for_control(self,unknown_bits:u16)->u16 {
        debug_assert_eq!(self.known_value&!self.known_mask,0);
        self.known_value|(unknown_bits&!self.known_mask)
    }
}

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct MaskedStatus {
    pub known_mask:u32,
    pub known_value:u32,
}
impl MaskedStatus {
    // This inference is conditional on a documented valid F0 write, not
    // applicable to an arbitrary command, read, unknown physical device or
    // malformed transfer. Other live bits stay unknown.
    fn valid_f0_write()->Self {Self{known_mask:4,known_value:0}}
    fn word(self,high:bool)->MaskedWord {
        let shift=if high {16} else {0};
        MaskedWord{origin:Origin::ConditionalWriteStatus,
            known_mask:(self.known_mask>>shift) as u16,
            known_value:(self.known_value>>shift) as u16}
    }
}

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Step { Init1, EarlyRead, Wake, Delay, StatusControl, LaterTest, InterruptClear, InterruptEnable, Done }
/// Explicit hypothetical pre-existing register state, not an identification
/// of actual power state. The retained 16-bit case is possible if a previous
/// Nokia-style configured session was not power-cycled; the public driver
/// also adapts to retained delay/32-bit states, which are not modeled here.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum InitialTiming { ResetF0NoDelay, Retained16BitDelay16 }
impl InitialTiming {
    fn initial_logical_registers(self)->Bcm4329F0 {
        let mut r=Bcm4329F0::default();
        if self==Self::Retained16BitDelay16 {
            // Explicit hypothesis for retained delay/status only. Neither
            // wake/ready nor earlier firmware state is assumed.
            r.write(GspiHeader::from_guest_le([1,8,0,0xc0]),16).unwrap();
            r.write(GspiHeader::from_guest_le([1,0x10,0,0xc0]),7).unwrap();
        }
        r
    }
}
impl Step {
    fn next(self)->Self {match self {
        Self::Init1=>Self::EarlyRead, Self::EarlyRead=>Self::Wake,
        Self::Wake=>Self::Delay, Self::Delay=>Self::StatusControl,
        Self::StatusControl=>Self::LaterTest, Self::LaterTest=>Self::InterruptClear,
        Self::InterruptClear=>Self::InterruptEnable, Self::InterruptEnable|Self::Done=>Self::Done,
    }}
    fn words(self)->usize {match self {
        Self::Init1=>4, Self::EarlyRead|Self::LaterTest=>14,
        Self::Wake|Self::Delay|Self::StatusControl|Self::InterruptClear|Self::InterruptEnable=>5,Self::Done=>0,
    }}
    fn header(self)->Option<GspiHeader> {Some(GspiHeader::from_guest_le(match self {
        Self::EarlyRead=>[4,0xa0,0,0],
        Self::Wake=>[1,0,0,0xc0],
        Self::Delay=>[1,8,0,0xc0],
        Self::StatusControl=>[1,0x10,0,0xc0],
        Self::LaterTest=>[4,0xa0,0,0x40],
        Self::InterruptClear=>[2,0x20,0,0xc0],
        Self::InterruptEnable=>[2,0x30,0,0xc0],
        _=>return None,
    }))}
    fn write(self)->bool {matches!(self,Self::Wake|Self::Delay|Self::StatusControl|Self::InterruptClear|Self::InterruptEnable)}
    fn accepts_value(self,value:u32)->bool {match self {
        Self::Wake=>matches!(value,0x80|0x90),Self::Delay=>value==16,
        Self::StatusControl=>value==7,Self::InterruptClear=>value==0x99,Self::InterruptEnable=>value==0x20bf,_=>false,
    }}
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Stop { Malformed,Incomplete,Register(AccessError),UnsupportedMode,AfterScope }
#[derive(Default,Clone,Copy,Debug,PartialEq,Eq)]
pub struct Evidence {
    pub init1_words:usize,
    pub early_post_frame_words:usize,
    pub unknown_resync_status_words:usize,
    pub conditional_write_count:usize,
    pub conditional_write_status_words:usize,
    pub logical_read_words:usize,
    pub unknown_read_status_words:usize,
    /// A decoded host clear request, not a live latch or proven IRQ clearing.
    pub interrupt_clear_requested:u16,
}

/// Detached symbolic control. No implementation of a host target trait.
/// Word ordering is the same explicitly conditional low-halfword-first
/// 16-bit MMIO convention used by the preceding logical controls.
pub struct ConditionalInit {
    registers:Bcm4329F0,
    timing:InitialTiming,
    pending:Option<Bcm4329F0>,
    plan:Option<ReadPlan>,
    step:Step,
    powered:bool,
    selected:bool,
    words:usize,
    stop:Option<Stop>,
    evidence:Evidence,
}
impl Default for ConditionalInit {
    fn default()->Self {Self::new(InitialTiming::ResetF0NoDelay)}
}
impl ConditionalInit {
    pub fn new(timing:InitialTiming)->Self {
        Self{registers:timing.initial_logical_registers(),timing,pending:None,plan:None,
            step:Step::Init1,powered:false,selected:false,words:0,stop:None,evidence:Evidence::default()}
    }    pub fn step(&self)->Step {self.step}
    pub fn stop(&self)->Option<Stop> {self.stop}
    pub fn evidence(&self)->Evidence {self.evidence}
    pub fn settings(&self)->BusSettings {self.registers.settings()}

    pub fn power_changed(&mut self,on:bool) {
        if on==self.powered{return}
        let timing=self.timing;*self=Self::new(timing);self.powered=on;
    }
    fn fail(&mut self,error:Stop)->Option<MaskedWord> {
        self.stop=Some(error);self.pending=None;None
    }
    pub fn select_changed(&mut self,on:bool) {
        if !self.powered||self.selected==on{return}
        self.selected=on;
        if self.stop.is_some(){return}
        if on {
            self.words=0;self.pending=None;self.plan=None;
            if self.step==Step::Done {self.fail(Stop::AfterScope);}
        } else {
            if self.words!=self.step.words() {self.fail(Stop::Incomplete);return}
            if self.step.write() {
                let Some(regs)=self.pending.take() else {self.fail(Stop::Malformed);return};
                self.registers=regs;self.evidence.conditional_write_count+=1;
                if self.step==Step::InterruptClear {
                    // Record the host command intent only. Even documented
                    // W1C can reassert asynchronously, and F1 resync/IRQ
                    // state is unknown. Never publish a cleared latch/IRQ.
                    self.evidence.interrupt_clear_requested=0x99;
                }
            }
            self.step=self.step.next();
        }
    }
    pub fn shift_word(&mut self,tx:u16)->Option<MaskedWord> {
        if !self.powered||!self.selected||self.stop.is_some(){return None}
        let n=self.words;
        if n>=self.step.words(){return self.fail(Stop::Malformed)}
        let sample=if self.step==Step::Init1 {
            if tx!=0{return self.fail(Stop::Malformed)}
            self.evidence.init1_words+=1;
            if n<2 {MaskedWord::unknown(Origin::UndefinedCompletedClock)}
            else {
                self.evidence.unknown_resync_status_words+=1;
                MaskedWord::unknown(Origin::UnknownResyncStatus)
            }
        } else {
            let hdr=self.step.header().expect("non-init command");
            if n<2 {
                let bytes=hdr.to_guest_le();
                let expected=u16::from_le_bytes([bytes[n*2],bytes[n*2+1]]);
                if tx!=expected{return self.fail(Stop::Malformed)}
                if n==1 {
                    let s=self.registers.settings();
                    if s.word_bits!=16||s.big_endian||!s.status_enabled{return self.fail(Stop::UnsupportedMode)}
                    if !self.step.write() {
                        match self.registers.plan_write_read_32(hdr) {
                            Ok(plan)=>self.plan=Some(plan),Err(e)=>return self.fail(Stop::Register(e)),
                        }
                    }
                }
                MaskedWord::unknown(Origin::UndefinedCompletedClock)
            } else if self.step.write() {
                if n==2 {
                    // Vendor figures define 16*n write-data clocks; exact
                    // guest 1-byte register write uses one host halfword.
                    // Low byte is the logical payload under our convention;
                    // the upper padding byte is not a second register.
                    let value=if hdr.length_field()==1 {(tx&0xff) as u32} else {tx as u32};
                    if !self.step.accepts_value(value){return self.fail(Stop::Malformed)}
                    let mut next=self.registers.clone();
                    if self.step!=Step::InterruptClear {
                        if let Err(e)=next.write(hdr,value) {return self.fail(Stop::Register(e))}
                    }
                    // The published GPL legacy register header defines
                    // 0x01/0x08/0x10 W1C, and its GPL driver writes 0x80 to
                    // clear F1 overflow and then resyncs F1. Independent
                    // semantic control: record this exact clear request,
                    // NOT changes to unknown IRQ state. Keep the strict
                    // preliminary data-sheet-only model unchanged.
                    self.pending=Some(next);
                    MaskedWord::unknown(Origin::UndefinedCompletedClock)
                } else {
                    if self.pending.is_none(){return self.fail(Stop::Malformed)}
                    self.evidence.conditional_write_status_words+=1;
                    MaskedStatus::valid_f0_write().word(n==4)
                }
            } else {
                let plan=self.plan.expect("decoded complete read command");
                match plan.phase_after_clocks((n*16) as u32) {
                    ReadPhase::ResponseDelay=>MaskedWord::unknown(Origin::UndefinedCompletedClock),
                    ReadPhase::LogicalData(v)=>{
                        let delay=self.registers.settings().configured_read_delay_bytes(0).unwrap() as usize;
                        let first_data=2+delay/2;
                        let Some(shift)=n.checked_sub(first_data) else {return self.fail(Stop::Malformed)};
                        if shift>1{return self.fail(Stop::Malformed)}
                        self.evidence.logical_read_words+=1;
                        MaskedWord::known_data((v.value>>(shift*16)) as u16)
                    }
                    ReadPhase::UnmodeledStatus=>{
                        self.evidence.unknown_read_status_words+=1;
                        MaskedWord::unknown(Origin::UnknownReadStatus)
                    }
                    ReadPhase::Complete if self.step==Step::EarlyRead=>{
                        self.evidence.early_post_frame_words+=1;
                        // Crucial: the physical result of excess early clocks
                        // is NOT known. This is a conditional host experiment
                        // ONLY; it is not the strict candidate endpoint.
                        MaskedWord::unknown(Origin::UnsupportedEarlyPostFrame)
                    }
                    _=>return self.fail(Stop::Malformed),
                }
            }
        };
        self.words+=1;Some(sample)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn shift(d:&mut ConditionalInit,words:&[u16])->Vec<MaskedWord>{
        d.select_changed(true);
        let samples=words.iter().map(|&word|d.shift_word(word).unwrap()).collect();
        d.select_changed(false);samples
    }
    fn early(d:&mut ConditionalInit){
        d.power_changed(true);shift(d,&[0;4]);
        let mut tx=[0;14];tx[0]=0xa004;
        let samples=shift(d,&tx);
        assert_eq!(samples[2],MaskedWord::known_data(0xbead));
        assert_eq!(samples[3],MaskedWord::known_data(0xfeed));
        assert_eq!(samples[4].known_mask,0);assert_eq!(samples[5].known_mask,0);
        assert!(samples[6..].iter().all(|s|s.origin==Origin::UnsupportedEarlyPostFrame&&s.known_mask==0));
        assert_eq!(d.step(),Step::Wake);
    }
    #[test]
    fn exact_conditional_prefix_updates_only_decoded_writes_and_never_invents_full_status(){
        let mut d=ConditionalInit::default();early(&mut d);
        for (cmd,v) in [(1,0x80),(0x801,16),(0x1001,7)] {
            let s=shift(&mut d,&[cmd,0xc000,0xaa00|v,0,0]);
            assert_eq!(s[3].known_mask,4);assert_eq!(s[3].known_value,0);
            assert_eq!(s[3].representative_for_control(0xffff),0xfffb);
            assert_eq!(s[4].known_mask,0);assert_eq!(s[4].representative_for_control(0xffff),0xffff);
        }
        let settings=d.settings();assert!(settings.wake_requested);
        assert_eq!(settings.response_delay_bytes,16);assert!(settings.delay_all_functions);
        assert!(settings.interrupt_with_status);
        let mut tx=[0;14];tx[0]=0xa004;tx[1]=0x4000;
        let s=shift(&mut d,&tx);
        assert!(s[..10].iter().all(|s|s.known_mask==0));
        assert_eq!(s[10],MaskedWord::known_data(0xbead));
        assert_eq!(s[11],MaskedWord::known_data(0xfeed));
        assert!(s[12..].iter().all(|s|s.origin==Origin::UnknownReadStatus&&s.known_mask==0));
        assert_eq!(d.step(),Step::InterruptClear);
        let irq=shift(&mut d,&[0x2002,0xc000,0x99,0,0]);
        assert_eq!(irq[3].known_mask,4);
        assert_eq!(d.evidence().interrupt_clear_requested,0x99);
        assert_eq!(d.step(),Step::InterruptEnable);
        let irq_en=shift(&mut d,&[0x3002,0xc000,0x20bf,0,0]);
        assert_eq!(irq_en[3].known_mask,4);
        assert_eq!(d.evidence(),Evidence{init1_words:4,early_post_frame_words:8,unknown_resync_status_words:2,
            conditional_write_count:5,conditional_write_status_words:10,logical_read_words:4,
            unknown_read_status_words:4,interrupt_clear_requested:0x99});
        assert_eq!(d.step(),Step::Done);
        d.select_changed(true);assert_eq!(d.stop(),Some(Stop::AfterScope));assert_eq!(d.shift_word(0),None);
    }
    #[test]
    fn retained_16bit_delay_hypothesis_has_no_early_extra_clocks_and_no_wake_ready(){
        let mut d=ConditionalInit::new(InitialTiming::Retained16BitDelay16);
        d.power_changed(true);
        let init=shift(&mut d,&[0;4]);
        assert_eq!(init[2].origin,Origin::UnknownResyncStatus);
        assert_eq!(init[3].known_mask,0);
        let mut tx=[0;14];tx[0]=0xa004;
        let samples=shift(&mut d,&tx);
        assert!(samples[..10].iter().all(|s|s.known_mask==0));
        assert_eq!(samples[10],MaskedWord::known_data(0xbead));
        assert_eq!(samples[11],MaskedWord::known_data(0xfeed));
        assert!(samples[12..].iter().all(|s|s.origin==Origin::UnknownReadStatus&&s.known_mask==0));
        assert_eq!(d.evidence().early_post_frame_words,0);
        assert!(!d.settings().wake_requested);
        assert_eq!(d.step(),Step::Wake);
    }
    #[test]
    fn malformed_or_truncated_write_never_commits_registers(){
        let mut d=ConditionalInit::default();early(&mut d);
        d.select_changed(true);assert!(d.shift_word(1).is_some());assert!(d.shift_word(0xc000).is_some());
        assert!(d.shift_word(0x80).is_some());d.select_changed(false);
        assert!(!d.settings().wake_requested);assert_eq!(d.stop(),Some(Stop::Incomplete));
        d.select_changed(true);assert_eq!(d.shift_word(0),None);
        d.power_changed(false);assert_eq!(d.shift_word(0),None);early(&mut d);
        d.select_changed(true);assert_eq!(d.shift_word(0),None);assert_eq!(d.stop(),Some(Stop::Malformed));
        assert!(!d.settings().wake_requested);
    }
    #[test]
    fn no_power_or_select_and_wrong_control_value_never_supply_status(){
        let mut d=ConditionalInit::default();assert_eq!(d.shift_word(0),None);
        d.power_changed(true);assert_eq!(d.shift_word(0),None);
        d.power_changed(false);early(&mut d);d.select_changed(true);
        assert!(d.shift_word(1).is_some());assert!(d.shift_word(0xc000).is_some());
        assert_eq!(d.shift_word(0xff),None);assert_eq!(d.stop(),Some(Stop::Malformed));
        assert!(!d.settings().wake_requested);
    }
}
