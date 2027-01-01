//! Minimal, firmware-observed Nokia RAP3G SPI master register model.
//!
//! This is the SoC host controller only. It deliberately does not impersonate a
//! Broadcom WLAN device: an RX word is produced only by an explicitly attached
//! SpiTarget. The optional, explicitly attached board endpoint uses the observed
//! guest logical power/transaction signals. Actual electrical timing and gSPI
//! protocol remain separate; no WLAN chip is attached by default.
//!
//! Confirmed by RM-614 MCUSW 08.71:
//! - 0x088D0008 is accessed as a 16-bit data/FIFO port;
//! - 0x088D000C is read as a byte; bit 1 is tested before a write to +0x08,
//!   and bit 2 is tested before reading a returned halfword from +0x08;
//! - 0x088D0004 is changed by SPI_Set_Master_Mode (bit 1 is enabled);
//! - 0x088D0010 is written with 2 by SPI_Set_Clock;
//! - 0x088D0018 bit 0 is checked as RxFIFO overrun;
//! - writing 1 to 0x088D0020 follows the overrun check.
//!
//! FIFO depth, clock timing, most control bits and reset defaults are not yet
//! established. This first slice uses an immediate one-word host hand-off and
//! an unbounded software RX queue. It does not claim cycle-accurate FIFO timing.

use std::collections::VecDeque;

pub const SPI_BASE: u64 = 0x088D_0000;
const CONFIG0: u64 = SPI_BASE;
const CONTROL: u64 = SPI_BASE + 0x04;
const DATA: u64 = SPI_BASE + 0x08;
const STATUS: u64 = SPI_BASE + 0x0C;
const CLOCK_MODE: u64 = SPI_BASE + 0x10;
const CONFIG14: u64 = SPI_BASE + 0x14;
const ERROR_STATUS: u64 = SPI_BASE + 0x18;
const ERROR_CLEAR: u64 = SPI_BASE + 0x20;
const CONFIG24: u64 = SPI_BASE + 0x24;

// Owner's research-device capture and MCUSW WlanHpaImpl/SPIDRV paths.
// The IOCR2 values are guest logical transaction markers, not a claim about
// physical pad polarity or bit order.
const WLAN_POWER_GPIO: u64 = 0x088C_E014;
const WLAN_POWER_MASK: u32 = 1 << 24;
const WLAN_IOCR2: u64 = 0x088D_103C;
const WLAN_BEGIN: u32 = 0x80;
const WLAN_END: u32 = 0x81;

// Thumb LSLS puts source bit (31 - shift) in N, not (32 - shift).
// MCUSW 08.71: TX check PC 0x8073A83A uses shift 30; RX check
// PC 0x8073A854 and FIFO drain PC 0x8072BB4E use shift 29.
// The prior 0x04 TX-only status caused the guest drain helper to see
// RX-ready forever while reading an empty FIFO. The error helper at
// PC 0x8072BB2E uses shift 31 then BEQ, i.e. tests source bit zero.
const STATUS_TX_READY: u8 = 1 << 1;
const STATUS_RX_READY: u8 = 1 << 2;
const ERROR_RX_OVERRUN: u8 = 1 << 0;
const MASTER_ENABLE: u8 = 1 << 1;
const CLEAR_RX_OVERRUN: u8 = 1 << 0;

/// A target connected to the host controller's serial data pins.
///
/// Returning None represents no responding target / no sampled RX word. This
/// lets the host controller be tested independently without fabricating WLAN
/// firmware replies.
pub trait SpiTarget {
    fn transfer_word(&mut self, tx_word: u16) -> Option<u16>;
}

/// An explicitly supplied board endpoint, not a chip identification or model.
/// Callbacks receive logical board power and transaction bracket changes;
/// implementations alone determine any genuinely sampled receive word.
pub trait WlanBoardTarget: SpiTarget {
    fn power_changed(&mut self, powered: bool);
    fn select_changed(&mut self, selected: bool);
}

#[derive(Default)]
struct BoardLink {
    powered: bool,
    selected: bool,
    target: Option<Box<dyn WlanBoardTarget>>,
}

