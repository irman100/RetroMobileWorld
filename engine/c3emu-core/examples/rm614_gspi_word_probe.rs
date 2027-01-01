//! Optional isolated probe of the actual RM-614 MCUSW 16-bit polling loop.
//! Invoke via scripts/run_rm614_spi_probe.py with --expect fixed.
//! Not a boot or a target model; never injects a received word.
use c3emu::{
    boot::{setup, BootOptions},
    machine::{parse_mmio_model, Machine, DEFAULT_MMIO_MODEL},
    storage::{Backend, MemDisks},
    uc::RegisterARM,
};
use std::{cell::RefCell, collections::BTreeMap, fs, rc::Rc};

fn probe(firmware: &[u8], ppm: &[u8], offset: u64, timeout: bool, init1: bool) {
    let buf = 0x0010_0100;
    let disks: MemDisks = Rc::new(RefCell::new(BTreeMap::new()));
    let mut machine = Machine::new(0, parse_mmio_model(DEFAULT_MMIO_MODEL).unwrap()).unwrap();
    setup(
        &mut machine,
        firmware,
        Some(ppm),
        BootOptions {
            oslog_echo: false,
            isi: false,
            storage: Backend::Memory(disks),
        },
    )
    .expect("setup verified firmware");
    // Generated INIT2 read command or INIT1 synchronization zero buffer.
    // Neither is proprietary firmware code or a target response.
    let data = if init1 { [0; 8] } else { [0x04, 0xA0, 0, 0, 0, 0, 0, 0] };
    machine.uc.mem_write(buf, &data).unwrap();
    c3emu::spi::write(&mut machine.st.borrow_mut().spi, 0x088D0004, 1, 2);
    machine.iolog(0x088D0000, 0x2000).unwrap();
    // Initialize only the original inner loop's register inputs. Starting the
    // full function would require guest OS initialization; this is not a boot.
    machine.uc.reg_write(RegisterARM::R2, 0x088D0000).unwrap();
    machine.uc.reg_write(RegisterARM::R4, offset).unwrap();
    machine.uc.reg_write(RegisterARM::R1, 0x8000).unwrap();
    machine.uc.reg_write(RegisterARM::R5, buf).unwrap();
    if timeout && init1 {
        // The actual timeout epilogue reads this logging flag and restores
        // registers. Provide a disabled flag and a private scratch stack
        // with a sentinel return. No code bytes or response are injected.
        let flag = buf + 0x100;
        machine.uc.mem_write(flag, &[0]).unwrap();
        machine.uc.reg_write(RegisterARM::R7, flag).unwrap();
        let sp = machine.uc.reg_read(RegisterARM::SP).unwrap() - 32;
        machine.uc.reg_write(RegisterARM::SP, sp).unwrap();
        let mut frame = [0u8; 32];
        frame[28..].copy_from_slice(&0x80130001u32.to_le_bytes());
        machine.uc.mem_write(sp, &frame).unwrap();
        machine.hle_stop(0x80130000, "return_error");
    } else if timeout {
        machine.hle_stop(0x8073A822, "rx_timeout_branch");
    } else {
        machine.hle_stop(0x8073A844, "after_data_write");
    }
    machine.fast_start(0x8073A839);
    let cap = if timeout { 400_000 } else { 100 };
    let mut events = BTreeMap::<String, u64>::new();
    let reason = loop {
        let count = machine.st.borrow().icount;
        if count >= cap {
            break "instruction limit".to_string();
        }
        let result = machine.fast_slice((count + 8192).min(cap));
        // Drain ordered batches before the rolling diagnostic log can obscure
        // early events. All output is generated MMIO metadata, not code bytes.
        for (_, event) in machine.st.borrow_mut().events.drain(..) {
            if event.starts_with("io ") && event.contains("0x088d") {
                *events.entry(event).or_insert(0) += 1;
            }
        }
        if let Err(why) = result {
            break why;
        }
    };
    let state = machine.st.borrow();
    let word = if offset == 0 && !init1 { 0xa004 } else { 0 };
    let polls = if timeout { 32769 } else { 0 };
    assert_eq!(state.spi.tx_word_count(), 1);
    assert_eq!(state.spi.rx_word_count(), 0);
    assert_eq!(
        events.get(&format!("io W2 0x088d0008 = 0x{word:x} pc=0x8073a842")),
        Some(&1)
    );
    assert_eq!(events.get("io R1 0x088d000c = 0x2 pc=0x8073a838"), Some(&1));
    assert_eq!(events.get("io R1 0x088d000c = 0x2 pc=0x8073a852").copied().unwrap_or(0), polls);
    if timeout && init1 {
        assert_eq!(reason, "HLE stop at return_error");
        assert_eq!(machine.uc.reg_read(RegisterARM::R0).unwrap(), 11);
    } else if timeout {
        assert_eq!(reason, "HLE stop at rx_timeout_branch");
        assert_eq!(state.icount, 262157);
        assert_eq!(machine.uc.reg_read(RegisterARM::R0).unwrap(), 32768);
    } else {
        assert_eq!(reason, "HLE stop at after_data_write");
        assert_eq!(state.icount, 6);
    }
    println!("init1={init1} offset={offset} timeout={timeout} reason={reason} instructions={} word=0x{word:04x} polls={polls} tx=1 rx=0", state.icount);
}

fn main() {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.len() != 4 || args[3] != "fixed" {
        eprintln!("Usage: rm614_gspi_word_probe MCUSW PPM IMAGE fixed");
        std::process::exit(2);
    }
    let firmware = fs::read(&args[0]).expect("read user-owned MCUSW");
    let ppm = fs::read(&args[1]).expect("read user-owned PPM");
    probe(&firmware, &ppm, 0, false, false);
    // Independent indexed iteration, not a completed two-word transaction.
    probe(&firmware, &ppm, 2, false, false);
    probe(&firmware, &ppm, 0, true, false);
    probe(&firmware, &ppm, 0, true, true);
}
