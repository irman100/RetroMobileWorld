//! Detached, documented BCM4329 Function-0 candidate register model.
//!
//! Source: public Broadcom 4329-DS105-R, Dec 3 2010, Fig. 18 pp. 56,
//! Boot-Up Sequence p. 59, Table 7 pp. 60–61. Not proof this silicon/revision
//! was fitted to RM-614. Does not implement SpiTarget/WlanBoardTarget, power
//! timing, physical word ordering, INIT1, clock-ready, chip ID, IRQ or WLAN.
//! All returned register values are logical integers, not samples on MISO.

use crate::gspi_header::GspiHeader;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccessError {
    WrongDirection,
    UnsupportedFunction(u8),
    UnsupportedRegister(u32),
    UnsupportedWidth { address: u32, bytes: u16 },
    ReadOnly(u32),
    ReservedBits(u32),
    ValueTooWide,
    UnmodeledDynamicState(u32),
}

/// Exact logical width and numerical register value, independent of wire layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RegisterValue {
    pub bytes: u8,
    pub value: u32,
}

/// Function-0 bus settings defined in the vendor table. This describes the
/// settings after a logical write, not a physical clock or signal generator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BusSettings {
    pub word_bits: u8,
    pub big_endian: bool,
    pub high_speed: bool,
    pub interrupt_active_high: bool,
    pub wake_requested: bool,
    pub response_delay_bytes: u8,
    pub delay_all_functions: bool,
    pub status_enabled: bool,
    pub interrupt_with_status: bool,
}

impl BusSettings {
    /// Vendor-defined configured delay for reads, before physical timing.
    pub fn configured_read_delay_bytes(self, function: u8) -> Option<u8> {
        if function > 3 { return None; }
        Some(if self.delay_all_functions || function == 1 {
            self.response_delay_bytes
        } else { 0 })
    }

    /// Number of bytes in the configured status trailer, NOT a status value.
    pub fn configured_status_trailer_bytes(self) -> u8 {
        if self.status_enabled { 4 } else { 0 }
    }
}

/// Figure 18 defines raw zero as 2048 for this candidate's *normal* command.
/// This does not make the guest's eight-zero INIT1 burst a normal command.
pub fn command_length_bytes(header: GspiHeader) -> u16 {
    match header.length_field() { 0 => 2048, n => n }
}

/// Logical phases for a single candidate 32-bit Function-0 write-read.
/// During command/delay the device documentation does not specify meaningful
/// MISO data. During the status trailer live status is also unmodeled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadPhase {
    Command,
    ResponseDelay,
    LogicalData(RegisterValue),
    UnmodeledStatus,
    Complete,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReadPlan {
    delay_clocks: u32,
    status_clocks: u32,
    value: RegisterValue,
}

impl ReadPlan {
    /// Interpret normal write-read timing from Figs. 19/20. `clocks` is the
    /// logical count since CS assertion, NOT a clock synthesized by this code.
    /// This API never yields a physical MISO bit or status word.
    pub fn phase_after_clocks(self, clocks: u32) -> ReadPhase {
        let data_start = 32 + self.delay_clocks;
        let status_start = data_start + 32;
        if clocks < 32 { ReadPhase::Command }
        else if clocks < data_start { ReadPhase::ResponseDelay }
        else if clocks < status_start { ReadPhase::LogicalData(self.value) }
        else if clocks < status_start + self.status_clocks { ReadPhase::UnmodeledStatus }
        else { ReadPhase::Complete }
    }
}

/// Table-7 snapshot at reset; power acquisition/clock timing deliberately absent.
/// When wake is requested, dynamic status/info registers cease to be modeled;
/// a real backend will need to implement the clock, FIFO and interrupt states.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bcm4329F0 {
    control: u8,
    delay: u8,
    status_control: u8,
    interrupt_enable: u16,
    scratch: u32,
    wake_requested: bool,
    dynamic_state_unknown: bool,
}

impl Default for Bcm4329F0 {
    fn default() -> Self {
        Self { control: 0x30, delay: 4, status_control: 1,
            interrupt_enable: 0xe0e7, scratch: 0,
            wake_requested: false, dynamic_state_unknown: false }
    }
}

impl Bcm4329F0 {
    /// Called by an experiment only after the candidate logical reset event.
    pub fn reset(&mut self) { *self = Self::default(); }

    pub fn settings(&self) -> BusSettings {
        BusSettings {
            word_bits: if self.control & 1 != 0 { 32 } else { 16 },
            big_endian: self.control & 2 != 0,
            high_speed: self.control & 0x10 != 0,
            interrupt_active_high: self.control & 0x20 != 0,
            wake_requested: self.wake_requested,
            response_delay_bytes: self.delay,
            delay_all_functions: self.status_control & 4 != 0,
            status_enabled: self.status_control & 1 != 0,
            interrupt_with_status: self.status_control & 2 != 0,
        }
    }