impl BoardLink {
    fn set_selected(&mut self, selected: bool) {
        let selected = self.powered && selected;
        if self.selected != selected {
            self.selected = selected;
            if let Some(target) = self.target.as_mut() {
                target.select_changed(selected);
            }
        }
    }

    fn set_power(&mut self, powered: bool) {
        if self.powered == powered {
            return;
        }
        if !powered {
            // Close the logical transaction before notifying the endpoint of
            // power-off. Power-on alone must not invent a selection edge.
            self.set_selected(false);
        }
        self.powered = powered;
        if let Some(target) = self.target.as_mut() {
            target.power_changed(powered);
        }
    }

    fn observe_write(&mut self, addr: u64, size: usize, value: u32) {
        match (addr, size) {
            (WLAN_POWER_GPIO, 4) => self.set_power(value & WLAN_POWER_MASK != 0),
            (WLAN_IOCR2, 1) if value == WLAN_BEGIN => self.set_selected(true),
            (WLAN_IOCR2, 1) if value == WLAN_END => self.set_selected(false),
            // No other IOCR2 mode has a verified active transaction meaning.
            (WLAN_IOCR2, 1) => self.set_selected(false),
            _ => {}
        }
    }

    fn attach(&mut self, mut target: Box<dyn WlanBoardTarget>) {
        // The target explicitly receives the existing logical state; attach
        // does not fabricate a bus word or infer a physical chip identity.
        target.power_changed(self.powered);
        target.select_changed(self.selected);
        self.target = Some(target);
    }

    fn detach(&mut self) {
        if let Some(mut target) = self.target.take() {
            target.select_changed(false);
            target.power_changed(false);
        }
    }

    fn transfer(&mut self, value: u16) -> Option<u16> {
        if !self.powered || !self.selected {
            return None;
        }
        self.target.as_mut()?.transfer_word(value)
    }
}

/// Stateful host-controller register model for the firmware-observed subset.
pub struct SpiHost {
    config0: u16,
    control: u8,
    clock_mode: u8,
    config14: u8,
    error_clear: u8,
    config24: u8,
    rx_overrun: bool,
    rx_fifo: VecDeque<u16>,
    target: Option<Box<dyn SpiTarget>>,
    board: BoardLink,
    tx_word_count: u64,
    rx_word_count: u64,
}

impl Default for SpiHost {
    fn default() -> Self {
        Self {
            config0: 0,
            control: 0,
            clock_mode: 0,
            config14: 0,
            error_clear: 0,
            config24: 0,
            rx_overrun: false,
            rx_fifo: VecDeque::new(),
            target: None,
            board: BoardLink::default(),
            tx_word_count: 0,
            rx_word_count: 0,
        }
    }
}

impl SpiHost {
    /// Attach a peripheral endpoint. The endpoint is independent of the SoC
    /// host and can later be backed by the board-connected Broadcom gSPI model.
    pub fn attach_target(&mut self, target: Box<dyn SpiTarget>) {
        if self.board.target.is_some() {
            self.rx_fifo.clear();
        }
        self.board.detach();
        self.target = Some(target);
    }

    /// Attach only a supplied target implementation; no automatic WLAN chip,
    /// response, IRQ or readiness is synthesized by the routing layer.
    pub fn attach_wlan_board_target(&mut self, target: Box<dyn WlanBoardTarget>) {
        self.target = None;
        self.board.detach();
        self.rx_fifo.clear();
        self.board.attach(target);
    }

    pub fn detach_target(&mut self) {
        self.target = None;
        self.board.detach();
        self.rx_fifo.clear();
    }

    /// Explicit test/diagnostic injection; production target traffic should use
    /// attach_target and transfer_word instead.
    pub fn inject_rx_word(&mut self, value: u16) {
        self.rx_fifo.push_back(value);
        self.rx_word_count = self.rx_word_count.saturating_add(1);
    }

    pub fn tx_word_count(&self) -> u64 {
        self.tx_word_count
    }

    pub fn rx_word_count(&self) -> u64 {
        self.rx_word_count
    }

    fn master_enabled(&self) -> bool {
        self.control & MASTER_ENABLE != 0
    }

