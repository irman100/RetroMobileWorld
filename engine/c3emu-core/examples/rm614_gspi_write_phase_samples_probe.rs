//! Experimental proof of the original RM-614 polling WRITE loop's handling
//! of undefined command-phase samples. Not a WLAN target or electrical claim.
//! Run with scripts/run_rm614_spi_probe.py and the exact owner archive only.
//! Does NOT alter the ordinary no-target host, send a chip ID, or make a
//! response valid. Test endpoint explicitly supplies arbitrary sampled words
//! *only* for the controlled write interval, then ceases to respond.
use c3emu::{
    bcm4329_f0::{Bcm4329F0, ReadPhase, RegisterValue},
    boot::{setup, BootOptions},
    gspi_header::GspiHeader,
    machine::{parse_mmio_model, Machine, DEFAULT_MMIO_MODEL},
    spi::{SpiTarget, WlanBoardTarget},
    storage::{Backend, MemDisks},
    uc::RegisterARM,
};
use std::{cell::RefCell, collections::BTreeMap, fs, rc::Rc};

struct WritePhaseSampleProbe {
    // These are arbitrary concrete representatives of undefined MISO bits,
    // not device responses. The endpoint cannot respond after this interval.
    samples: Vec<u16>,
    observed_tx: Rc<RefCell<Vec<u16>>>,
    power: bool,
    selected: bool,
}

impl SpiTarget for WritePhaseSampleProbe {
    fn transfer_word(&mut self, word: u16) -> Option<u16> {
        assert!(self.power && self.selected);
        let mut observed = self.observed_tx.borrow_mut();
        let index = observed.len();
        observed.push(word);
        self.samples.get(index).copied()
    }
}

impl WlanBoardTarget for WritePhaseSampleProbe {
    fn power_changed(&mut self, value: bool) { self.power = value; }
    fn select_changed(&mut self, value: bool) { self.selected = value; }
}

fn write_case(firmware: &[u8], ppm: &[u8], words: &[u16], samples: &[u16]) -> u64 {
    assert_eq!(words.len(), samples.len());
    let buffer = 0x0010_0100;
    let disks: MemDisks = Rc::new(RefCell::new(BTreeMap::new()));
    let mut m = Machine::new(0, parse_mmio_model(DEFAULT_MMIO_MODEL).unwrap()).unwrap();
    setup(&mut m, firmware, Some(ppm), BootOptions {
        oslog_echo: false, isi: false, storage: Backend::Memory(disks),
    }).expect("setup verified owner archive");
    let generated: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
    m.uc.mem_write(buffer, &generated).unwrap();
    let observed_tx = Rc::new(RefCell::new(Vec::new()));
    {
        let mut state = m.st.borrow_mut();
        state.spi.attach_wlan_board_target(Box::new(WritePhaseSampleProbe {
            samples: samples.to_vec(), observed_tx: Rc::clone(&observed_tx),
            power: false, selected: false,
        }));
        // Explicit test setup uses the verified logical board bracket. No
        // endpoint exists in the default emulator and no IRQ is generated.
        c3emu::spi::write(&mut state.spi, 0x088c_e014, 4, 1 << 24);
        c3emu::spi::write(&mut state.spi, 0x088d_103c, 1, 0x81);
        c3emu::spi::write(&mut state.spi, 0x088d_103c, 1, 0x80);
        c3emu::spi::write(&mut state.spi, 0x088d_0004, 1, 2);
    }
    m.iolog(0x088d_0000, 0x2000).unwrap();
    // Existing isolated probe starts at the original inner loop. R4 is a
    // halfword index, R6 the word count; don't change guest code or PC branches.
    m.uc.reg_write(RegisterARM::R2, 0x088d_0000).unwrap();
    m.uc.reg_write(RegisterARM::R4, 0).unwrap();
    m.uc.reg_write(RegisterARM::R1, 0x8000).unwrap();
    m.uc.reg_write(RegisterARM::R5, buffer).unwrap();
    m.uc.reg_write(RegisterARM::R6, words.len() as u64).unwrap();
    let flag = buffer + 0x100;
    m.uc.mem_write(flag, &[0; 8]).unwrap();
    m.uc.reg_write(RegisterARM::R7, flag).unwrap();
    // At the end of the loop, the original flag load overwrites the final
    // sampled word in R0 before the unrelated OS helper. Stop here, not at a
    // fake successful function return; no full OS context has been supplied.
    m.hle_stop(0x8073_a862, "write_phase_finished_before_os_helper");
    let reason = m.run_fast(0x8073_a839, 2048, |_| true);
    assert!(reason.contains("write_phase_finished_before_os_helper"), "{reason}");
    assert_eq!(m.uc.reg_read(RegisterARM::R4).unwrap(), words.len() as u64);
    assert_eq!(m.uc.reg_read(RegisterARM::R0).unwrap(), 0);
    assert_eq!(&*observed_tx.borrow(), words);
    let state = m.st.borrow();
    assert_eq!(state.spi.tx_word_count(), words.len() as u64);
    assert_eq!(state.spi.rx_word_count(), words.len() as u64);
    let reads: Vec<_> = state.events.iter().filter_map(|(_, e)| {
        if e.starts_with("io R2 0x088d0008 = 0x") {
            Some(u16::from_str_radix(e.split_whitespace().nth(4).unwrap().trim_start_matches("0x"), 16).unwrap())
        } else { None }
    }).collect();
    assert_eq!(reads, samples, "actual guest must read each controlled sampled word");
    state.icount
}