    fn address_and_width(header: GspiHeader, write: bool) -> Result<(u32, u8), AccessError> {
        if header.is_write() != write { return Err(AccessError::WrongDirection); }
        if header.function() != 0 { return Err(AccessError::UnsupportedFunction(header.function())); }
        // Restrict this model to a single addressed register with its published
        // width. A fixed/ascending command over one entire register (e.g.
        // the actual guest's fixed read of the 32-bit test register) is accepted;
        // multi-register bursts or partial accesses require more framing evidence.
        let address = header.address();
        let width = match address {
            0x00..=0x02 => 1,
            // Interrupt register is exposed as two byte addresses in Table 7.
            // Also allow its contiguous low+high 16-bit access at 0x04.
            0x04 if header.length_field() == 2 => 2,
            0x04 | 0x05 => 1,
            0x06 | 0x0c | 0x0e | 0x10 => 2,
            0x08 | 0x14 | 0x18 => 4,
            _ => return Err(AccessError::UnsupportedRegister(address)),
        };
        if command_length_bytes(header) != width as u16 {
            return Err(AccessError::UnsupportedWidth { address, bytes: command_length_bytes(header) });
        }
        Ok((address, width))
    }

    /// Only static logical registers and the documented *reset* values of
    /// dynamic registers are represented. No guessed response is produced.
    pub fn read(&self, header: GspiHeader) -> Result<RegisterValue, AccessError> {
        let (address, bytes) = Self::address_and_width(header, false)?;
        let value = match address {
            // Bit 7 is the wake command. Table 7 does not specify when it
            // clears, so the readback of this bit is not guessed after wake.
            0x00 if self.dynamic_state_unknown => return Err(AccessError::UnmodeledDynamicState(address)),
            0x00 => self.control as u32,
            0x01 => self.delay as u32,
            0x02 => self.status_control as u32,
            0x06 => self.interrupt_enable as u32,
            0x14 => 0xfeed_bead,
            0x18 => self.scratch,
            0x04 | 0x05 | 0x08 | 0x0c | 0x0e | 0x10 if self.dynamic_state_unknown =>
                return Err(AccessError::UnmodeledDynamicState(address)),
            0x04 | 0x05 | 0x08 => 0,
            // Enabled at reset, not ready. Packet size fields are expressed
            // as the documented value shifted to their bit positions.
            0x0c => (0x40 << 2) | 1,
            0x0e | 0x10 => (0x800 << 2) | 1,
            _ => unreachable!("validated F0 register"),
        };
        Ok(RegisterValue { bytes, value })
    }

    /// Detached timing plan for one complete 32-bit F0 read only. A narrower
    /// register may need controller-specific word padding; it is not guessed.
    /// A distinct CS command/read transaction and INIT1 are not handled here.
    pub fn plan_write_read_32(&self, header: GspiHeader) -> Result<ReadPlan, AccessError> {
        let value = self.read(header)?;
        if value.bytes != 4 { return Err(AccessError::UnsupportedWidth {
            address: header.address(), bytes: value.bytes as u16 }); }
        let settings = self.settings();
        Ok(ReadPlan {
            delay_clocks: settings.configured_read_delay_bytes(0).unwrap() as u32 * 8,
            status_clocks: settings.configured_status_trailer_bytes() as u32 * 8,
            value,
        })
    }