    fn status(&self) -> u8 {
        let mut value = 0;
        // Firmware's TX-ready check gates a write to the data port. The first
        // implementation has immediate TX hand-off, so the transmit slot is
        // available whenever master mode is enabled.
        if self.master_enabled() {
            value |= STATUS_TX_READY;
        }
        if !self.rx_fifo.is_empty() {
            value |= STATUS_RX_READY;
        }
        value
    }

    fn write_data(&mut self, value: u16) {
        if !self.master_enabled() {
            return;
        }
        self.tx_word_count = self.tx_word_count.saturating_add(1);
        let sampled = if let Some(target) = self.target.as_mut() {
            target.transfer_word(value)
        } else {
            self.board.transfer(value)
        };
        if let Some(rx_word) = sampled {
            self.rx_fifo.push_back(rx_word);
            self.rx_word_count = self.rx_word_count.saturating_add(1);
        }
    }

    fn read_register(&mut self, addr: u64, size: usize) -> Option<u32> {
        match (addr, size) {
            (CONFIG0, 2) => Some(self.config0 as u32),
            (CONTROL, 1) => Some(self.control as u32),
            (DATA, 2) => Some(self.rx_fifo.pop_front().unwrap_or(0) as u32),
            (STATUS, 1) => Some(self.status() as u32),
            (CLOCK_MODE, 1) => Some(self.clock_mode as u32),
            (CONFIG14, 1) => Some(self.config14 as u32),
            (ERROR_STATUS, 1) => Some(if self.rx_overrun { ERROR_RX_OVERRUN as u32 } else { 0 }),
            (ERROR_CLEAR, 1) => Some(self.error_clear as u32),
            (CONFIG24, 1) => Some(self.config24 as u32),
            _ => None,
        }
    }

    fn write_register(&mut self, addr: u64, size: usize, value: u32) {
        // bus::write already forwards all MMIO writes to SPI; observing the
        // two exact-width board signals does not intercept or modify storage.
        self.board.observe_write(addr, size, value);
        match (addr, size) {
            (CONFIG0, 2) => self.config0 = value as u16,
            (CONTROL, 1) => self.control = value as u8,
            (DATA, 2) => self.write_data(value as u16),
            (CLOCK_MODE, 1) => self.clock_mode = value as u8,
            (CONFIG14, 1) => self.config14 = value as u8,
            (ERROR_CLEAR, 1) => {
                self.error_clear = value as u8;
                if value as u8 & CLEAR_RX_OVERRUN != 0 {
                    self.rx_overrun = false;
                }
            }
            (CONFIG24, 1) => self.config24 = value as u8,
            _ => {}
        }
    }
}

/// Return Some(value) only for the MMIO registers implemented here.
/// Unsupported widths fall through to the emulator's existing backing store.
pub fn read(spi: &mut SpiHost, addr: u64, size: usize) -> Option<u32> {
    spi.read_register(addr, size)
}

pub fn write(spi: &mut SpiHost, addr: u64, size: usize, value: u32) {
    spi.write_register(addr, size, value);
}

#[cfg(test)]
mod tests {
    use super::*;

    struct EchoTarget;

    impl SpiTarget for EchoTarget {
        fn transfer_word(&mut self, tx_word: u16) -> Option<u16> {
            Some(tx_word ^ 0xA55A)
        }
    }

    #[derive(Debug, PartialEq, Eq)]
    enum BoardEvent {
        Power(bool),
        Select(bool),
        Word(u16),
    }

    struct ControlledBoard {
        events: std::rc::Rc<std::cell::RefCell<Vec<BoardEvent>>>,
        response: Option<u16>,
    }
    impl SpiTarget for ControlledBoard {
        fn transfer_word(&mut self, word: u16) -> Option<u16> {
            self.events.borrow_mut().push(BoardEvent::Word(word));
            // Test fixture, never a production Broadcom response.
            self.response
        }
    }
    impl WlanBoardTarget for ControlledBoard {
        fn power_changed(&mut self, powered: bool) {
            self.events.borrow_mut().push(BoardEvent::Power(powered));
        }
        fn select_changed(&mut self, selected: bool) {
            self.events.borrow_mut().push(BoardEvent::Select(selected));
        }
    }

