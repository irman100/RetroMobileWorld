//! Local optional regression: execute the original RM-614 guest's command
//! construction routines and stop BEFORE the transport call.
//! This never attaches a target, clocks SPI, or invents a device response.
//! Run using scripts/run_rm614_spi_probe.py for archive verification and
//! automatic removal of private temporary firmware copies.
use c3emu::{
    boot::{setup, BootOptions},
    gspi_header::GspiHeader,
    machine::{parse_mmio_model, Machine, DEFAULT_MMIO_MODEL},
    storage::{Backend, MemDisks},
    uc::RegisterARM,
};
use std::{cell::RefCell, collections::BTreeMap, fs, rc::Rc};

const OBJ: u64 = 0x0010_0000;
const TX: u64 = 0x0010_0100;
const RX: u64 = 0x0010_0300;
const TRANSPORT_CALL: u64 = 0x803F9D70;
const CUTOFF: u64 = 1000;

struct Case {
    name: &'static str,
    entry: u64,
    speed_bucket: u32,
    function: u32,
    address: u32,
    length: u32,
    write_value: u32,
    expected_header: Option<u32>,
    expected_payload: Option<(usize, u32)>,
    expected_tx_length: u64,
    expected_rx_length: u32,
}

fn exercise(firmware: &[u8], ppm: &[u8], case: &Case) {
    let disks: MemDisks = Rc::new(RefCell::new(BTreeMap::new()));
    let mut machine = Machine::new(0, parse_mmio_model(DEFAULT_MMIO_MODEL).unwrap()).unwrap();
    setup(&mut machine, firmware, Some(ppm), BootOptions {
        oslog_echo: false, isi: false, storage: Backend::Memory(disks),
    }).expect("setup verified MCUSW");

    // Private fresh-machine RAM, not guest persistent data. Recreate only the
    // BcmSpiG fields used by the constructor from its observed defaults.
    let mut obj = [0u8; 0x80];
    for (offset, value) in [
        (0, 0x80E71348u32), (0x18, 0), (0x28, 1),
        (0x38, TX as u32), (0x3c, RX as u32), (0x48, case.speed_bucket),
    ] {
        obj[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }
    machine.uc.mem_write(OBJ, &obj).unwrap();
    machine.uc.mem_write(TX, &[0u8; 512]).unwrap();
    machine.uc.mem_write(RX, &[0u8; 512]).unwrap();
    let sp = machine.uc.reg_read(RegisterARM::SP).unwrap();
    machine.uc.mem_write(sp, &case.write_value.to_le_bytes()).unwrap();
    for (reg, value) in [
        (RegisterARM::R0, OBJ), (RegisterARM::R1, case.function as u64),
        (RegisterARM::R2, case.address as u64), (RegisterARM::R3, case.length as u64),
        (RegisterARM::LR, 0x80130001),
    ] {
        machine.uc.reg_write(reg, value).unwrap();
    }
    // Independent state-machine dispatch probes enter the actual high-level
    // WLAN state branch with only the scratch-object inputs it needs. The
    // virtual call (not a synthetic success) selects the real constructor.
    let high_level = matches!(case.entry, 0x804293E6 | 0x80429424);
    if high_level {
        let caller = OBJ + 0x600;
        let wlan_state = OBJ + 0x700;
        machine.uc.mem_write(caller + 0x48, &(OBJ as u32).to_le_bytes()).unwrap();
        machine.uc.mem_write(sp + 0x20, &(wlan_state as u32).to_le_bytes()).unwrap();
        machine.uc.reg_write(RegisterARM::R4, caller).unwrap();
    }
    machine.hle_stop(TRANSPORT_CALL, "first_transport");
    let reason = machine.run_fast(case.entry | 1, CUTOFF, |_| true);
    let state = machine.st.borrow();
    assert_eq!(reason, "HLE stop at first_transport");
    assert_eq!(state.spi.tx_word_count(), 0);
    assert_eq!(state.spi.rx_word_count(), 0);
    let tx_len = machine.uc.reg_read(RegisterARM::R2).unwrap();
    let sp = machine.uc.reg_read(RegisterARM::SP).unwrap();
    let rx_len = u32::from_le_bytes(machine.uc.mem_read_as_vec(sp, 4).unwrap().try_into().unwrap());
    if high_level {
        let expected_state = if case.entry == 0x804293E6 { 0x10u32 } else { 0x11 };
        let stored = machine.uc.mem_read_as_vec(OBJ + 0x700 + 0x30, 4).unwrap();
        assert_eq!(stored, expected_state.to_le_bytes());
    }
    assert_eq!(tx_len, case.expected_tx_length);
    assert_eq!(rx_len, case.expected_rx_length);
    let bytes = machine.uc.mem_read_as_vec(TX, 8).unwrap();
    if let Some(header) = case.expected_header {
        assert_eq!(bytes[..4], header.to_le_bytes());
        let decoded = GspiHeader::parse_guest_le(&bytes[..4]).unwrap();
        assert_eq!(decoded.to_guest_le(), header.to_le_bytes());
        if let Some((size, payload)) = case.expected_payload {
            assert_eq!(bytes[4..4 + size], payload.to_le_bytes()[..size]);
        }
    } else {
        assert_eq!(bytes, vec![0; 8]);
    }
    println!("{}: generated-header={:?} tx_length={} rx_length={} instructions={} actual_spi_tx_words=0 actual_spi_rx_words=0",
        case.name, case.expected_header, tx_len, rx_len, state.icount);
}

fn main() {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    assert!(args.len() == 4, "use scripts/run_rm614_spi_probe.py with the verified archive");
    let fw = fs::read(&args[0]).unwrap();
    let ppm = fs::read(&args[1]).unwrap();
    let case = |name, entry, speed_bucket, function, address, length, write_value,
                expected_header, expected_payload, expected_tx_length, expected_rx_length| Case {
        name, entry, speed_bucket, function, address, length, write_value,
        expected_header, expected_payload, expected_tx_length, expected_rx_length,
    };
    let cases = [
        case("INIT1", 0x802C0F2A,3,0,0,0,0,None,None,8,0),
        case("state 0x10 dispatch INIT1", 0x804293E6,3,0,0,0,0,None,None,8,0),
        case("state 0x11 dispatch INIT2", 0x80429424,3,0,0,0,0,Some(0x0000A004),None,20,8),
        case("INIT2 fixed test",0x802C0F4E,3,0,0,0,0,Some(0x0000A004),None,20,8),
        case("INIT3 default",0x802C0F78,3,0,0,0,0,Some(0xC0000001),Some((1,0x80)),6,4),
        case("INIT3 higher speed",0x802C0F78,4,0,0,0,0,Some(0xC0000001),Some((1,0x90)),6,4),
        case("F0 read test",0x802C0FA4,3,0,0x14,4,0,Some(0x4000A004),None,20,8),
        case("F0 W1 addr1",0x802C106E,3,0,1,1,0x10,Some(0xC0000801),Some((1,0x10)),6,4),
        case("F0 W1 addr2",0x802C106E,3,0,2,1,7,Some(0xC0001001),Some((1,7)),6,4),
        case("F0 W2 addr6",0x802C106E,3,0,6,2,0x20BF,Some(0xC0003002),Some((2,0x20BF)),6,4),
    ];
    for case in cases { exercise(&fw, &ppm, &case); }
}