    /// Apply a logical host register write, checking direction, width and
    /// defined bits before mutation. No synthetic clock/IRQ/data-ready follows.
    pub fn write(&mut self, header: GspiHeader, value: u32) -> Result<(), AccessError> {
        let (address, bytes) = Self::address_and_width(header, true)?;
        if bytes < 4 && value >= (1u32 << (bytes * 8)) { return Err(AccessError::ValueTooWide); }
        match address {
            0x00 => {
                if value & !0xb3 != 0 { return Err(AccessError::ReservedBits(address)); }
                self.control = value as u8;
                if value & 0x80 != 0 {
                    self.wake_requested = true;
                    self.dynamic_state_unknown = true;
                }
            }
            0x01 => self.delay = value as u8,
            0x02 => {
                if value & !7 != 0 { return Err(AccessError::ReservedBits(address)); }
                self.status_control = value as u8;
            }
            // Interrupt bit 0 is W1C; no other host write to this register is
            // defined. We do not model a live interrupt source after wake.
            0x04 => {
                if value & !1 != 0 { return Err(AccessError::ReservedBits(address)); }
                if self.dynamic_state_unknown { return Err(AccessError::UnmodeledDynamicState(address)); }
            }
            0x06 => self.interrupt_enable = value as u16,
            0x18 => self.scratch = value,
            0x05 | 0x08 | 0x0c | 0x0e | 0x10 | 0x14 => return Err(AccessError::ReadOnly(address)),
            _ => unreachable!("validated F0 register"),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(write: bool, function: u8, address: u32, length: u16) -> GspiHeader {
        GspiHeader::new(write, true, function, address, length).unwrap()
    }

    #[test]
    fn exact_rm614_init2_fixed_read_and_normal_test_read_are_logical_only() {
        let model = Bcm4329F0::default();
        for bytes in [[0x04, 0xa0, 0, 0], [0x04, 0xa0, 0, 0x40]] {
            assert_eq!(model.read(GspiHeader::from_guest_le(bytes)),
                Ok(RegisterValue { bytes: 4, value: 0xfeed_bead }));
        }
        // This is the published logical test register, not a returned bus word.
    }

    #[test]
    fn documented_normal_init2_read_plan_gates_data_on_command_and_delay() {
        let mut model = Bcm4329F0::default();
        let init2 = GspiHeader::from_guest_le([4,0xa0,0,0]);
        let plan = model.plan_write_read_32(init2).unwrap();
        let logical_test = ReadPhase::LogicalData(RegisterValue { bytes: 4, value: 0xfeed_bead });
        assert_eq!(plan.phase_after_clocks(16),ReadPhase::Command);
        assert_eq!(plan.phase_after_clocks(31),ReadPhase::Command);
        // Reset response delay applies to F1, not F0. The 32-bit data phase
        // and 32-bit trailer match the guest's eight requested RX bytes.
        assert_eq!(plan.phase_after_clocks(32),logical_test);
        assert_eq!(plan.phase_after_clocks(63),logical_test);
        assert_eq!(plan.phase_after_clocks(64),ReadPhase::UnmodeledStatus);
        assert_eq!(plan.phase_after_clocks(95),ReadPhase::UnmodeledStatus);
        assert_eq!(plan.phase_after_clocks(96),ReadPhase::Complete);
        model.write(header(true,0,1,1),16).unwrap();
        model.write(header(true,0,2,1),4).unwrap(); // delay all, status off
        let plan=model.plan_write_read_32(init2).unwrap();
        assert_eq!(plan.phase_after_clocks(32),ReadPhase::ResponseDelay);
        assert_eq!(plan.phase_after_clocks(159),ReadPhase::ResponseDelay);
        assert_eq!(plan.phase_after_clocks(160),logical_test);
        assert_eq!(plan.phase_after_clocks(192),ReadPhase::Complete);
    }

    #[test]
    fn published_table7_reset_snapshot_and_configuration() {
        let model = Bcm4329F0::default();
        for (address, len, value) in [(0,1,0x30),(1,1,4),(2,1,1),(4,1,0),(5,1,0),
            (6,2,0xe0e7),(8,4,0),(0x0c,2,0x0101),(0x0e,2,0x2001),
            (0x10,2,0x2001),(0x14,4,0xfeed_bead),(0x18,4,0)] {
            assert_eq!(model.read(header(false,0,address,len)),
                Ok(RegisterValue { bytes: len as u8, value }));
        }
        let s = model.settings();
        assert_eq!(s.word_bits,16); assert!(!s.big_endian); assert!(s.high_speed);
        assert!(s.interrupt_active_high); assert!(!s.wake_requested);
        assert_eq!(s.configured_read_delay_bytes(0),Some(0));
        assert_eq!(s.configured_read_delay_bytes(1),Some(4));
        assert_eq!(s.configured_status_trailer_bytes(),4);
    }

    #[test]
    fn actual_guest_control_writes_update_only_proven_fields() {
        for control in [0x80, 0x90] {
            let mut model = Bcm4329F0::default();
            model.write(GspiHeader::from_guest_le([1,0,0,0xc0]),control).unwrap();
            model.write(GspiHeader::from_guest_le([1,8,0,0xc0]),0x10).unwrap();
            model.write(GspiHeader::from_guest_le([1,0x10,0,0xc0]),7).unwrap();
            model.write(GspiHeader::from_guest_le([2,0x30,0,0xc0]),0x20bf).unwrap();
            let s = model.settings();
            assert!(s.wake_requested); assert_eq!(s.high_speed, control==0x90);
            assert_eq!(s.word_bits,16); assert!(!s.big_endian);
            assert_eq!(s.configured_read_delay_bytes(0),Some(16));
            assert_eq!(s.configured_read_delay_bytes(1),Some(16));
            assert!(s.interrupt_with_status); assert_eq!(s.configured_status_trailer_bytes(),4);
            assert_eq!(model.read(header(false,0,6,2)).unwrap().value,0x20bf);
            for address in [0,4,5,8,0x0c,0x0e,0x10] {
                let len=match address { 0|4|5 => 1, 8 => 4, _ => 2 };
                assert_eq!(model.read(header(false,0,address,len)),Err(AccessError::UnmodeledDynamicState(address)));
            }
        }
    }

    #[test]
    fn later_guest_16_byte_delay_aligns_exact_tx20_rx8_but_not_reset_init2() {
        let mut model=Bcm4329F0::default();
        let read=GspiHeader::from_guest_le([4,0xa0,0,0x40]);
        let logical_test=ReadPhase::LogicalData(RegisterValue{bytes:4,value:0xfeed_bead});
        let reset=model.plan_write_read_32(read).unwrap();
        assert_eq!(reset.phase_after_clocks(32),logical_test);
        assert_eq!(reset.phase_after_clocks(64),ReadPhase::UnmodeledStatus);
        assert_eq!(reset.phase_after_clocks(160),ReadPhase::Complete);
        model.write(GspiHeader::from_guest_le([1,0,0,0xc0]),0x80).unwrap();
        model.write(GspiHeader::from_guest_le([1,8,0,0xc0]),16).unwrap();
        model.write(GspiHeader::from_guest_le([1,0x10,0,0xc0]),7).unwrap();
        let configured=model.plan_write_read_32(read).unwrap();
        assert_eq!(configured.phase_after_clocks(31),ReadPhase::Command);
        assert_eq!(configured.phase_after_clocks(32),ReadPhase::ResponseDelay);
        assert_eq!(configured.phase_after_clocks(159),ReadPhase::ResponseDelay);
        assert_eq!(configured.phase_after_clocks(160),logical_test);
        assert_eq!(configured.phase_after_clocks(191),logical_test);
        assert_eq!(configured.phase_after_clocks(192),ReadPhase::UnmodeledStatus);
        assert_eq!(configured.phase_after_clocks(223),ReadPhase::UnmodeledStatus);
        assert_eq!(configured.phase_after_clocks(224),ReadPhase::Complete);
    }

    #[test]
    fn width_byte_order_and_status_delay_modes_do_not_generate_wire_bytes() {
        let mut model=Bcm4329F0::default();
        model.write(header(true,0,0,1),0x03).unwrap();
        model.write(header(true,0,1,1),0x11).unwrap();
        model.write(header(true,0,2,1),0x04).unwrap();
        let s=model.settings();
        assert_eq!(s.word_bits,32); assert!(s.big_endian); assert!(!s.high_speed);
        assert_eq!(s.configured_status_trailer_bytes(),0);
        assert_eq!(s.configured_read_delay_bytes(3),Some(17));
        assert_eq!(s.configured_read_delay_bytes(4),None);
        // A logical test value is order-independent; physical serialization
        // for RM614's 16-bit controller is deliberately outside this model.
        assert_eq!(model.read(header(false,0,0x14,4)).unwrap().value,0xfeed_bead);
    }

    #[test]
    fn scratch_roundtrip_readonly_reserved_and_width_fail_atomically() {
        let mut model=Bcm4329F0::default();
        model.write(header(true,0,0x18,4),0x1234_a789).unwrap();
        assert_eq!(model.read(header(false,0,0x18,4)).unwrap().value,0x1234_a789);
        let before=model.clone();
        assert_eq!(model.write(header(true,0,0x14,4),0),Err(AccessError::ReadOnly(0x14)));
        assert_eq!(model.write(header(true,0,2,1),8),Err(AccessError::ReservedBits(2)));
        assert_eq!(model.write(header(true,0,1,1),256),Err(AccessError::ValueTooWide));
        assert_eq!(model.write(header(true,0,6,1),0),Err(AccessError::UnsupportedWidth{address:6,bytes:1}));
        assert_eq!(model.write(header(false,0,0,1),0),Err(AccessError::WrongDirection));
        assert_eq!(model,before); model.reset();
        assert_eq!(model,Bcm4329F0::default());
    }

    #[test]
    fn published_length_zero_is_2048_and_init1_and_non_f0_are_not_answered() {
        let mut model=Bcm4329F0::default();
        let zero=GspiHeader::from_guest_le([0;4]);
        assert_eq!(command_length_bytes(zero),2048);
        assert_eq!(model.read(zero),Err(AccessError::UnsupportedWidth{address:0,bytes:2048}));
        let before=model.clone();
        for function in [1,2,3] {
            assert_eq!(model.read(header(false,function,0x8000,4)),Err(AccessError::UnsupportedFunction(function)));
            assert_eq!(model.write(header(true,function,0,4),0),Err(AccessError::UnsupportedFunction(function)));
        }
        assert_eq!(model,before);
        assert_eq!(model.read(header(false,0,3,1)),Err(AccessError::UnsupportedRegister(3)));
    }
}