    #[test]
    fn observed_board_gate_requires_both_power_and_transaction() {
        let mut spi = SpiHost::default();
        let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        spi.attach_wlan_board_target(Box::new(ControlledBoard {
            events: events.clone(), response: Some(0x1234),
        }));
        write(&mut spi, CONTROL, 1, 2);
        // Unpowered selection and writes do not reach the endpoint.
        write(&mut spi, WLAN_IOCR2, 1, WLAN_BEGIN);
        write(&mut spi, DATA, 2, 0);
        assert_eq!(read(&mut spi, STATUS, 1), Some(2));
        write(&mut spi, WLAN_POWER_GPIO, 4, WLAN_POWER_MASK);
        write(&mut spi, DATA, 2, 0);
        assert_eq!(read(&mut spi, STATUS, 1), Some(2));
        write(&mut spi, WLAN_IOCR2, 1, WLAN_BEGIN);
        assert_eq!(read(&mut spi, STATUS, 1), Some(2)); // sideband alone
        write(&mut spi, DATA, 2, 0);
        assert_eq!(read(&mut spi, STATUS, 1), Some(6));
        assert_eq!(read(&mut spi, DATA, 2), Some(0x1234));
        write(&mut spi, WLAN_IOCR2, 1, WLAN_END);
        write(&mut spi, DATA, 2, 0);
        assert_eq!(read(&mut spi, STATUS, 1), Some(2));
        // Re-open then power off, as a controlled reset test.
        write(&mut spi, WLAN_IOCR2, 1, WLAN_BEGIN);
        write(&mut spi, WLAN_POWER_GPIO, 4, 0);
        write(&mut spi, DATA, 2, 0);
        assert_eq!(read(&mut spi, STATUS, 1), Some(2));
        assert_eq!(spi.rx_word_count(), 1);
        assert_eq!(*events.borrow(), vec![
            BoardEvent::Power(false), BoardEvent::Select(false),
            BoardEvent::Power(true), BoardEvent::Select(true),
            BoardEvent::Word(0), BoardEvent::Select(false),
            BoardEvent::Select(true), BoardEvent::Select(false),
            BoardEvent::Power(false),
        ]);
    }

    #[test]
    fn board_signal_no_target_or_explicit_none_cannot_fabricate_rx() {
        let mut spi = SpiHost::default();
        write(&mut spi, CONTROL, 1, 2);
        write(&mut spi, WLAN_POWER_GPIO, 4, WLAN_POWER_MASK);
        write(&mut spi, WLAN_IOCR2, 1, WLAN_BEGIN);
        write(&mut spi, DATA, 2, 0);
        assert_eq!(read(&mut spi, STATUS, 1), Some(2));
        assert_eq!(spi.rx_word_count(), 0);
        let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        spi.attach_wlan_board_target(Box::new(ControlledBoard {
            events: events.clone(), response: None,
        }));
        // Wrong-width writes must not mutate the gate.
        write(&mut spi, WLAN_POWER_GPIO, 1, 0);
        write(&mut spi, WLAN_IOCR2, 2, WLAN_END);
        assert_eq!(read(&mut spi, STATUS, 1), Some(2));
        write(&mut spi, DATA, 2, 0x1010);
        assert_eq!(read(&mut spi, STATUS, 1), Some(2));
        assert_eq!(spi.rx_word_count(), 0);
        assert_eq!(*events.borrow(), vec![
            BoardEvent::Power(true), BoardEvent::Select(true), BoardEvent::Word(0x1010),
        ]);
        spi.detach_target();
        assert_eq!(read(&mut spi, STATUS, 1), Some(2));
        assert_eq!(*events.borrow(), vec![
            BoardEvent::Power(true), BoardEvent::Select(true), BoardEvent::Word(0x1010),
            BoardEvent::Select(false), BoardEvent::Power(false),
        ]);
        write(&mut spi, DATA, 2, 0);
        assert_eq!(spi.rx_word_count(), 0);
    }

