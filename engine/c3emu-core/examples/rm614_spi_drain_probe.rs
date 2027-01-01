//! Optional local regression with verified, user-supplied RM-614 MCUSW.
//! Not a cold boot, WLAN test, or production guest patch. No firmware output.
//! Use scripts/run_rm614_spi_probe.py to verify the exact archive and supply
//! the matching MR components in a private temporary directory.
use c3emu::{
    boot::{setup, BootOptions},
    content::to_disk,
    machine::{parse_mmio_model, Machine, DEFAULT_MMIO_MODEL},
    storage::{Backend, MemDisks, DEFAULT_DEV_SECTORS, SECTOR},
    uc::RegisterARM,
};
use std::{cell::RefCell, collections::BTreeMap, fs, rc::Rc};

const INSTRUCTION_LIMIT: u64 = 1000;

fn main() {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.len() != 4 || !(args[3] == "baseline" || args[3] == "fixed") {
        eprintln!("Usage: rm614_spi_drain_probe MCUSW PPM IMAGE baseline|fixed");
        std::process::exit(2);
    }
    let firmware = fs::read(&args[0]).expect("read user-owned MCUSW");
    let ppm = fs::read(&args[1]).expect("read user-owned PPM");
    let image = fs::read(&args[2]).expect("read user-owned IMAGE");
    let disks: MemDisks = Rc::new(RefCell::new(BTreeMap::new()));
    disks.borrow_mut().insert(
        0,
        to_disk(&image, DEFAULT_DEV_SECTORS as u64 * SECTOR).expect("factory disk"),
    );
    let mut machine =
        Machine::new(0, parse_mmio_model(DEFAULT_MMIO_MODEL).unwrap()).unwrap();
    setup(
        &mut machine,
        &firmware,
        Some(&ppm),
        BootOptions {
            oslog_echo: false,
            isi: false,
            storage: Backend::Memory(disks),
        },
    )
    .expect("setup verified firmware");
    machine.iolog(0x088D0000, 0x2000).unwrap();
    // Set master-enable, leave target absent and RX FIFO empty. Invoke the
    // original firmware helper, not a local rewrite of its instructions.
    c3emu::spi::write(&mut machine.st.borrow_mut().spi, 0x088D0004, 1, 2);
    machine
        .uc
        .reg_write(RegisterARM::LR, 0x80130001)
        .unwrap();
    machine.hle_stop(0x80130000, "probe_return");
    let reason = machine.run_fast(0x8072BB29, INSTRUCTION_LIMIT, |_| true);
    let state = machine.st.borrow();
    let mut old_status_reads = 0;
    let mut fixed_status_reads = 0;
    let mut empty_data_reads = 0;
    for (_, event) in &state.events {
        match event.as_str() {
            "io R1 0x088d000c = 0x4 pc=0x8072bb4c" => old_status_reads += 1,
            "io R1 0x088d000c = 0x2 pc=0x8072bb4c" => fixed_status_reads += 1,
            "io R2 0x088d0008 = 0x0 pc=0x8072bb4a" => empty_data_reads += 1,
            _ => {}
        }
    }
    println!(
        "reason={reason} instructions={} old_status_reads={old_status_reads} fixed_status_reads={fixed_status_reads} empty_data_reads={empty_data_reads} tx_words={} rx_words={}",
        state.icount,
        state.spi.tx_word_count(),
        state.spi.rx_word_count()
    );
    assert_eq!(state.spi.tx_word_count(), 0);
    assert_eq!(state.spi.rx_word_count(), 0);
    if args[3] == "baseline" {
        assert_eq!(reason, "instruction limit (1000)");
        assert_eq!(state.icount, INSTRUCTION_LIMIT);
        assert_eq!(old_status_reads, 249);
        assert_eq!(empty_data_reads, 248);
        assert_eq!(fixed_status_reads, 0);
    } else {
        assert_eq!(reason, "HLE stop at probe_return");
        assert_eq!(state.icount, 9);
        assert_eq!(fixed_status_reads, 1);
        assert_eq!(old_status_reads, 0);
        assert_eq!(empty_data_reads, 0);
    }
}