fn main() {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    assert_eq!(args.len(), 4, "use scripts/run_rm614_spi_probe.py owner archive");
    assert_eq!(args[3], "fixed");
    let fw = fs::read(&args[0]).expect("owner MCUSW");
    let ppm = fs::read(&args[1]).expect("owner PPM");

    // Real guest INIT1 constructor emits eight zero bytes; original polling
    // helper also writes the two INIT2 header halfwords before any payload.
    // Test representative high/low and walking bit values independent of any
    // assumed MISO idle voltage. All sixteen positions are exercised across
    // the basis cases. This tests original control flow, not an actual device.
    let mut policies = vec![[0; 4], [0xffff; 4], [0xaaaa, 0x5555, 0xa5a5, 0x5a5a]];
    // Eight pairs of walking-one and walking-zero words; exercises every bit
    // position, both possible fixed levels, and mixed samples in one burst.
    for pair in 0..8 {
        let a = 1u16 << (2 * pair);
        let b = 1u16 << (2 * pair + 1);
        policies.push([a, b, !a, !b]);
        policies.push([!a, !b, a, b]);
    }
    let mut init1_count = None;
    let mut init2_command_count = None;
    for samples in &policies {
        let count = write_case(&fw, &ppm, &[0, 0, 0, 0], samples);
        assert_eq!(count, *init1_count.get_or_insert(count));
        let count = write_case(&fw, &ppm, &[0xa004, 0], &samples[..2]);
        assert_eq!(count, *init2_command_count.get_or_insert(count));
    }
    // Separate documented *logical* candidate F0 write-read phase check.
    // No physical order, bit levels or status values are supplied to the guest.
    let f0 = Bcm4329F0::default();
    let init2 = GspiHeader::from_guest_le([4, 0xa0, 0, 0]);
    let plan = f0.plan_write_read_32(init2).unwrap();
    assert_eq!(plan.phase_after_clocks(16), ReadPhase::Command);
    assert_eq!(plan.phase_after_clocks(31), ReadPhase::Command);
    assert_eq!(plan.phase_after_clocks(32), ReadPhase::LogicalData(RegisterValue { bytes: 4, value: 0xfeed_bead }));
    assert_eq!(plan.phase_after_clocks(64), ReadPhase::UnmodeledStatus);
    assert_eq!(plan.phase_after_clocks(96), ReadPhase::Complete);
    println!("undefined_sample_policies={} init1_words=4 init1_instructions={} init2_command_words=2 init2_instructions={} logical_test_plan=verified; physical_MISO_and_status=unmodeled", policies.len(), init1_count.unwrap(), init2_command_count.unwrap());
}