    #[test]
    fn board_sideband_routes_through_real_bus_without_intercepting_backing() {
        use crate::machine::{parse_mmio_model, Machine, DEFAULT_MMIO_MODEL};
        let mut m = Machine::new(0, parse_mmio_model(DEFAULT_MMIO_MODEL).unwrap()).unwrap();
        let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let mut s = m.st.borrow_mut();
        s.spi.attach_wlan_board_target(Box::new(ControlledBoard {
            events: events.clone(), response: Some(0x1234),
        }));
        for (addr, size, val) in [
            (CONTROL, 1, 2),
            (WLAN_IOCR2, 1, WLAN_END),
            (WLAN_POWER_GPIO, 4, 0x21400000),
            (WLAN_IOCR2, 1, WLAN_BEGIN),
        ] {
            crate::bus::write(&mut m.uc, &mut s, "soc", addr, size, val);
            assert_eq!(crate::bus::read(&mut m.uc, &mut s, "soc", addr, size), val);
        }
        assert_eq!(crate::bus::read(&mut m.uc, &mut s, "soc", STATUS, 1), 2);
        crate::bus::write(&mut m.uc, &mut s, "soc", DATA, 2, 0);
        assert_eq!(crate::bus::read(&mut m.uc, &mut s, "soc", STATUS, 1), 6);
        assert_eq!(crate::bus::read(&mut m.uc, &mut s, "soc", DATA, 2), 0x1234);
        crate::bus::write(&mut m.uc, &mut s, "soc", WLAN_IOCR2, 1, WLAN_END);
        crate::bus::write(&mut m.uc, &mut s, "soc", WLAN_POWER_GPIO, 4, 0x20400000);
        assert_eq!(crate::bus::read(&mut m.uc, &mut s, "soc", WLAN_POWER_GPIO, 4), 0x20400000);
        assert_eq!(*events.borrow(), vec![
            BoardEvent::Power(false), BoardEvent::Select(false),
            BoardEvent::Power(true), BoardEvent::Select(true),
            BoardEvent::Word(0), BoardEvent::Select(false), BoardEvent::Power(false),
        ]);
        assert_eq!(s.spi.rx_word_count(), 1);
        assert_eq!(crate::bus::read(&mut m.uc, &mut s, "soc", STATUS, 1), 2);
    }

    #[test]
    fn board_reset_and_unknown_mode_cannot_select_or_make_data_ready() {
        let mut spi = SpiHost::default();
        let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        spi.attach_wlan_board_target(Box::new(ControlledBoard {
            events: events.clone(), response: Some(0x1234),
        }));
        write(&mut spi, CONTROL, 1, 2);
        write(&mut spi, WLAN_POWER_GPIO, 4, WLAN_POWER_MASK);
        write(&mut spi, WLAN_IOCR2, 1, WLAN_BEGIN);
        // An unproven SSX mode is conservatively not a logical begin.
        write(&mut spi, WLAN_IOCR2, 1, 1);
        write(&mut spi, DATA, 2, 0);
        assert_eq!(spi.rx_word_count(), 0);
        // Cold host reset creates fresh board state and no attached chip.
        spi = SpiHost::default();
        assert_eq!(read(&mut spi, STATUS, 1), Some(0));
        write(&mut spi, CONTROL, 1, 2);
        write(&mut spi, DATA, 2, 0);
        assert_eq!(read(&mut spi, STATUS, 1), Some(2));
        assert_eq!(spi.rx_word_count(), 0);
    }

    #[test]
    fn master_enable_exposes_tx_ready_without_fabricating_rx_data() {
        let mut spi = SpiHost::default();
        assert_eq!(read(&mut spi, STATUS, 1), Some(0));

        write(&mut spi, CONTROL, 1, MASTER_ENABLE as u32);
        assert_eq!(read(&mut spi, STATUS, 1), Some(STATUS_TX_READY as u32));

        write(&mut spi, DATA, 2, 0x1234);
        assert_eq!(spi.tx_word_count(), 1);
        assert_eq!(read(&mut spi, STATUS, 1), Some(STATUS_TX_READY as u32));
        assert_eq!(spi.rx_word_count(), 0);
    }

