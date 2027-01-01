//! Explicit detached BCM4329-candidate transport experiment. It is NOT wired
//! into the emulator and NOT a fitted-silicon/physical-bit-order proof.
//!
//! Uses a declared 16-bit host word convention and undefined sample policy.
//! Only the observed initial zero burst and documented normal F0 32-bit test
//! register read are supported. No dynamic status, clock, chip ID or WLAN.
use crate::bcm4329_f0::{AccessError, Bcm4329F0, ReadPhase, ReadPlan};
use crate::gspi_header::GspiHeader;

/// Experimental host-MMIO convention, NOT measured physical MISO ordering.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostWordConvention { LowHalfwordFirst16 }

/// Concrete representatives of the command-phase bits that are unspecified
/// by the documented protocol. The original guest discards these samples.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UndefinedSamplePolicy {
    Fixed(u16),
    Alternating(u16, u16),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SampleOrigin {
    UndefinedCompletedClock,
    LogicalF0TestPayload,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShiftedWord { pub value: u16, pub origin: SampleOrigin }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StopReason {
    InvalidInit1,
    IncompleteTransaction,
    UnsupportedCommand(GspiHeader),
    UnsupportedRegister(AccessError),
    UnsupportedWordMode,
    UnsupportedSubWordDelay,
    UnmodeledStatus,
    ExtraClocks,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Off,
    AwaitInit1,
    Init1(u8),
    AwaitCommand,
    Command(Option<u16>),
    Read { plan: ReadPlan, clocks: u32, data_words: u8 },
    Halted,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CandidateCounters {
    pub undefined_samples: u32,
    pub logical_payload_words: u32,
    pub init1_completed: bool,
}

/// This is a research object, not a default target. Deliberately does not
/// implement SpiTarget/WlanBoardTarget: an experimental adapter must make
/// the conversion between sampled words and host DATA explicit.
pub struct CandidateTransport {
    convention: HostWordConvention,
    undefined: UndefinedSamplePolicy,
    registers: Bcm4329F0,
    stage: Stage,
    powered: bool,
    selected: bool,
    stop: Option<StopReason>,
    counters: CandidateCounters,
}

impl CandidateTransport {
    pub fn new(convention: HostWordConvention, undefined: UndefinedSamplePolicy) -> Self {
        Self { convention, undefined, registers: Bcm4329F0::default(), stage: Stage::Off,
            powered: false, selected: false, stop: None, counters: CandidateCounters::default() }
    }

    pub fn counters(&self) -> CandidateCounters { self.counters }
    pub fn stop_reason(&self) -> Option<StopReason> { self.stop }

    /// Independent, explicitly labeled configured-read control only. Install
    /// logical register state to test the documented subsequent read timing;
    /// this does NOT emulate the missing initialization/configuration traffic.
    /// Never call from a normal guest, boot path or attached production target.
    /// A snapshot cannot recover a halted or partially selected transaction.
    pub fn install_register_snapshot_for_control(&mut self, registers: Bcm4329F0) -> bool {
        if self.powered && !self.selected && self.stage == Stage::AwaitCommand &&
            self.counters.init1_completed && self.stop.is_none() {
            self.registers = registers;
            true
        } else {
            false
        }
    }

    pub fn power_changed(&mut self, powered: bool) {
        if powered == self.powered { return; }
        self.powered = powered;
        self.selected = false;
        if powered {
            self.registers.reset();
            self.stage = Stage::AwaitInit1;
            self.stop = None;
            self.counters = CandidateCounters::default();
        } else {
            self.stage = Stage::Off;
        }
    }

    /// Exact logical CS transitions only. Recognition of four zero words is
    /// a test scope gate, not an assertion of physical chip wake completion.
    pub fn select_changed(&mut self, selected: bool) {
        if !self.powered || self.selected == selected { return; }
        self.selected = selected;
        if selected {
            match self.stage {
                Stage::AwaitInit1 => self.stage = Stage::Init1(0),
                Stage::AwaitCommand => self.stage = Stage::Command(None),
                Stage::Halted => (),
                _ => self.halt(StopReason::IncompleteTransaction),
            }
        } else {
            match self.stage {
                Stage::Init1(4) => {
                    self.counters.init1_completed = true;
                    self.stage = Stage::AwaitCommand;
                }
                Stage::Read { plan, clocks, .. } if plan.phase_after_clocks(clocks) == ReadPhase::Complete => {
                    self.stage = Stage::AwaitCommand;
                }
                Stage::Read { plan, clocks, .. } if plan.phase_after_clocks(clocks) == ReadPhase::UnmodeledStatus => {
                    self.halt(StopReason::UnmodeledStatus);
                }
                Stage::Halted => (),
                _ => self.halt(StopReason::IncompleteTransaction),
            }
        }
    }

    fn halt(&mut self, reason: StopReason) {
        self.stop = Some(reason);
        self.stage = Stage::Halted;
    }

    fn undefined_sample(&mut self) -> ShiftedWord {
        let value = match self.undefined {
            UndefinedSamplePolicy::Fixed(v) => v,
            UndefinedSamplePolicy::Alternating(a, b) =>
                if self.counters.undefined_samples % 2 == 0 { a } else { b },
        };
        self.counters.undefined_samples += 1;
        ShiftedWord { value, origin: SampleOrigin::UndefinedCompletedClock }
    }

    fn begin_read(&mut self, first: u16, second: u16) {
        let word = match self.convention {
            HostWordConvention::LowHalfwordFirst16 => (first as u32) | ((second as u32) << 16),
        };
        let header = GspiHeader::from_guest_le(word.to_le_bytes());
        // Precisely the known candidate test-register read, no F1/F2 or other
        // register transport behavior is invented by the logical F0 model.
        if header.is_write() || header.function() != 0 || header.address() != 0x14 || header.length_field() != 4 {
            self.halt(StopReason::UnsupportedCommand(header));
            return;
        }
        let settings = self.registers.settings();
        if settings.word_bits != 16 || settings.big_endian {
            self.halt(StopReason::UnsupportedWordMode);
            return;
        }
        match self.registers.plan_write_read_32(header) {
            Ok(plan) => self.stage = Stage::Read { plan, clocks: 32, data_words: 0 },
            Err(e) => self.halt(StopReason::UnsupportedRegister(e)),
        }
    }

    /// Clock one explicitly selected 16-bit host word. None means no modeled
    /// sample. A caller must not manufacture RX-ready from None or ignore a
    /// stop reason. Data words derive from the logical documented F0 value.
    pub fn shift_word(&mut self, host_word: u16) -> Option<ShiftedWord> {
        if !self.powered || !self.selected { return None; }
        match self.stage {
            Stage::Init1(n) => {
                if n >= 4 || host_word != 0 {
                    self.halt(StopReason::InvalidInit1); return None;
                }
                self.stage = Stage::Init1(n + 1);
                Some(self.undefined_sample())
            }
            Stage::Command(None) => {
                self.stage = Stage::Command(Some(host_word));
                Some(self.undefined_sample())
            }
            Stage::Command(Some(first)) => {
                // The command-phase clocks have completed before the command
                // can be decoded. No meaningful payload is emitted here.
                self.begin_read(first, host_word);
                Some(self.undefined_sample())
            }
            Stage::Read { plan, clocks, data_words } => {
                match plan.phase_after_clocks(clocks) {
                    ReadPhase::ResponseDelay => {
                        if plan.phase_after_clocks(clocks + 15) != ReadPhase::ResponseDelay {
                            self.halt(StopReason::UnsupportedSubWordDelay); return None;
                        }
                        self.stage = Stage::Read { plan, clocks: clocks + 16, data_words };
                        Some(self.undefined_sample())
                    }
                    ReadPhase::LogicalData(v) => {
                        if v.bytes != 4 || data_words >= 2 { self.halt(StopReason::UnsupportedWordMode); return None; }
                        let value = match self.convention {
                            HostWordConvention::LowHalfwordFirst16 => (v.value >> (16 * data_words)) as u16,
                        };
                        self.stage = Stage::Read { plan, clocks: clocks + 16, data_words: data_words + 1 };
                        self.counters.logical_payload_words += 1;
                        Some(ShiftedWord { value, origin: SampleOrigin::LogicalF0TestPayload })
                    }
                    ReadPhase::UnmodeledStatus => { self.halt(StopReason::UnmodeledStatus); None }
                    ReadPhase::Complete => { self.halt(StopReason::ExtraClocks); None }
                    ReadPhase::Command => { self.halt(StopReason::IncompleteTransaction); None }
                }
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn candidate() -> CandidateTransport {
        CandidateTransport::new(HostWordConvention::LowHalfwordFirst16,
            UndefinedSamplePolicy::Alternating(0xaaaa, 0x5555))
    }
    fn init1(d: &mut CandidateTransport) {
        d.power_changed(true); d.select_changed(true);
        for _ in 0..4 { assert_eq!(d.shift_word(0).unwrap().origin, SampleOrigin::UndefinedCompletedClock); }
        assert!(!d.counters().init1_completed);
        d.select_changed(false); assert!(d.counters().init1_completed);
    }
    #[test]
    fn no_power_or_cs_cannot_produce_sample_and_power_cycle_resets() {
        let mut d=candidate(); d.select_changed(true); assert_eq!(d.shift_word(0),None);
        d.power_changed(true); assert_eq!(d.shift_word(0),None);
        d.select_changed(true); assert!(d.shift_word(0).is_some());
        d.power_changed(false); assert_eq!(d.shift_word(0),None);
        d.power_changed(true); assert_eq!(d.counters(),CandidateCounters::default());
        assert_eq!(d.shift_word(0),None);
    }
    #[test]
    fn init1_is_exact_scoped_sequence_not_a_read_reply() {
        let mut d=candidate(); init1(&mut d);
        assert_eq!(d.counters().undefined_samples,4);
        assert_eq!(d.counters().logical_payload_words,0);
        assert_eq!(d.shift_word(0),None); assert_eq!(d.stop_reason(),None);
    }
    #[test]
    fn bad_or_truncated_init1_stops_and_only_power_cycle_recovers() {
        let mut d=candidate(); d.power_changed(true); d.select_changed(true);
        assert_eq!(d.shift_word(1),None); assert_eq!(d.stop_reason(),Some(StopReason::InvalidInit1));
        d.select_changed(false); d.select_changed(true); assert_eq!(d.shift_word(0),None);
        d.power_changed(false); d.power_changed(true); d.select_changed(true);
        assert!(d.shift_word(0).is_some()); d.select_changed(false);
        assert_eq!(d.stop_reason(),Some(StopReason::IncompleteTransaction));
    }
    #[test]
    fn candidate_test_payload_only_follows_full_command_but_unknown_status_stops() {
        let mut d=candidate(); init1(&mut d); d.select_changed(true);
        let first=d.shift_word(0xa004).unwrap(); assert_eq!(first.origin,SampleOrigin::UndefinedCompletedClock);
        let second=d.shift_word(0).unwrap(); assert_eq!(second.origin,SampleOrigin::UndefinedCompletedClock);
        assert_eq!(d.counters().logical_payload_words,0);
        assert_eq!(d.shift_word(0),Some(ShiftedWord{value:0xbead,origin:SampleOrigin::LogicalF0TestPayload}));
        assert_eq!(d.shift_word(0),Some(ShiftedWord{value:0xfeed,origin:SampleOrigin::LogicalF0TestPayload}));
        assert_eq!(d.shift_word(0),None);
        assert_eq!(d.stop_reason(),Some(StopReason::UnmodeledStatus));
        assert_eq!(d.shift_word(0),None);
    }
    #[test]
    fn explicit_snapshot_is_control_only_and_cannot_recover_halted_or_active_transaction() {
        let mut d=candidate();
        let snapshot=Bcm4329F0::default();
        assert!(!d.install_register_snapshot_for_control(snapshot.clone()));
        init1(&mut d);
        assert!(d.install_register_snapshot_for_control(snapshot.clone()));
        d.select_changed(true);
        assert!(!d.install_register_snapshot_for_control(snapshot.clone()));
        assert!(d.shift_word(0xa004).is_some()); // truncated transaction
        d.select_changed(false);
        assert_eq!(d.stop_reason(),Some(StopReason::IncompleteTransaction));
        assert!(!d.install_register_snapshot_for_control(snapshot));
    }
    #[test]
    fn unsupported_f1_never_returns_chipid_or_other_payload() {
        let mut d=candidate(); init1(&mut d); d.select_changed(true);
        let header=GspiHeader::new(false,true,1,0x8000,4).unwrap();
        let bytes=header.to_guest_le();
        assert_eq!(d.shift_word(u16::from_le_bytes([bytes[0],bytes[1]])).unwrap().origin,SampleOrigin::UndefinedCompletedClock);
        assert_eq!(d.shift_word(u16::from_le_bytes([bytes[2],bytes[3]])).unwrap().origin,SampleOrigin::UndefinedCompletedClock);
        assert_eq!(d.shift_word(0),None);
        assert_eq!(d.stop_reason(),Some(StopReason::UnsupportedCommand(header)));
        assert_eq!(d.counters().logical_payload_words,0);
    }
}