    // Use literal shift counts and expected byte values from the firmware
    // contract, not the model constants, to detect an incorrect bit assignment.
    fn thumb_negative(value: u32, shift: u32) -> bool {
        value.wrapping_shl(shift) & 0x8000_0000 != 0
    }

    #[test]
    fn rm614_tx_only_status_does_not_enter_rx_fifo_drain_loop() {
        let mut spi = SpiHost::default();
        write(&mut spi, CONTROL, 1, 0x02);
        let status = read(&mut spi, STATUS, 1).unwrap();
        assert_eq!(status, 0x02);
        assert!(thumb_negative(status, 30), "TX-ready must exit BPL polling");
        assert!(!thumb_negative(status, 29), "empty RX must not branch BMI");
        // The historic capture's value 0x04 triggered exactly the wrong branch.
        assert!(!thumb_negative(0x04, 30));
        assert!(thumb_negative(0x04, 29));
        assert_eq!(spi.rx_word_count(), 0);
    }

    #[test]
    fn rm614_rx_fifo_drain_exits_after_consuming_actual_word() {
        let mut spi = SpiHost::default();
        spi.attach_target(Box::new(EchoTarget));
        write(&mut spi, CONTROL, 1, 0x02);
        write(&mut spi, DATA, 2, 0x1234);
        let status = read(&mut spi, STATUS, 1).unwrap();
        assert_eq!(status, 0x06);
        assert!(thumb_negative(status, 29));
        assert_eq!(read(&mut spi, DATA, 2), Some(0xB76E));
        assert_eq!(read(&mut spi, STATUS, 1), Some(0x02));
        assert!(!thumb_negative(read(&mut spi, STATUS, 1).unwrap(), 29));
    }

    #[test]
    fn rm614_overrun_check_tests_bit_zero_via_thumb_zero_flag() {
        let mut spi = SpiHost::default();
        spi.rx_overrun = true;
        let status = read(&mut spi, ERROR_STATUS, 1).unwrap();
        assert_eq!(status, 0x01);
        assert_ne!(status.wrapping_shl(31), 0);
        assert_eq!(0x80u32.wrapping_shl(31), 0);
        write(&mut spi, ERROR_CLEAR, 1, 1);
        assert_eq!(read(&mut spi, ERROR_STATUS, 1), Some(0));
    }

    #[test]
    fn attached_target_response_sets_rx_ready_until_data_word_is_read() {
        let mut spi = SpiHost::default();
        spi.attach_target(Box::new(EchoTarget));
        write(&mut spi, CONTROL, 1, MASTER_ENABLE as u32);

        write(&mut spi, DATA, 2, 0x1234);
        assert_eq!(
            read(&mut spi, STATUS, 1),
            Some((STATUS_TX_READY | STATUS_RX_READY) as u32)
        );
        assert_eq!(read(&mut spi, DATA, 2), Some((0x1234 ^ 0xA55A) as u32));
        assert_eq!(read(&mut spi, STATUS, 1), Some(STATUS_TX_READY as u32));
        assert_eq!(spi.tx_word_count(), 1);
        assert_eq!(spi.rx_word_count(), 1);
    }

    #[test]
    fn observed_overrun_clear_write_clears_rx_overrun_flag() {
        let mut spi = SpiHost::default();
        spi.rx_overrun = true;
        assert_eq!(
            read(&mut spi, ERROR_STATUS, 1),
            Some(ERROR_RX_OVERRUN as u32)
        );
        write(&mut spi, ERROR_CLEAR, 1, CLEAR_RX_OVERRUN as u32);
        assert_eq!(read(&mut spi, ERROR_STATUS, 1), Some(0));
    }

    #[test]
    fn register_widths_are_not_silently_aliased() {
        let mut spi = SpiHost::default();
        write(&mut spi, CONFIG0, 1, 0xFF);
        assert_eq!(read(&mut spi, CONFIG0, 2), Some(0));
        write(&mut spi, CONTROL, 2, 0xFFFF);
        assert_eq!(read(&mut spi, CONTROL, 1), Some(0));
    }
}
