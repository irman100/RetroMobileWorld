//! Detached candidate F0 experiment using original owner RM-614 constructors
//! and polling primitives. Not a full OS call-stack replay, silicon identity,
//! physical bit-order proof, or usable WLAN. Use exact-archive runner only.
use c3emu::{
    bcm4329_candidate_transport::{CandidateTransport, HostWordConvention, SampleOrigin, StopReason, UndefinedSamplePolicy},
    bcm4329_f0::{Bcm4329F0,AccessError,BusSettings},
    bcm4329_clock_domain::AvailabilityOrder,
    bcm4329_modeled_f1::{ModeledF1,ClockProfile,Oscillator,Pll,PackageHypothesis,BackplaneScope,ControlReadback,SampleOrigin as F1Origin},
    bcm4329_conditional_init::{ConditionalInit,Step,Origin,InitialTiming},
    gspi_header::GspiHeader,
    boot::{setup, BootOptions},
    machine::{parse_mmio_model, Machine, DEFAULT_MMIO_MODEL},
    spi::{SpiTarget, WlanBoardTarget},
    storage::{Backend, MemDisks},
    uc::RegisterARM,
};
use std::{cell::RefCell, collections::BTreeMap, fs, rc::Rc};

const OBJ: u64 = 0x0010_0000;
const TX: u64 = OBJ + 0x100;
const RX: u64 = OBJ + 0x300;
const FLAG: u64 = OBJ + 0x900;
const SPI: u64 = 0x088d_0000;
const POWER: u64 = 0x088c_e014;
const IOCR2: u64 = 0x088d_103c;
const TRANSPORT_VENEER: u64 = 0x803f_9d70;
const TRANSPORT_BODY: u64 = 0x8084_bb86;
const PROVIDER_BOUNDARY: u64 = 0x8084_bbb4;

struct ControlledAdapter(Rc<RefCell<CandidateTransport>>);
impl SpiTarget for ControlledAdapter {
    fn transfer_word(&mut self, word: u16) -> Option<u16> {
        // Explicit adapter: both an undefined completed-clock sample and a
        // documented logical payload sample go through the host shift FIFO.
        // NoTransfer/unsupported status NEVER produces a word.
        self.0.borrow_mut().shift_word(word).map(|sample| {
            assert!(matches!(sample.origin, SampleOrigin::UndefinedCompletedClock | SampleOrigin::LogicalF0TestPayload));
            sample.value
        })
    }
}
impl WlanBoardTarget for ControlledAdapter {
    fn power_changed(&mut self, powered: bool) { self.0.borrow_mut().power_changed(powered); }
    fn select_changed(&mut self, selected: bool) { self.0.borrow_mut().select_changed(selected); }
}

fn machine(fw: &[u8], ppm: &[u8]) -> (Machine<'static>, u64, Rc<RefCell<CandidateTransport>>) {
    let disks: MemDisks = Rc::new(RefCell::new(BTreeMap::new()));
    let mut m = Machine::new(0, parse_mmio_model(DEFAULT_MMIO_MODEL).unwrap()).unwrap();
    setup(&mut m, fw, Some(ppm), BootOptions {
        oslog_echo: false, isi: false, storage: Backend::Memory(disks),
    }).expect("setup verified owner archive");
    let stack = m.uc.reg_read(RegisterARM::SP).unwrap();
    let candidate = Rc::new(RefCell::new(CandidateTransport::new(
        HostWordConvention::LowHalfwordFirst16,
        UndefinedSamplePolicy::Alternating(0xaaaa, 0x5555),
    )));
    m.st.borrow_mut().spi.attach_wlan_board_target(Box::new(ControlledAdapter(Rc::clone(&candidate))));
    // No default device is modified; this explicit test instance is powered.
    c3emu::spi::write(&mut m.st.borrow_mut().spi, POWER, 4, 1 << 24);
    c3emu::spi::write(&mut m.st.borrow_mut().spi, IOCR2, 1, 0x81);
    c3emu::spi::write(&mut m.st.borrow_mut().spi, SPI + 4, 1, 2);
    m.iolog(SPI, 0x2000).unwrap();
    (m, stack, candidate)
}

fn read_u32(m: &mut Machine<'_>, address: u64) -> u32 {
    u32::from_le_bytes(m.uc.mem_read_as_vec(address, 4).unwrap().try_into().unwrap())
}

fn clear_bounded_stop(m: &mut Machine<'_>) {
    // Independent scratch-harness segments only. Never clear a guest fatal,
    // error, watchdog or unsupported candidate condition to resume the OS.
    let mut s = m.st.borrow_mut();
    if let Some(reason) = &s.stop_reason {
        assert!(reason.starts_with("HLE stop at "), "unexpected stop: {reason}");
    }
    s.stop_reason = None;
}

fn run_bounded(m: &mut Machine<'_>, entry: u64, stop: u64, label: &str) -> u64 {
    clear_bounded_stop(m);
    let initial = m.st.borrow().icount;
    m.hle_stop(stop, label);
    let reason = m.run_fast(entry | 1, initial + 2048, |_| true);
    assert_eq!(reason, format!("HLE stop at {label}"));
    let final_count = m.st.borrow().icount;
    final_count - initial
}

/// Execute actual state branch + virtual constructor + descriptor builder.
/// Stop before the lower OS-owned provider is invoked. The untouched initial
/// TX padding is measured with scratch fill patterns, never presumed zero.
fn construct(m: &mut Machine<'_>, stack: u64, init1: bool, fill: u8) -> (Vec<u8>, u32) {
    construct_state(m,stack,if init1 {0x10} else {0x11},fill)
}
fn construct_state(m: &mut Machine<'_>, stack: u64, state: u32, fill: u8) -> (Vec<u8>, u32) {
    construct_state_with_owner_speed(m,stack,state,fill,false)
}
fn construct_state_with_owner_speed(m:&mut Machine<'_>,stack:u64,state:u32,fill:u8,owner_speed:bool)->(Vec<u8>,u32){
    let init1=state==0x10;assert!(!owner_speed||init1);
    assert!(matches!(state,0x10|0x11|0x1e));
    let mut obj = [0u8; 0x80];
    for (offset, value) in [(0, 0x80e7_1348u32), (0x18, 0), (0x28, 1),
        (0x38, TX as u32), (0x3c, RX as u32), (0x48, 3)] {
        obj[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }
    m.uc.mem_write(OBJ, &obj).unwrap();
    m.uc.mem_write(TX, &[fill; 512]).unwrap();
    m.uc.mem_write(RX, &[0; 512]).unwrap();
    let caller = OBJ + 0x600;
    let wlan_state = OBJ + 0x700;
    m.uc.mem_write(caller + 0x48, &(OBJ as u32).to_le_bytes()).unwrap();
    m.uc.mem_write(stack + 0x20, &(wlan_state as u32).to_le_bytes()).unwrap();
    if owner_speed {
        // Exact two owner IDB type-1 config offsets verified by the local
        // exact-archive inspector. Run the actual native byte*MHz field
        // conversion for each, not a fabricated configured speed scalar.
        for config in [0x80b3_09b0,0x80b6_b10c] {
            m.uc.reg_write(RegisterARM::R4,caller).unwrap();
            m.uc.reg_write(RegisterARM::R5,config).unwrap();
            m.uc.reg_write(RegisterARM::SP,stack).unwrap();
            run_bounded(m,0x8042_af26,0x8042_af3a,"owner_IDB_speed_fields");
            assert_eq!(read_u32(m,caller+0x68),48_000_000);
            assert_eq!(read_u32(m,caller+0x6c),48_000_000);
        }
    }
    for (reg, value) in [(RegisterARM::R0, OBJ), (RegisterARM::R1, 0),
        (RegisterARM::R2, 0), (RegisterARM::R3, 0), (RegisterARM::R4, caller),
        (RegisterARM::SP, stack), (RegisterARM::LR, 0x8013_0001)] {
        m.uc.reg_write(reg, value).unwrap();
    }
    let entry=match state {0x10 if owner_speed=>0x8042_93d6,0x10=>0x8042_93e6,0x11=>0x8042_9424,0x1e=>0x8042_94e6,_=>unreachable!()};
    run_bounded(m,entry,TRANSPORT_VENEER,"transport_veneer");
    if owner_speed {assert_eq!(read_u32(m,OBJ+0x48),5);}
    assert_eq!(read_u32(m,wlan_state+0x30),state);
    let tx_ptr = m.uc.reg_read(RegisterARM::R1).unwrap();
    let tx_len = m.uc.reg_read(RegisterARM::R2).unwrap() as u32;
    let rx_ptr = m.uc.reg_read(RegisterARM::R3).unwrap();
    let sp = m.uc.reg_read(RegisterARM::SP).unwrap();
    let rx_len = read_u32(m, sp);
    assert_eq!(tx_ptr, TX); assert_eq!(rx_ptr, RX);
    assert_eq!((tx_len, rx_len), if init1 { (8,0) } else {(20,8)});
    let bytes = m.uc.mem_read_as_vec(TX, tx_len as usize).unwrap();
    if init1 { assert_eq!(bytes, vec![0;8]); }
    else { assert_eq!(&bytes[..4], &[4,0xa0,0,if state==0x1e {0x40}else{0}]); }
    // Enter the real veneer-resolved body with its original ABI arguments.
    // The procedure copies the real lengths/pointers into the transfer object.
    run_bounded(m, TRANSPORT_BODY, PROVIDER_BOUNDARY, "descriptor_provider_boundary");
    assert_eq!(read_u32(m, OBJ+0x4c), TX as u32);
    assert_eq!(read_u32(m, OBJ+0x50), tx_len);
    assert_eq!(read_u32(m, OBJ+0x54), RX as u32);
    assert_eq!(read_u32(m, OBJ+0x58), rx_len);
    (bytes,rx_len)
}

fn write_setup(m: &mut Machine<'_>, words: usize) {
    m.uc.mem_write(FLAG, &[0;8]).unwrap();
    for (reg, val) in [(RegisterARM::R2,SPI),(RegisterARM::R4,0),
        (RegisterARM::R1,0x8000),(RegisterARM::R5,TX),
        (RegisterARM::R6,words as u64),(RegisterARM::R7,FLAG)] {
        m.uc.reg_write(reg,val).unwrap();
    }
}
fn select(m: &mut Machine<'_>, selected: bool) {
    c3emu::spi::write(&mut m.st.borrow_mut().spi, IOCR2, 1, if selected {0x80} else {0x81});
}

fn init1(m: &mut Machine<'_>, stack: u64, c: &Rc<RefCell<CandidateTransport>>) -> u64 {
    let (bytes, rx) = construct(m, stack, true, 0xa5);
    assert_eq!(bytes, vec![0;8]); assert_eq!(rx,0);
    select(m,true); write_setup(m,4);
    let executed = run_bounded(m,0x8073_a838,0x8073_a862,"write_before_os_helper");
    assert_eq!(m.uc.reg_read(RegisterARM::R4).unwrap(),4);
    select(m,false); assert!(c.borrow().counters().init1_completed);
    assert_eq!(c.borrow().counters().undefined_samples,4);
    assert_eq!(c.borrow().counters().logical_payload_words,0);
    executed
}

fn read_setup(m: &mut Machine<'_>, stack: u64, words: usize, dest: u64) {
    m.uc.mem_write(stack+4,&(words as u32).to_le_bytes()).unwrap();
    for (reg,val) in [(RegisterARM::R4,0),(RegisterARM::R5,SPI),
        (RegisterARM::R6,FLAG),(RegisterARM::R7,dest),(RegisterARM::SP,stack)] {
        m.uc.reg_write(reg,val).unwrap();
    }
}

fn run_until_unmodeled_status(m: &mut Machine<'_>, entry: u64, c: &Rc<RefCell<CandidateTransport>>) -> u64 {
    clear_bounded_stop(m);
    let initial=m.st.borrow().icount;
    m.fast_start(entry | 1);
    // Stop immediately at the explicit candidate state. No arbitrary response,
    // guest polling shortcut, forced success or watchdog bypass.
    loop {
        let count=m.st.borrow().icount;
        assert!(count-initial < 512,"candidate never reached unsupported status");
        if let Err(reason)=m.fast_slice(count+1) {
            assert!(reason.starts_with("instruction limit"),"unexpected guest stop: {reason}");
        }
        if let Some(stop)=c.borrow().stop_reason() {
            assert_eq!(stop,StopReason::UnmodeledStatus);
            break;
        }
    }
    m.st.borrow().icount-initial
}

fn actual_descriptor_path(fw: &[u8], ppm: &[u8], fill: u8) -> (Vec<u8>, u64, u64) {
    let (mut m, stack, c)=machine(fw,ppm);
    let init1_count=init1(&mut m,stack,&c);
    let (bytes,_)=construct(&mut m,stack,false,fill);
    select(&mut m,true);
    // Test the actual 20-byte descriptor as a contiguous write phase under
    // the candidate's documented normal write-read assumption. This is a
    // deliberately conditional mapping, NOT the unseen OS provider behavior.
    write_setup(&mut m,bytes.len()/2);
    let stop_count=run_until_unmodeled_status(&mut m,0x8073_a838,&c);
    assert_eq!(c.borrow().counters().logical_payload_words,2);
    assert_eq!(c.borrow().counters().undefined_samples,6);
    // The normal candidate's payload arrived during the write primitive and
    // was discarded, before the declared 20 TX bytes were completed.
    assert_eq!(m.uc.reg_read(RegisterARM::R4).unwrap(),4);
    let s=m.st.borrow();
    assert_eq!(s.spi.tx_word_count(),9); // 4 INIT1 + 5 attempted INIT2 words.
    assert_eq!(s.spi.rx_word_count(),8); // 4 + 2 undefined + 2 documented data.
    (bytes,init1_count,stop_count)
}

fn documented_read_control(fw: &[u8], ppm: &[u8]) -> (u64,u64,u64) {
    let (mut m, stack, c)=machine(fw,ppm);
    init1(&mut m,stack,&c);
    construct(&mut m,stack,false,0);
    select(&mut m,true);
    // Explicitly a document-shape control, not the original 20-byte descriptor:
    // 32 command bits then a read primitive on the same selected candidate.
    write_setup(&mut m,2);
    let command_count=run_bounded(&mut m,0x8073_a838,0x8073_a862,"write_before_os_helper");
    assert_eq!(c.borrow().counters().logical_payload_words,0);
    read_setup(&mut m,stack,2,RX);
    let read_count=run_bounded(&mut m,0x8073_a6e6,0x8073_a726,"read_before_os_helper");
    let data=read_u32(&mut m,RX);
    assert_eq!(data,0xfeed_bead);
    assert_eq!(c.borrow().counters().logical_payload_words,2);
    // The next word is documented as a status phase, but its live value is not
    // implemented. Actual read primitive attempts the clock; stop immediately.
    read_setup(&mut m,stack,1,RX+4);
    let stop_count=run_until_unmodeled_status(&mut m,0x8073_a6e6,&c);
    assert_eq!(read_u32(&mut m,RX+4),0);
    (command_count,read_count,stop_count)
}

fn write_u32(m: &mut Machine<'_>, address: u64, val: u32) {
    m.uc.mem_write(address,&val.to_le_bytes()).unwrap();
}

// This fixture explicitly supplies candidate class and already-configured
// provider/driver state. All dispatch instructions, list construction and
// lower validation are original, but OS acquisition of that state is NOT
// replayed. No helper is patched to return success.
fn provider_route(fw: &[u8], ppm: &[u8], init1: bool) -> (u64,u64) {
    let (mut m,stack,_candidate)=machine(fw,ppm);
    let (_bytes,rx_len)=construct(&mut m,stack,init1,0x5a);
    let tx_len=if init1 {8} else {20};
    let provider=OBJ+0xa00;
    let spi_handle=OBJ+0xb00;
    const DRIVER: u64=0x80f6_0198;
    const CONFIG: u64=0x818e_a294;
    const VALIDATOR: u64=0x818e_a2bc;
    m.uc.mem_write(provider,&[0;64]).unwrap();
    write_u32(&mut m,OBJ+0x10,provider as u32);
    // Candidate class vtable observed in both original WLAN top-level factories.
    write_u32(&mut m,provider,0x80e6_95c0);
    write_u32(&mut m,provider+8,spi_handle as u32);
    write_u32(&mut m,provider+0x30,1); // fixture: already active
    let mode=read_u32(&mut m,OBJ+0x68);
    write_u32(&mut m,provider+0x38,mode); // fixture: matching request configuration
    m.uc.mem_write(DRIVER,&[0;0x50]).unwrap();
    m.uc.mem_write(CONFIG,&[0;0x30]).unwrap();
    write_u32(&mut m,DRIVER+0x0c,2); // idle original driver state
    let handle_tag=0x4449_5053;
    write_u32(&mut m,DRIVER+0x20,handle_tag);
    write_u32(&mut m,spi_handle,handle_tag);
    write_u32(&mut m,CONFIG+0x20,64); // fixture: short transfers use polling
    m.uc.mem_write(VALIDATOR+4,&[2]).unwrap(); // halfword alignment
    m.uc.mem_write(VALIDATOR+6,&64u16.to_le_bytes()).unwrap();
    // Resume from the original descriptor provider boundary with candidate
    // class. It must reach the actual lower driver, not a mocked callback.
    m.st.borrow_mut().hle_stops.remove(&PROVIDER_BOUNDARY);
    let write_entry=0x8073_a7e8;
    let dispatch_count=run_bounded(&mut m,PROVIDER_BOUNDARY,write_entry,"real_lower_write_entry");
    assert_eq!(read_u32(&mut m,provider+0x10),1);
    assert_eq!(read_u32(&mut m,provider+0x14),TX as u32);
    assert_eq!(read_u32(&mut m,provider+0x18),tx_len);
    let next=read_u32(&mut m,provider+0x1c);
    assert_eq!(next,if init1 {0}else{provider as u32+0x20});
    assert_eq!(m.uc.reg_read(RegisterARM::R0).unwrap(),TX);
    assert_eq!(m.uc.reg_read(RegisterARM::R1).unwrap(),tx_len as u64);
    assert_eq!(read_u32(&mut m,DRIVER+0x10),next);
    let has_cs=|m:&Machine<'_>,value:&str| m.st.borrow().events.iter()
        .filter(|(_,e)| e.contains("0x088d103c") && e.contains(value)).count();
    assert_eq!(has_cs(&m," = 0x80 "),1);
    assert_eq!(has_cs(&m," = 0x81 "),0);
    assert_eq!(m.st.borrow().spi.tx_word_count(),0); // no clocks yet
    if init1 { return (dispatch_count,0); }
    assert_eq!(read_u32(&mut m,provider+0x20),0);
    assert_eq!(read_u32(&mut m,provider+0x24),RX as u32);
    assert_eq!(read_u32(&mut m,provider+0x28),rx_len);
    assert_eq!(read_u32(&mut m,provider+0x2c),0);
    // Independent continuation experiment: enter the original remaining-list
    // walker with the ACTUAL remaining list just obtained. This is not
    // completion of the write helper; we never make it return success.
    // The caller argument 0 selects the original synchronous continuation.
    m.uc.reg_write(RegisterARM::R0,0).unwrap();
    let continuation=run_bounded(&mut m,0x807e_df28,0x8073_a6a8,"real_lower_read_entry");
    assert_eq!(m.uc.reg_read(RegisterARM::R0).unwrap(),RX);
    assert_eq!(m.uc.reg_read(RegisterARM::R1).unwrap(),rx_len as u64);
    assert_eq!(read_u32(&mut m,DRIVER+0x10),0);
    assert_eq!(has_cs(&m," = 0x80 "),1);
    assert_eq!(has_cs(&m," = 0x81 "),0);
    assert_eq!(m.st.borrow().spi.tx_word_count(),0);
    (dispatch_count,continuation)
}

// Parser-only scratch injection: these values do NOT come from the bus and
// MUST NEVER be used as a candidate response or to advance a normal guest.
fn parser_control(fw:&[u8],ppm:&[u8],value:u32,status:u32,later:bool)->u64 {
    let (mut m,stack,_candidate)=machine(fw,ppm);
    construct(&mut m,stack,false,0x5a);
    assert_eq!(read_u32(&mut m,OBJ+0x34),4);
    assert_eq!(read_u32(&mut m,OBJ+0x40),0);
    write_u32(&mut m,RX,value); write_u32(&mut m,RX+4,status);
    write_u32(&mut m,OBJ+0x44,0xdead_0000);
    // Scratch stack and caller object used by the real virtual reader.
    m.uc.reg_write(RegisterARM::R0,OBJ).unwrap();
    m.uc.reg_write(RegisterARM::R4,OBJ+0x600).unwrap();
    m.uc.reg_write(RegisterARM::SP,stack).unwrap();
    m.uc.reg_write(RegisterARM::LR,0x8013_0001).unwrap();
    let count=if later {
        let n=run_bounded(&mut m,0x8042_94fa,0x8042_950e,"later_test_compare");
        assert_eq!(read_u32(&mut m,stack+0x18),value);
        let z=(m.uc.reg_read(RegisterARM::CPSR).unwrap()>>30)&1;
        assert_eq!(z,(value==0xfeed_bead) as u64);
        n
    } else {
        let n=run_bounded(&mut m,0x802c_0f6a,0x8013_0000,"early_parser_return");
        assert_eq!(m.uc.reg_read(RegisterARM::R0).unwrap(),0);
        assert_eq!(read_u32(&mut m,stack-8),value);
        n
    };
    assert_eq!(read_u32(&mut m,OBJ+0x44),status);
    assert_eq!(m.st.borrow().spi.tx_word_count(),0);
    count
}

// Positive control for a LATER configured-state read, not actual initial
// INIT2 or a successful configuration sequence. Original state 0x1E creates
// TX20/RX8; explicitly install only the documented logical configuration
// written by earlier guest states. Meaningful data is gated by all 160 clocks.
fn later_configured_read_control(fw:&[u8],ppm:&[u8])->(u64,u64,u64) {
    let (mut m,stack,c)=machine(fw,ppm);
    init1(&mut m,stack,&c);
    let mut registers=Bcm4329F0::default();
    for (header,value) in [
        ([1,0,0,0xc0],0x80),
        ([1,8,0,0xc0],16),
        ([1,0x10,0,0xc0],7),
    ] {
        registers.write(GspiHeader::from_guest_le(header),value).unwrap();
    }
    assert!(c.borrow_mut().install_register_snapshot_for_control(registers));
    let (bytes,rx)=construct_state(&mut m,stack,0x1e,0x5a);
    assert_eq!(bytes.len(),20); assert_eq!(rx,8);
    assert!(bytes[4..].iter().all(|&x|x==0x5a));
    select(&mut m,true);
    write_setup(&mut m,10);
    let write=run_bounded(&mut m,0x8073_a838,0x8073_a862,"write_before_os_helper");
    assert_eq!(m.uc.reg_read(RegisterARM::R4).unwrap(),10);
    assert_eq!(c.borrow().counters().logical_payload_words,0);
    assert_eq!(c.borrow().counters().undefined_samples,14);
    read_setup(&mut m,stack,2,RX);
    let read=run_bounded(&mut m,0x8073_a6e6,0x8073_a726,"read_before_os_helper");
    assert_eq!(read_u32(&mut m,RX),0xfeed_bead);
    assert_eq!(c.borrow().counters().logical_payload_words,2);
    // Exactly the remaining live status phase is unsupported. Do not complete
    // it, run later completion or declare a successful actual transaction.
    read_setup(&mut m,stack,2,RX+4);
    let stopped=run_until_unmodeled_status(&mut m,0x8073_a6e6,&c);
    assert_eq!(read_u32(&mut m,RX+4),0);
    (write,read,stopped)
}

// Actual early completion dispatch through next control-write construction.
// The RX buffers are explicit scratch inputs only; no F0 data/states supplied
// to a running target. Early status is stored, but not used to choose the
// next command. Then separately test the first new write-completion status
// bit check on an independent scratch value, stopping before higher-level
// retry or error handling. No OS helper is mocked and no WLAN-ready state.
fn early_completion_control(fw:&[u8],ppm:&[u8],early_value:u32,early_status:u32,new_status:u32)->(u64,u64,u64) {
    let (mut m,stack,_candidate)=machine(fw,ppm);
    construct(&mut m,stack,false,0xa5);
    write_u32(&mut m,RX,early_value);
    write_u32(&mut m,RX+4,early_status);
    // Original INIT2 constructor restores increment-address mode at
    // 0x802c0f66 after transport returns. Explicit completed-call scratch
    // context, NOT a simulated successful initial transport.
    write_u32(&mut m,OBJ+0x28,1);
    m.uc.reg_write(RegisterARM::R4,OBJ+0x600).unwrap();
    m.uc.reg_write(RegisterARM::SP,stack).unwrap();
    let dispatch=run_bounded(&mut m,0x8042_943e,TRANSPORT_VENEER,"next_control_write");
    assert_eq!(read_u32(&mut m,OBJ+0x700+0x30),0x12);
    assert_eq!(read_u32(&mut m,OBJ+0x44),early_status);
    assert_eq!(m.uc.reg_read(RegisterARM::R1).unwrap(),TX);
    assert_eq!(m.uc.reg_read(RegisterARM::R2).unwrap(),6);
    assert_eq!(m.uc.reg_read(RegisterARM::R3).unwrap(),RX);
    let sp=m.uc.reg_read(RegisterARM::SP).unwrap();
    assert_eq!(read_u32(&mut m,sp),4);
    let bytes=m.uc.mem_read_as_vec(TX,6).unwrap();
    assert_eq!(&bytes[..5],&[1,0,0,0xc0,0x80]);
    assert_eq!(read_u32(&mut m,OBJ+0x40),0);
    assert_eq!(m.st.borrow().spi.tx_word_count(),0);
    // Fresh parser input for the next write's own status trailer. In the
    // Broadcom candidate data sheet Table 6 bit 2 is F1/F2/F3 write overflow.
    // We show it matters, rather than invent a hardware status.
    write_u32(&mut m,RX,new_status);
    m.uc.reg_write(RegisterARM::R0,OBJ).unwrap();
    m.uc.reg_write(RegisterARM::SP,stack).unwrap();
    m.uc.reg_write(RegisterARM::LR,0x8013_0001).unwrap();
    let checked=run_bounded(&mut m,0x802c_0f94,0x8013_0000,"new_write_status_return");
    assert_eq!(read_u32(&mut m,OBJ+0x44),new_status);
    let result=m.uc.reg_read(RegisterARM::R0).unwrap();
    assert_eq!(result,((new_status>>2)&1) as u64);
    (dispatch,checked,result)
}

// Deliberately NOT a chip candidate: a bounded symbolic sample fixture.
// These arbitrary test representatives are used only to verify guest
// dataflow/control-flow independence at an unresolved physical interface.
// Every sampled value here is test data, including undefined/extra clocks.
// No scratch value is claimed to be a meaningful hardware status or RX packet.
struct EarlySampleFixture {
    policy: UndefinedSamplePolicy,
    powered: bool,
    selected: bool,
    clocks: usize,
}
impl EarlySampleFixture {
    fn representative(&self,index:usize)->u16 {
        match self.policy {
            UndefinedSamplePolicy::Fixed(word)=>word,
            UndefinedSamplePolicy::Alternating(a,b)=>if index%2==0 {a}else{b},
        }
    }
}
struct EarlySampleAdapter(Rc<RefCell<EarlySampleFixture>>);
impl SpiTarget for EarlySampleAdapter {
    fn transfer_word(&mut self,_tx:u16)->Option<u16> {
        let mut s=self.0.borrow_mut();
        if !s.powered||!s.selected||s.clocks>=14 {return None}
        let value=s.representative(s.clocks);
        s.clocks+=1;
        Some(value)
    }
}
impl WlanBoardTarget for EarlySampleAdapter {
    fn power_changed(&mut self,powered:bool) {self.0.borrow_mut().powered=powered;}
    fn select_changed(&mut self,selected:bool) {self.0.borrow_mut().selected=selected;}
}
fn unresolved_early_host_control(fw:&[u8],ppm:&[u8],policy:UndefinedSamplePolicy)->(u64,u64,u64) {
    let (mut m,stack,c)=machine(fw,ppm);
    let init1_count=init1(&mut m,stack,&c);
    assert_eq!(init1_count,67);
    let (bytes,rx)=construct(&mut m,stack,false,0x9a);
    assert_eq!(bytes.len(),20); assert_eq!(rx,8);
    let sampler=Rc::new(RefCell::new(EarlySampleFixture{policy,powered:false,selected:false,clocks:0}));
    m.st.borrow_mut().spi.attach_wlan_board_target(Box::new(EarlySampleAdapter(Rc::clone(&sampler))));
    assert!(sampler.borrow().powered); assert!(!sampler.borrow().selected);
    select(&mut m,true);
    write_setup(&mut m,10);
    let write=run_bounded(&mut m,0x8073_a838,0x8073_a862,"write_before_os_helper");
    assert_eq!(sampler.borrow().clocks,10);
    // Original TX helper discarded all ten samples, including arbitrary
    // test representatives of the unresolved live-status/extra clocks.
    assert_eq!(read_u32(&mut m,RX),0);
    read_setup(&mut m,stack,4,RX);
    let read=run_bounded(&mut m,0x8073_a6e6,0x8073_a726,"read_before_os_helper");
    let expected:Vec<u8>=(10..14).flat_map(|i|sampler.borrow().representative(i).to_le_bytes()).collect();
    assert_eq!(m.uc.mem_read_as_vec(RX,8).unwrap(),expected);
    assert_eq!(sampler.borrow().clocks,14);
    select(&mut m,false);
    let sampled_status=u32::from_le_bytes(expected[4..8].try_into().unwrap());
    // Independent actual original parser/state step after completed scratch
    // polling primitives. Restore the constructor's documented post-call
    // setting; no OS completion or physical device state is asserted.
    write_u32(&mut m,OBJ+0x28,1);
    m.uc.reg_write(RegisterARM::R4,OBJ+0x600).unwrap();
    m.uc.reg_write(RegisterARM::SP,stack).unwrap();
    let dispatch=run_bounded(&mut m,0x8042_943e,TRANSPORT_VENEER,"next_control_write");
    assert_eq!(read_u32(&mut m,OBJ+0x700+0x30),0x12);
    assert_eq!(read_u32(&mut m,OBJ+0x44),sampled_status);
    assert_eq!(m.uc.reg_read(RegisterARM::R2).unwrap(),6);
    assert_eq!(&m.uc.mem_read_as_vec(TX,5).unwrap(),&[1,0,0,0xc0,0x80]);
    assert_eq!(m.st.borrow().spi.tx_word_count(),18);
    // Stop before emitting any wake/configuration command. The fixture
    // cannot produce a fifteenth sample, even if accidentally retained.
    assert_eq!(sampler.borrow().clocks,14);
    (write,read,dispatch)
}

// Explicit bridge for the conditional symbolic model. Unknown bits are
// represented ONLY by chosen scratch trial masks. This adapter exists only in
// this exact-archive manual probe, never in normal boot or production target.
// Retain provenance of known/unknown samples, not merely an integer status.
struct ConditionalControl {
    model:ConditionalInit,
    policy:UndefinedSamplePolicy,
    words:usize,
    write_status_known_low:usize,
    write_status_unknown_high:usize,
    unknown_read_status:usize,
    extra_early:usize,
}
struct ConditionalAdapter(Rc<RefCell<ConditionalControl>>);
impl SpiTarget for ConditionalAdapter {
    fn transfer_word(&mut self,word:u16)->Option<u16>{
        let mut c=self.0.borrow_mut();
        let sample=c.model.shift_word(word)?;
        let raw=match c.policy {
            UndefinedSamplePolicy::Fixed(value)=>value,
            UndefinedSamplePolicy::Alternating(a,b)=>if c.words%2==0 {a}else{b},
        };
        c.words+=1;
        match sample.origin {
            Origin::ConditionalWriteStatus if sample.known_mask==4=>{
                assert_eq!(sample.known_value,0);c.write_status_known_low+=1;
            }
            Origin::ConditionalWriteStatus=>{
                assert_eq!(sample.known_mask,0);c.write_status_unknown_high+=1;
            }
            Origin::UnknownReadStatus=>{
                assert_eq!(sample.known_mask,0);c.unknown_read_status+=1;
            }
            Origin::UnsupportedEarlyPostFrame=>{
                assert_eq!(sample.known_mask,0);c.extra_early+=1;
            }
            _=>{},
        }
        Some(sample.representative_for_control(raw))
    }
}
impl WlanBoardTarget for ConditionalAdapter {
    fn power_changed(&mut self,powered:bool){self.0.borrow_mut().model.power_changed(powered);}
    fn select_changed(&mut self,selected:bool){self.0.borrow_mut().model.select_changed(selected);}
}

fn next_guest_descriptor(m:&mut Machine<'_>,stack:u64,entry:u64,state:u32,tx:u64,rx:u32)->(u64,Vec<u8>){
    next_guest_descriptor_at(m,stack,entry,state,tx,rx,OBJ+0xc00)
}
fn next_guest_descriptor_at(m:&mut Machine<'_>,stack:u64,entry:u64,state:u32,tx:u64,rx:u32,progress:u64)->(u64,Vec<u8>){
    // Original state callback ABI, after the detached polling primitive
    // boundary. No transport return value or status is mocked. All later
    // configuration data is generated by the original guest constructor.
    m.uc.reg_write(RegisterARM::R4,OBJ+0x600).unwrap();
    m.uc.reg_write(RegisterARM::SP,stack).unwrap();
    write_u32(m,stack+0x20,(OBJ+0x700) as u32);
    write_u32(m,stack+0x24,progress as u32);
    let n=run_bounded(m,entry,TRANSPORT_VENEER,"next_symbolic_descriptor");
    assert_eq!(read_u32(m,OBJ+0x700+0x30),state);
    assert_eq!(m.uc.reg_read(RegisterARM::R1).unwrap(),TX);
    assert_eq!(m.uc.reg_read(RegisterARM::R2).unwrap(),tx);
    assert_eq!(m.uc.reg_read(RegisterARM::R3).unwrap(),RX);
    let sp=m.uc.reg_read(RegisterARM::SP).unwrap();
    assert_eq!(read_u32(m,sp),rx);
    (n,m.uc.mem_read_as_vec(TX,tx as usize).unwrap())
}

fn actual_control_shift(m:&mut Machine<'_>,stack:u64,tx:usize,rx:usize,c:&Rc<RefCell<ConditionalControl>>)->(u64,u64) {
    let before=c.borrow().words;
    select(m,true);write_setup(m,tx/2);
    let w=run_bounded(m,0x8073_a838,0x8073_a862,"write_before_os_helper");
    assert_eq!(m.uc.reg_read(RegisterARM::R4).unwrap(),(tx/2) as u64);
    let mut r=0;
    if rx>0 {
        read_setup(m,stack,rx/2,RX);
        r=run_bounded(m,0x8073_a6e6,0x8073_a726,"read_before_os_helper");
    }
    select(m,false);
    assert_eq!(c.borrow().words-before,(tx+rx)/2);
    assert_eq!(c.borrow().model.stop(),None);
    (w,r)
}

// Complete the bounded *conditional control* from original guest INIT1 to
// the original later test comparison. Actual logical register configuration
// is derived from the native guest write words, NOT an installed snapshot.
// The unresolved early extra clocks remain a stated assumption; no physical
// state, readiness, OS synchronization, or usable WLAN is demonstrated.
fn conditional_guest_prefix(fw:&[u8],ppm:&[u8],policy:UndefinedSamplePolicy,timing:InitialTiming,
    modeled_f1:Option<(ClockProfile,u64,PackageHypothesis,BackplaneScope)>)->Vec<u64>{
    let (mut m,stack,_strict_candidate)=machine(fw,ppm);
    let c=Rc::new(RefCell::new(ConditionalControl{
        model:ConditionalInit::new(timing),policy,words:0,write_status_known_low:0,
        write_status_unknown_high:0,unknown_read_status:0,extra_early:0,
    }));
    m.st.borrow_mut().spi.attach_wlan_board_target(Box::new(ConditionalAdapter(Rc::clone(&c))));
    let owner_speed=modeled_f1.is_some_and(|(_,_,_,scope)|matches!(scope,BackplaneScope::CoreResetAndF0Control(_)|BackplaneScope::CoreResetAndF0ControlRam(_)));
    let (bytes,rx)=construct_state_with_owner_speed(&mut m,stack,0x10,0xa5,owner_speed);
    assert_eq!(bytes.len(),8);assert_eq!(rx,0);
    let (w1,r1)=actual_control_shift(&mut m,stack,8,0,&c);
    assert_eq!(c.borrow().model.step(),Step::EarlyRead);
    let (dispatch2,bytes)=next_guest_descriptor(&mut m,stack,0x8042_93f4,0x11,20,8);
    assert_eq!(&bytes[..4],&[4,0xa0,0,0]);
    let (w2,r2)=actual_control_shift(&mut m,stack,20,8,&c);
    assert_eq!(c.borrow().model.step(),Step::Wake);
    let early_status=read_u32(&mut m,RX+4);
    // Execute the exact original constructor suffix that restores the
    // increment-access setting after the transport call; stop before pop.
    // No simulated OS completion is supplied to the caller.
    m.uc.reg_write(RegisterARM::R4,OBJ).unwrap();
    let restore=run_bounded(&mut m,0x802c_0f64,0x802c_0f68,"restore_increment_mode");
    assert_eq!(read_u32(&mut m,OBJ+0x28),1);

    let (dispatch3,bytes)=next_guest_descriptor(&mut m,stack,0x8042_943e,0x12,6,4);
    assert_eq!(&bytes[..5],&[1,0,0,0xc0,if owner_speed {0x90}else{0x80}]);
    assert_eq!(read_u32(&mut m,OBJ+0x44),early_status);
    let (w3,r3)=actual_control_shift(&mut m,stack,6,4,&c);
    let status3=read_u32(&mut m,RX);assert_eq!(status3&4,0);
    assert_eq!(c.borrow().model.step(),Step::Delay);
    assert!(c.borrow().model.settings().wake_requested);

    let (dispatch4,bytes)=next_guest_descriptor(&mut m,stack,0x8042_947c,0x1c,6,4);
    assert_eq!(&bytes[..5],&[1,8,0,0xc0,16]);
    assert_eq!(read_u32(&mut m,OBJ+0x44),status3);
    let (w4,r4)=actual_control_shift(&mut m,stack,6,4,&c);
    let status4=read_u32(&mut m,RX);assert_eq!(status4&4,0);
    assert_eq!(c.borrow().model.step(),Step::StatusControl);
    assert_eq!(c.borrow().model.settings().response_delay_bytes,16);

    let (dispatch5,bytes)=next_guest_descriptor(&mut m,stack,0x8042_94b4,0x1d,6,4);
    assert_eq!(&bytes[..5],&[1,0x10,0,0xc0,7]);
    assert_eq!(read_u32(&mut m,OBJ+0x44),status4);
    let (w5,r5)=actual_control_shift(&mut m,stack,6,4,&c);
    let status5=read_u32(&mut m,RX);assert_eq!(status5&4,0);
    assert_eq!(c.borrow().model.step(),Step::LaterTest);
    let settings=c.borrow().model.settings();
    assert!(settings.delay_all_functions);assert!(settings.interrupt_with_status);

    let (dispatch6,bytes)=next_guest_descriptor(&mut m,stack,0x8042_94da,0x1e,20,8);
    assert_eq!(&bytes[..4],&[4,0xa0,0,0x40]);
    assert_eq!(read_u32(&mut m,OBJ+0x44),status5);
    let (w6,r6)=actual_control_shift(&mut m,stack,20,8,&c);
    let test_signature=read_u32(&mut m,RX);
    assert_eq!(test_signature,0xfeed_bead);
    let status6=read_u32(&mut m,RX+4);
    assert_eq!(c.borrow().model.step(),Step::InterruptClear);
    // Actual test completion must compare recovered value (not a seeded
    // receive buffer) and generate the next state.
    let (dispatch7,bytes)=next_guest_descriptor(&mut m,stack,0x8042_94fa,0x1f,6,4);
    assert_eq!(&bytes[..6],&[2,0x20,0,0xc0,0x99,0]);
    assert_eq!(read_u32(&mut m,OBJ+0x44),status6);
    // The GPL-published legacy register facts justify recording this exact
    // F0 clear request. Do NOT infer a current cleared IRQ or latch value.
    let mut logical=Bcm4329F0::default();
    assert_eq!(logical.write(GspiHeader::from_guest_le([2,0x20,0,0xc0]),0x99),
        Err(AccessError::ReservedBits(4))); // strict model remains unchanged
    let (w7,r7)=actual_control_shift(&mut m,stack,6,4,&c);
    let status7=read_u32(&mut m,RX);assert_eq!(status7&4,0);
    assert_eq!(c.borrow().model.evidence().interrupt_clear_requested,0x99);
    assert_eq!(c.borrow().model.step(),Step::InterruptEnable);
    let (dispatch8,bytes)=next_guest_descriptor(&mut m,stack,0x8042_9520,0x20,6,4);
    assert_eq!(&bytes[..6],&[2,0x30,0,0xc0,0xbf,0x20]);
    assert_eq!(read_u32(&mut m,OBJ+0x44),status7);
    let (w8,r8)=actual_control_shift(&mut m,stack,6,4,&c);
    let status8=read_u32(&mut m,RX);assert_eq!(status8&4,0);
    assert_eq!(c.borrow().model.step(),Step::Done);

    // Original next completion parses the status, enters state0x21 and
    // reaches the OS callback-object dereference. No OS callback is mocked,
    // no delay advanced and no dynamic clock availability presumed.
    m.uc.reg_write(RegisterARM::R4,OBJ+0x600).unwrap();
    m.uc.reg_write(RegisterARM::SP,stack).unwrap();
    write_u32(&mut m,stack+0x20,(OBJ+0x700) as u32);
    write_u32(&mut m,stack+0x24,(OBJ+0xc00) as u32);
    let wait_dispatch=run_bounded(&mut m,0x8042_9604,0x8042_961c,"native_os_wait_boundary");
    assert_eq!(read_u32(&mut m,OBJ+0x700+0x30),0x21);
    assert_eq!(read_u32(&mut m,OBJ+0x44),status8);
    let evidence=c.borrow();
    assert_eq!(evidence.words,57);
    assert_eq!(evidence.extra_early,if timing==InitialTiming::ResetF0NoDelay {8}else{0});
    assert_eq!(evidence.write_status_known_low,5);assert_eq!(evidence.write_status_unknown_high,5);
    assert_eq!(evidence.unknown_read_status,4);
    assert_eq!(evidence.model.evidence().unknown_resync_status_words,2);
    assert_eq!(evidence.model.evidence().conditional_write_count,5);
    assert_eq!(m.st.borrow().spi.tx_word_count(),57);
    let settings=evidence.model.settings();
    drop(evidence);
    let mut counts=vec![w1,r1,dispatch2,w2,r2,restore,dispatch3,w3,r3,dispatch4,w4,r4,dispatch5,w5,r5,dispatch6,w6,r6,dispatch7,w7,r7,dispatch8,w8,r8,wait_dispatch];
    if let Some((profile,elapsed,package,scope))=modeled_f1 {
        counts.extend(modeled_f1_guest(&mut m,stack,settings,test_signature,profile,elapsed,package,scope,policy));
    }
    counts
}

// Independent original F1 constructor and parser boundary controls. We do not
// fake completion of state0x21 wait, F1 write or actual oscillator. Direct
// scratch inputs establish precisely which unknown clock bits matter.
fn dynamic_clock_gate_control(fw:&[u8],ppm:&[u8],clock_bits:u8)->(u64,u64,u64){
    let (mut m,stack,_)=machine(fw,ppm);
    construct(&mut m,stack,false,0x5a);
    write_u32(&mut m,OBJ+0x28,1);
    let (write_dispatch,bytes)=next_guest_descriptor(&mut m,stack,0x8042_9628,0x22,6,4);
    assert_eq!(&bytes[..5],&[1,0x70,0,0xd8,0x1b]);
    // This is a separate original constructor entry after the documented F1
    // write completion branch, not a fabricated successful F1 transfer.
    let (read_dispatch,bytes)=next_guest_descriptor(&mut m,stack,0x8042_9640,0x24,20,6);
    assert_eq!(&bytes[..4],&[1,0x70,0,0x58]);
    assert_eq!(read_u32(&mut m,OBJ+0x34),1);
    assert_eq!(read_u32(&mut m,OBJ+0x40),0);
    // Deliberate scratch data, NOT a clock status generated by the model.
    m.uc.mem_write(RX,&[clock_bits,0,0,0,0,0]).unwrap();
    m.uc.reg_write(RegisterARM::R4,OBJ+0x600).unwrap();
    m.uc.reg_write(RegisterARM::SP,stack).unwrap();
    let parser=run_bounded(&mut m,0x8042_964e,0x8042_9664,"first_dynamic_clock_compare");
    assert_eq!(read_u32(&mut m,stack+0x18),clock_bits as u32);
    let z=(m.uc.reg_read(RegisterARM::CPSR).unwrap()>>30)&1;
    assert_eq!(z,((clock_bits&0xc0)==0x40) as u64);
    assert_eq!(m.st.borrow().spi.tx_word_count(),0);
    (write_dispatch,read_dispatch,parser)
}

fn conditional_controls(fw:&[u8],ppm:&[u8],policies:[UndefinedSamplePolicy;4]){
    let mut conditional=Vec::new();
    for timing in [InitialTiming::ResetF0NoDelay,InitialTiming::Retained16BitDelay16] {
        for policy in policies {
            conditional.push(conditional_guest_prefix(fw,ppm,policy,timing,None));
        }
    }
    assert!(conditional.iter().all(|x|x==&conditional[0]));
    let mut clocks=Vec::new();
    for bits in [0x00,0x40,0x80,0xc0] {clocks.push(dynamic_clock_gate_control(fw,ppm,bits));}
    assert!(clocks.iter().all(|x|x==&clocks[0]));
    println!("conditional_native_prefix_cases={} initial_timing_hypotheses=2 original_F0_writes=5 known_status_mask_bit2_only=true actual_test_FEEDBEAD_compared=true irq_clear_request_only=true next_state=0x21 actual_OS_wait_boundary=true total_words=57 same_instruction_counts={:?}; physical_initial_state=unknown; not_complete_WLAN",conditional.len(),conditional[0]);
    println!("dynamic_clock_gate_scratch_cases={} F1_write_constructor={} F1_read_constructor={} native_parser={} exact_guest_match=0x40_in_mask_0xC0; no_F1_clocks_or_OS_wait_completion",clocks.len(),clocks[0].0,clocks[0].1,clocks[0].2);
}

// Explicit candidate-model adapter, only in this manual probe. Unknown
// status and unknown chipcommon upper bits are sampled as test representatives;
// modeled clock byte/candidate low ID have distinct provenance, not physical
// Nokia values or a complete chip identification.
struct ModeledF1Control {
    model:ModeledF1,
    policy:UndefinedSamplePolicy,
    words:usize,
    clock_data_words:usize,
    known_id_words:usize,
    unknown_id_words:usize,
    chipcontrol_repr:Vec<u16>,
}
struct ModeledF1Adapter(Rc<RefCell<ModeledF1Control>>);
impl SpiTarget for ModeledF1Adapter {
    fn transfer_word(&mut self,word:u16)->Option<u16>{
        let mut c=self.0.borrow_mut();
        let sample=c.model.shift_word(word)?;
        let unknown=match c.policy{
            UndefinedSamplePolicy::Fixed(v)=>v,
            UndefinedSamplePolicy::Alternating(a,b)=>if c.words%2==0 {a}else{b},
        };
        c.words+=1;
        match sample.origin{
            F1Origin::ModeledClockRegister=>{assert_eq!(sample.known_mask,0xff);c.clock_data_words+=1;}
            F1Origin::CandidateIdLow16=>{assert_eq!(sample.known_mask,0xffff);c.known_id_words+=1;}
            F1Origin::CandidateIdUpperMasked=>{assert_eq!(sample.known_mask&0xff0f,0);c.unknown_id_words+=1;}
            F1Origin::CandidateCoreIdMasked=>{assert_eq!(sample.known_mask,0x8ff0);}
            F1Origin::CandidateCoreVendor=>{assert_eq!(sample.known_value,0x4243);}
            F1Origin::UnknownChipControlData=>{
                assert_eq!(sample.known_mask,0);c.chipcontrol_repr.push(unknown);
            }
            _=>{}
        }
        Some(sample.representative_for_control(unknown))
    }
}
impl WlanBoardTarget for ModeledF1Adapter {
    fn power_changed(&mut self,on:bool){self.0.borrow_mut().model.power_changed(on);}
    fn select_changed(&mut self,on:bool){self.0.borrow_mut().model.select_changed(on);}
}
fn f1_shift(m:&mut Machine<'_>,stack:u64,tx:usize,rx:usize,c:&Rc<RefCell<ModeledF1Control>>)->(u64,u64){
    let before=c.borrow().words;
    select(m,true);write_setup(m,tx/2);
    let w=run_bounded(m,0x8073_a838,0x8073_a862,"write_before_os_helper");
    assert_eq!(m.uc.reg_read(RegisterARM::R4).unwrap(),(tx/2) as u64);
    read_setup(m,stack,rx/2,RX);
    let r=run_bounded(m,0x8073_a6e6,0x8073_a726,"read_before_os_helper");
    select(m,false);assert_eq!(c.borrow().words-before,(tx+rx)/2);
    assert_eq!(c.borrow().model.stop(),None);(w,r)
}
fn modeled_f1_guest(m:&mut Machine<'_>,stack:u64,settings:BusSettings,test_signature:u32,
    profile:ClockProfile,elapsed:u64,package:PackageHypothesis,scope:BackplaneScope,policy:UndefinedSamplePolicy)->Vec<u64>{
    let c=Rc::new(RefCell::new(ModeledF1Control{
        model:ModeledF1::new_with_scope(profile,package,scope).unwrap(),policy,words:0,clock_data_words:0,known_id_words:0,unknown_id_words:0,chipcontrol_repr:Vec::new(),
    }));
    m.st.borrow_mut().spi.attach_wlan_board_target(Box::new(ModeledF1Adapter(Rc::clone(&c))));
    c.borrow_mut().model.register_conditional_f0_prefix(settings,test_signature).unwrap();
    // Explicit model-time scenario after native state0x21 wait boundary.
    // Do NOT mock that OS callback, interpret literal0x2710 as time, or
    // claim this delay was observed on the Nokia board.
    c.borrow_mut().model.set_elapsed_model_us(elapsed).unwrap();
    let (d1,bytes)=next_guest_descriptor(m,stack,0x8042_9628,0x22,6,4);
    assert_eq!(&bytes[..5],&[1,0x70,0,0xd8,0x1b]);
    let (w1,r1)=f1_shift(m,stack,6,4,&c);
    let wstatus=read_u32(m,RX);assert_eq!(wstatus&4,0);
    let (d2,bytes)=next_guest_descriptor(m,stack,0x8042_9634,0x24,20,6);
    assert_eq!(&bytes[..4],&[1,0x70,0,0x58]);
    assert_eq!(read_u32(m,OBJ+0x44),wstatus);
    let (w2,r2)=f1_shift(m,stack,20,6,&c);
    let clock_byte=m.uc.mem_read_as_vec(RX,1).unwrap()[0];
    assert_eq!(clock_byte,c.borrow().model.clock().availability().unwrap().register);
    let modeled_normal_alp=profile.order==AvailabilityOrder::AlpBit6HtBit7&&
        profile.oscillator==Oscillator::DocumentedDefault8ms&&elapsed>8000;
    assert_eq!((clock_byte&0xc0)==0x40,modeled_normal_alp);
    let mut counts=vec![d1,w1,r1,d2,w2,r2];
    if !modeled_normal_alp {
        // Native branch check with actual modeled F1 RX byte, NOT a scratch
        // ready toggle. Leave the guest at the rejecting comparison boundary.
        m.uc.reg_write(RegisterARM::R4,OBJ+0x600).unwrap();
        m.uc.reg_write(RegisterARM::SP,stack).unwrap();
        let d=run_bounded(m,0x8042_964e,0x8042_9664,"modeled_clock_gate_reject");
        let z=(m.uc.reg_read(RegisterARM::CPSR).unwrap()>>30)&1;
        assert_eq!(z,0);assert_eq!(read_u32(m,stack+0x18),clock_byte as u32);
        assert_eq!(c.borrow().model.counters().words,18);
        assert_eq!(c.borrow().model.window().base(),None);
        println!("modeled_candidate_clock_gate_rejected profile_order={:?} oscillator={:?} elapsed_model_us={} native_compare_insns={} no_backplane_access=true",profile.order,profile.oscillator,elapsed,d);
        counts.push(d);return counts;
    }
    // Explicit invalid-window-cache fixture: force original guest to issue
    // all three documented SB window-latch writes. Actual initial Nokia
    // cache/hardware window not assumed. No F1 memory reads yet.
    write_u32(m,stack+0x1c,(OBJ+0xd00) as u32);
    write_u32(m,stack+0x28,(OBJ+0xe00) as u32);
    write_u32(m,OBJ+0xc00+0x3c,0xffff_ffff);
    let (d3,bytes)=next_guest_descriptor(m,stack,0x8042_964e,2,6,4);
    assert_eq!(read_u32(m,stack+0x18),clock_byte as u32);
    assert_eq!(&bytes[..5],&[1,0x50,0,0xd8,0]);
    let (w3,r3)=f1_shift(m,stack,6,4,&c);
    assert_eq!(c.borrow().model.window().base(),None);
    assert_eq!(read_u32(m,RX)&4,0);
    let (d4,bytes)=next_guest_descriptor(m,stack,0x8042_915e,3,6,4);
    assert_eq!(&bytes[..5],&[1,0x58,0,0xd8,0]);
    let (w4,r4)=f1_shift(m,stack,6,4,&c);
    assert_eq!(c.borrow().model.window().base(),None);
    assert_eq!(read_u32(m,RX)&4,0);
    let (d5,bytes)=next_guest_descriptor(m,stack,0x8042_91a2,4,6,4);
    assert_eq!(&bytes[..5],&[1,0x60,0,0xd8,0x18]);
    let (w5,r5)=f1_shift(m,stack,6,4,&c);
    assert_eq!(c.borrow().model.window().base(),Some(0x1800_0000));
    assert_eq!(read_u32(m,RX)&4,0);
    let (d6,bytes)=next_guest_descriptor(m,stack,0x8042_91d2,0x26,20,8);
    assert_eq!(&bytes[..4],&[4,0,0,0x54]);
    assert_eq!(read_u32(m,OBJ+0xc00+0x3c),0x1800_0000);
    let (w6,r6)=f1_shift(m,stack,20,8,&c);
    let received=read_u32(m,RX);
    assert_eq!(received&0xffff,0x4329);
    // First consequential unknown is package field (not guessed revision).
    // Run original chip-ID comparison and decoding up to that package test.
    // ID low16 is the selected documented BCM4329 model; higher bits are
    // masked, so no actual phone identity or core revision is asserted.
    m.uc.reg_write(RegisterARM::R4,OBJ+0x600).unwrap();
    m.uc.reg_write(RegisterARM::SP,stack).unwrap();
    let d7=run_bounded(m,0x8042_96ae,0x8042_9702,"first_package_dependent_compare");
    assert_eq!(read_u32(m,OBJ+0x600+0x70),0x4329);
    assert_eq!(read_u32(m,OBJ+0x600+0x74),(received>>16)&0xf);
    assert_eq!(read_u32(m,OBJ+0x600+0x78),(received>>20)&0xf);
    assert_eq!(m.uc.reg_read(RegisterARM::R1).unwrap(),((received>>20)&0xf) as u64);
    assert_eq!(m.uc.reg_read(RegisterARM::R2).unwrap(),0x48000);
    let c_ref=c.borrow();
    assert_eq!(c_ref.model.counters().words,47);
    assert_eq!(c_ref.model.counters().accepted_writes,4);
    assert_eq!(c_ref.clock_data_words,1);assert_eq!(c_ref.known_id_words,1);assert_eq!(c_ref.unknown_id_words,1);
    assert_eq!(m.st.borrow().spi.tx_word_count(),104);
    drop(c_ref);
    counts.extend([d3,w3,r3,d4,w4,r4,d5,w5,r5,d6,w6,r6,d7]);
    if package==PackageHypothesis::Unknown {
        println!("modeled_BCM4329_candidate_id_low16_known=true native_ID_branch_reached=true first_unknown_package_compare_insns={} F1_clock_and_window_words=47 upper_id_bits_unknown=true no_chip_revision_claim",d7);
        return counts;
    }
    // Separate explicit documented package alternative in which package
    // bits are model-known (0 or 1). Continue actual compare/branch only
    // in that conditional model; do NOT pick a package for unknown case.
    let selected=if package==PackageHypothesis::Package289{0}else{1};
    assert_eq!((received>>20)&0xf,selected);
    m.st.borrow_mut().hle_stops.remove(&0x8042_9702);
    let (d8,bytes)=next_guest_descriptor(m,stack,0x8042_9702,0x27,20,8);
    assert_eq!(&bytes[..4],&[4,0xe0,0x7f,0x54]);
    assert_eq!(read_u32(m,OBJ+0x600+0x78),selected);
    assert_eq!(read_u32(m,OBJ+0xe00+8),0x48000);
    assert_eq!(c.borrow().model.counters().words,47); // core read not sent
    println!("explicit_documented_package_hypothesis={:?} same_next_unsupported_core_revision_0x18000ffc=true native_constructor_insns={} no_physical_package_or_revision_claim",package,d8);
    counts.push(d8);
    if scope!=BackplaneScope::IdOnly{
        let mode=match scope {BackplaneScope::CoreResetAndF0Control(x)|BackplaneScope::CoreResetAndF0ControlRam(x)=>Some(x),_=>None};
        counts.extend(modeled_core_guest(m,stack,&c,policy,mode, matches!(scope,BackplaneScope::CoreResetAndF0ControlRam(_)),package));
    }
    counts
}

fn verify_header(bytes:&[u8],write:bool,function:u8,address:u32,width:u16){
    let h=GspiHeader::from_guest_le(bytes[..4].try_into().unwrap());
    assert_eq!(h.is_write(),write);assert_eq!(h.function(),function);assert_eq!(h.address(),address);
    assert_eq!(h.length_field(),width);
}
fn verify_write32(bytes:&[u8],address:u32,value:u32){
    verify_header(bytes,true,1,address,4);
    assert_eq!(u32::from_le_bytes(bytes[4..8].try_into().unwrap()),value);
}

// Actual native core/PMU setup continuation in the explicit candidate model.
// Unknown core revision stays masked; original guest stores it but these
// next commands are independently checked for invariance. No ARM CPU or
// firmware execution takes place. No unknown chipcontrol value is selected
// by us: only a trial representative is carried through an identity RMW.
fn modeled_core_guest(m:&mut Machine<'_>,stack:u64,c:&Rc<RefCell<ModeledF1Control>>,
    policy:UndefinedSamplePolicy,mode:Option<ControlReadback>,ram:bool,package:PackageHypothesis)->Vec<u64>{
    let (w1,r1)=f1_shift(m,stack,20,8,c);
    let core_word=read_u32(m,RX);
    assert_eq!(core_word&0x8ff0,0x8000);
    assert_eq!(core_word>>16,0x4243);
    let unknown_rev=((core_word>>8)&0x70)|(core_word&0xf);
    let (d2,bytes)=next_guest_descriptor(m,stack,0x8042_9724,0x2d,8,4);
    assert_eq!(read_u32(m,OBJ+0x600+0x7c),unknown_rev);
    verify_write32(&bytes,0xaf98,0x30001);
    let (w2,r2)=f1_shift(m,stack,8,4,c);
    assert!(c.borrow().model.core_evidence().reset_asserted);
    assert!(c.borrow().model.core_evidence().core_clock_enabled);
    assert!(c.borrow().model.core_evidence().force_gated_clocks);
    let (d3,bytes)=next_guest_descriptor(m,stack,0x8042_9760,0x2e,8,4);
    verify_write32(&bytes,0xaf9c,0);
    let (w3,r3)=f1_shift(m,stack,8,4,c);
    assert_eq!(c.borrow().model.core_evidence().serror_clear_requests,1);

    // The actual intervening veneer reaches a pure flag helper, which
    // reads caller+0x470 for null and stores a boolean in SPI object+0x7c.
    // Test both flag values as explicit caller fixtures, not OS timing.
    let fixture_flag=if policy==UndefinedSamplePolicy::Fixed(0){0}else{1};
    write_u32(m,OBJ+0x600+0x470,fixture_flag);
    let (d4,bytes)=next_guest_descriptor(m,stack,0x8042_977e,0x2f,8,4);
    assert_eq!(read_u32(m,OBJ+0x7c),(fixture_flag==0) as u32);
    verify_write32(&bytes,0xaf90,0);
    let (w4,r4)=f1_shift(m,stack,8,4,c);
    assert_eq!(c.borrow().model.core_evidence().serror_clear_requests,1);
    assert_eq!(c.borrow().model.core_evidence().initiator_error_clear_requests,1);
    let (d5,bytes)=next_guest_descriptor(m,stack,0x8042_97a4,0x31,8,4);
    verify_write32(&bytes,0x8650,1);
    let (w5,r5)=f1_shift(m,stack,8,4,c);
    assert_eq!(c.borrow().model.core_evidence().chipcontrol_selector,Some(1));
    let (d6,bytes)=next_guest_descriptor(m,stack,0x8042_97ce,0x32,20,8);
    verify_header(&bytes,false,1,0x8654,4);
    let (w6,r6)=f1_shift(m,stack,20,8,c);
    let token=read_u32(m,RX);
    {
        let mut c=c.borrow_mut();
        assert_eq!(c.chipcontrol_repr.len(),2);
        assert_eq!(token,(c.chipcontrol_repr[0] as u32)|((c.chipcontrol_repr[1] as u32)<<16));
        c.model.record_chipcontrol_read_representative_for_control(token).unwrap();
    }
    let (d7,bytes)=next_guest_descriptor(m,stack,0x8042_97ec,0x33,8,4);
    verify_write32(&bytes,0x8654,token);
    let (w7,r7)=f1_shift(m,stack,8,4,c);
    assert_eq!(c.borrow().model.core_evidence().identity_writes,1);
    // Next actual state is a dynamic F0 bus-control read; not part of this
    // scoped F1 model. Do not send it or make wake/PLL status assumptions.
    let (d8,bytes)=next_guest_descriptor(m,stack,0x8042_982c,0x36,20,6);
    verify_header(&bytes,false,0,0,1);
    let e=c.borrow();
    assert_eq!(e.model.counters().words,105);
    assert_eq!(e.model.counters().accepted_writes,9);
    assert_eq!(e.model.counters().core_id_masked_words,1);
    assert_eq!(e.model.counters().core_vendor_words,1);
    assert!(e.model.core_evidence().reset_asserted);
    assert!(!e.model.clock().availability().unwrap().ht);
    assert_eq!(m.st.borrow().spi.tx_word_count(),162);
    println!("modeled_native_core_reset=true masked_core_revision_stored=true callback_flag_fixture={} actual_identity_RMW=true total_F1_words=105 ARM_not_executed",fixture_flag);
    drop(e);
    let mut counts=vec![w1,r1,d2,w2,r2,d3,w3,r3,d4,w4,r4,d5,w5,r5,d6,w6,r6,d7,w7,r7,d8];
    if let Some(mode)=mode {counts.extend(owner_speed_f0_rmw(m,stack,c,mode));
        if ram {assert_ne!(mode,ControlReadback::MaskedWakeReserved);counts.extend(owner_ram_first_blocks(m,stack,c,package));}}
    counts
}
// Owner IDB speed fields have been converted by actual native parser, and
// original speed setter selected bucket 5. Model does NOT assert an actual
// 48MHz physical clock. Here the native control RMW is exercised with explicit
// masked/retained/cleared-wake control readback alternatives.
fn owner_speed_f0_rmw(m:&mut Machine<'_>,stack:u64,c:&Rc<RefCell<ModeledF1Control>>,
    mode:ControlReadback)->Vec<u64>{
    assert_eq!(read_u32(m,OBJ+0x600+0x68),48_000_000);
    assert_eq!(read_u32(m,OBJ+0x600+0x6c),48_000_000);
    assert_eq!(read_u32(m,OBJ+0x48),5);
    let (w1,r1)=f1_shift(m,stack,20,6,c);
    let value=m.uc.mem_read_as_vec(RX,1).unwrap()[0];
    assert_eq!(value&0x3f,0x10);
    let (d2,bytes)=next_guest_descriptor(m,stack,0x8042_9840,0x37,6,4);
    verify_header(&bytes,true,0,0,1);
    // Actual speed comparison >=24MHz sets bit4, already set by wake0x90.
    // The guest must preserve every other bit including unresolved wake.
    assert_eq!(bytes[4],value|0x10);
    if mode==ControlReadback::MaskedWakeReserved{
        assert_eq!(c.borrow().model.core_evidence().bus_control_writes,0);
        println!("owner_IDB_config_48MHz_bucket5_unknown_wake_reserved_preserved_by_native_RMW=true stopped_before_write=true; no_measured_clock");
        return vec![w1,r1,d2];
    }
    assert_eq!(value&0x40,0,"explicit reserved-zero trial representative");
    let expected=if mode==ControlReadback::RetainedWrittenWake{0x90}else{0x10};
    assert_eq!(value,expected);
    let (w2,r2)=f1_shift(m,stack,6,4,c);
    assert_eq!(c.borrow().model.core_evidence().last_control_written,Some(expected));
    m.uc.reg_write(RegisterARM::R4,OBJ+0x600).unwrap();
    m.uc.reg_write(RegisterARM::SP,stack).unwrap();
    let finished=run_bounded(m,0x8042_986e,0x8042_988a,"initialization_callback_boundary");
    assert_eq!(read_u32(m,OBJ+0x700+0x30),0);
    assert_eq!(read_u32(m,OBJ+0x48),5);
    let e=c.borrow();assert_eq!(e.model.counters().words,123);
    assert_eq!(e.model.core_evidence().bus_control_writes,1);
    assert!(e.model.core_evidence().reset_asserted);
    assert!(!e.model.clock().availability().unwrap().ht);
    assert_eq!(m.st.borrow().spi.tx_word_count(),180);
    println!("owner_IDB_config_48MHz_bucket5_high_speed_write_validated=true wake_hypothesis={:?} native_callback_boundary_state0=true model_ARM_reset=true no_measured_clock_or_WLAN",mode);
    vec![w1,r1,d2,w2,r2,finished]
}
// Apply only the actual changed native window latches for each sequential
// block, then return the next original callback entry. This is not a
// synthesized window register write: the native dispatcher emits each one.
fn native_ram_window(m:&mut Machine<'_>,stack:u64,c:&Rc<RefCell<ModeledF1Control>>,
    entry:u64,offset:u32,counts:&mut Vec<u64>)->u64{
    native_ram_window_at(m,stack,c,entry,offset,counts,OBJ+0xc00)
}
fn native_ram_window_at(m:&mut Machine<'_>,stack:u64,c:&Rc<RefCell<ModeledF1Control>>,
    mut entry:u64,offset:u32,counts:&mut Vec<u64>,progress:u64)->u64{
    let old=c.borrow().model.window().base().expect("known previous window");
    let new=offset&!0x7fff;
    for (shift,state,address,callback) in [
        (8,2,0x1000a,0x8042_915e),(16,3,0x1000b,0x8042_91a2),(24,4,0x1000c,0x8042_91d2),
    ]{
        let value=((new>>shift)&0xff) as u8;
        if ((old>>shift)&0xff) as u8==value{continue}
        let (n,bytes)=next_guest_descriptor_at(m,stack,entry,state,6,4,progress);counts.push(n);
        verify_header(&bytes,true,1,address,1);
        assert_eq!(bytes[4],value);
        let (w,r)=f1_shift(m,stack,6,4,c);counts.extend([w,r]);
        entry=callback;
    }
    assert_eq!(c.borrow().model.window().base(),Some(new));entry
}
fn private_sha256(bytes:&[u8])->String{
    // Manual Linux-only research probe dependency; no output file and no
    // transport of original data outside the local hashing subprocess.
    use std::io::Write;
    use std::process::{Command,Stdio};
    let mut p=Command::new("sha256sum").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().expect("local sha256sum");
    p.stdin.take().unwrap().write_all(bytes).unwrap();
    let result=p.wait_with_output().unwrap();assert!(result.status.success());
    let text=String::from_utf8(result.stdout).unwrap();
    let digest=text.split_whitespace().next().unwrap().to_owned();
    assert_eq!(digest.len(),64);digest
}
// Execute the native NVRAM builder, not a fabricated variables string.
// The original allocator is replaced only by a bounded scratch allocation
// of its exact 4096-byte requested capacity; both fill patterns identify
// any untouched aligned padding. No NVRAM strings or identifiers printed.
fn build_native_nvram(m:&mut Machine<'_>,stack:u64,config:u64,buffer:u64,fill:u8)->(u32,u32,u64){
    let fixture=OBJ+0x52000;let builder=fixture+0x11c;
    m.uc.mem_write(fixture,&[0;0x200]).unwrap();
    m.uc.mem_write(buffer,&vec![fill;4096]).unwrap();
    m.uc.mem_write(buffer,&[0]).unwrap();
    m.uc.mem_write(buffer+4096,&[0x3c;64]).unwrap();
    write_u32(m,builder,4096);write_u32(m,builder+4,buffer as u32);write_u32(m,builder+8,1);
    write_u32(m,stack+0x40,builder as u32);write_u32(m,stack+0x34,320);
    for (reg,value) in [(RegisterARM::R4,fixture),(RegisterARM::R5,config),
        (RegisterARM::R7,0),(RegisterARM::SP,stack)] {m.uc.reg_write(reg,value).unwrap();}
    // Earlier isolated metadata/speed snippets may have marked stops in
    // this now-complete builder range. Remove only those explicit stops.
    for address in [0x8042_af26,0x8042_af3a]{m.st.borrow_mut().hle_stops.remove(&address);}
    clear_bounded_stop(m);
    let initial=m.st.borrow().icount;
    m.hle_stop(0x8042_af56,"native_nvram_before_OS_callback");
    let reason=m.run_fast(0x8042_ae91,initial+2_000_000,|_|true);
    if reason!="HLE stop at native_nvram_before_OS_callback" {
        panic!("NVRAM bounded builder stop={} PC={:#x} LR={:#x} len={}",reason,
            m.uc.reg_read(RegisterARM::PC).unwrap(),m.uc.reg_read(RegisterARM::LR).unwrap(),read_u32(m,builder+8));
    }
    let instructions=m.st.borrow().icount-initial;
    let len=read_u32(m,builder+8);assert!((2..=4096).contains(&len));
    assert_eq!(read_u32(m,builder+4),buffer as u32);
    assert!(m.uc.mem_read_as_vec(buffer+4096,64).unwrap()==[0x3c;64],"native builder exceeded original 4096-byte allocation");
    let bytes=m.uc.mem_read_as_vec(buffer,len as usize).unwrap();
    assert!(bytes[len as usize-2..]==[0,0],"native NVRAM terminator missing");
    let rounded=(len+3)&!3;
    assert!(rounded<=4096);
    // Actual original pointer and aligned length copy, using same builder
    // layout at caller+0x11c and caller+0x100.
    write_u32(m,stack+0x4c,(fixture+0x100) as u32);
    m.uc.reg_write(RegisterARM::R6,fixture+0x80).unwrap();
    m.st.borrow_mut().hle_stops.remove(&0x8042_af7e);
    let n=run_bounded(m,0x8042_af7e,0x8042_af90,"native_NVRAM_metadata");
    assert_eq!(read_u32(m,fixture+0x80+0x38),buffer as u32);
    assert_eq!(read_u32(m,fixture+0x80+0x3c),rounded);
    (len,rounded,instructions+n)
}
fn native_nvram_builder_control(m:&mut Machine<'_>,stack:u64,config:u64)->(u64,u32,u32,u64){
    let a=OBJ+0x54000;let b=OBJ+0x56000;
    let (len,rounded,n1)=build_native_nvram(m,stack,config,a,0);
    let (len_b,rounded_b,n2)=build_native_nvram(m,stack,config,b,0xa5);
    assert_eq!((len,rounded),(len_b,rounded_b));
    let source_a=m.uc.mem_read_as_vec(a,rounded as usize).unwrap();
    let source_b=m.uc.mem_read_as_vec(b,rounded as usize).unwrap();
    assert!(source_a[..len as usize]==source_b[..len as usize],"native variables depend on scratch contents");
    assert_eq!(private_sha256(&source_a[..len as usize]),private_sha256(&source_b[..len as usize]));
    let pad_different=source_a[len as usize..].iter().zip(&source_b[len as usize..]).filter(|(a,b)|a!=b).count();
    // No raw vars, MAC, or digest published. The exact logical strings
    // are proven by local equality+hash only, padding separately masked.
    println!("native_nvram_builder length={} rounded={} fill_dependent_padding_bytes={} terminated=true exact_logical_hash_match=true native_insns={}",len,rounded,pad_different,n1+n2);
    (a,len,rounded,n1+n2)
}
fn native_nvram_builder_only(fw:&[u8],ppm:&[u8]){
    let (mut m,stack,_)=machine(fw,ppm);
    let (a,len,rounded,_)=native_nvram_builder_control(&mut m,stack,0x80b3_09b0);
    let first=m.uc.mem_read_as_vec(a,len as usize).unwrap();
    let (b,len2,rounded2,_)=native_nvram_builder_control(&mut m,stack,0x80b6_b10c);
    assert_eq!((len,rounded),(len2,rounded2));
    assert!(first==m.uc.mem_read_as_vec(b,len2 as usize).unwrap(),"owner configs logical NVRAM differs");
    println!("both_owner_IDB_native_nvram_builders=true equal_logical_output=true no_device_or_network");
}
fn native_nvram_and_token(m:&mut Machine<'_>,stack:u64,c:&Rc<RefCell<ModeledF1Control>>,
    caller:u64,blk:u64,ctx:u64,progress:u64,source:u64,rounded:u32,counts:&mut Vec<u64>)->(u64,u32,u32){
    let size=read_u32(m,ctx+8);assert_eq!(size,0x48000);
    assert_eq!(rounded&3,0);assert!(rounded<=4096);
    let start=size-rounded-4;assert_eq!(read_u32(m,OBJ+0xf00),start);
    assert!(start>=read_u32(m,ctx+0x30));
    assert_eq!(start+rounded+4,size);
    assert_eq!(read_u32(m,ctx+0x38),source as u32);
    assert_eq!(read_u32(m,ctx+0x3c),rounded);
    m.st.borrow_mut().hle_stops.remove(&0x8042_99be);
    let mut entry=0x8042_99be;let mut transferred=0u32;let mut blocks=0;
    while transferred<rounded {
        let address=start+transferred;
        entry=native_ram_window_at(m,stack,c,entry,address,counts,progress);
        let chunk=(rounded-transferred).min(64).min(0x8000-(address&0x7fff));
        let (n,bytes)=next_guest_descriptor_at(m,stack,entry,7,(chunk+4) as u64,4,progress);counts.push(n);
        verify_header(&bytes,true,1,0x8000+(address&0x7fff),chunk as u16);
        let expected=m.uc.mem_read_as_vec(source+transferred as u64,chunk as usize).unwrap();
        assert!(&bytes[4..]==expected.as_slice(),"native generated variables payload mismatch");
        let (w,r)=f1_shift(m,stack,(chunk+4) as usize,4,c);counts.extend([w,r]);
        assert_eq!(read_u32(m,RX)&4,0);
        entry=0x8042_9298;transferred+=chunk;blocks+=1;
    }
    entry=native_ram_window_at(m,stack,c,entry,0x1801_1000,counts,progress);
    m.uc.reg_write(RegisterARM::R4,caller).unwrap();m.uc.reg_write(RegisterARM::SP,stack).unwrap();
    counts.push(run_bounded(m,entry,0x8042_9bc0,"native_variables_complete_token_setup"));
    assert_eq!(read_u32(m,OBJ+0x700+0x30),0x45);
    assert_eq!(read_u32(m,progress),rounded);
    // Until here the detached scratch layout used its separate progress
    // object. Token setter's original caller+0x14c direct pointer must
    // alias original progress+0xc, so relocate only this scratch context
    // into its exact native caller+0x140 layout before the token producer.
    let native_progress=caller+0x140;
    let saved=m.uc.mem_read_as_vec(progress,64).unwrap();m.uc.mem_write(native_progress,&saved).unwrap();
    write_u32(m,stack+0x24,native_progress as u32);
    let words=rounded/4;assert!(words<=0xffff);
    let token=((!words&0xffff)<<16)|words;
    assert_eq!((token>>16)^(token&0xffff),0xffff);
    m.st.borrow_mut().hle_stops.remove(&0x8042_9bc0);
    entry=native_ram_window_at(m,stack,c,0x8042_9bc0,size-4,counts,native_progress);
    assert_eq!(read_u32(m,native_progress+0xc),token);
    assert_eq!(read_u32(m,blk+8),size-4);
    assert_eq!(read_u32(m,blk+0xc),4);
    assert_eq!(read_u32(m,blk+0x10),(native_progress+0xc) as u32);
    let (n,bytes)=next_guest_descriptor_at(m,stack,entry,7,8,4,native_progress);counts.push(n);
    verify_write32(&bytes,0xfffc,token);
    let (w,r)=f1_shift(m,stack,8,4,c);counts.extend([w,r]);
    entry=native_ram_window_at(m,stack,c,0x8042_9298,0x1801_1000,counts,native_progress);
    m.uc.reg_write(RegisterARM::R4,caller).unwrap();m.uc.reg_write(RegisterARM::SP,stack).unwrap();
    counts.push(run_bounded(m,entry,0x8042_9bf2,"native_token_complete_state47"));
    assert_eq!(read_u32(m,OBJ+0x700+0x30),0x47);
    // Actual next provider completion/acceptance, stop BEFORE the OS
    // callback at state47. ARM is still held reset by candidate model.
    m.st.borrow_mut().hle_stops.remove(&0x8042_9bf2);
    counts.push(run_bounded(m,0x8042_9bf2,0x8042_9bfe,"native_before_OS_callback_and_ARM_release"));
    assert_eq!(m.uc.reg_read(RegisterARM::R0).unwrap(),0);
    assert!(c.borrow().model.core_evidence().reset_asserted);
    assert!(!c.borrow().model.clock().availability().unwrap().ht);
    println!("native_generated_variables_and_token_written=true variables_bytes={} blocks={} token_offset={:#x} native_state47=true stopped_before_OS_callback_and_ARM_release",rounded,blocks,size-4);
    // Separate post-callback CONSTRUCTOR control: do not execute the
    // original OS callback or assert success. Window latch writes alone
    // are modeled; ARM release and CSR descriptors are never shifted.
    let entry=native_ram_window_at(m,stack,c,0x8042_9c06,0x1800_2000,counts,native_progress);
    let (n,bytes)=next_guest_descriptor_at(m,stack,entry,0x51,8,4,native_progress);counts.push(n);
    verify_write32(&bytes,0xaf98,0x30000);
    let before=c.borrow().model.counters().words;
    let (n,bytes)=next_guest_descriptor_at(m,stack,0x8042_9c36,0x53,8,4,native_progress);counts.push(n);
    verify_write32(&bytes,0xaf98,0x10000);
    let (n,bytes)=next_guest_descriptor_at(m,stack,0x8042_9c54,0x55,20,6,native_progress);counts.push(n);
    verify_header(&bytes,false,1,0x1000e,1);
    assert_eq!(c.borrow().model.counters().words,before);
    assert!(c.borrow().model.core_evidence().reset_asserted);
    assert!(!c.borrow().model.clock().availability().unwrap().ht);
    println!("native_post_callback_release_constructors=0x30000,0x10000 next_F1_CSR_read_proven=true descriptor_only_no_ARM_release_or_OS_callback");
    (native_progress,start,token)
}
fn native_read_range(m:&mut Machine<'_>,stack:u64,c:&Rc<RefCell<ModeledF1Control>>,
    caller:u64,blk:u64,progress:u64,dest:u64,start:u32,total:u32,counts:&mut Vec<u64>)->usize{
    write_u32(m,blk+8,start);write_u32(m,blk+0xc,total);
    write_u32(m,blk+0x10,dest as u32);write_u32(m,blk+0x14,0x44);
    m.uc.mem_write(dest,&vec![0xa5;total as usize]).unwrap();
    let mut entry=0x8042_92ea;let mut done=0;let mut blocks=0;
    while done<total {
        let address=start+done;
        entry=native_ram_window_at(m,stack,c,entry,address,counts,progress);
        let chunk=(total-done).min(64).min(0x8000-(address&0x7fff));
        let (n,bytes)=next_guest_descriptor_at(m,stack,entry,0xb,20,chunk+4,progress);counts.push(n);
        verify_header(&bytes,false,1,0x8000+(address&0x7fff),chunk as u16);
        let (w,r)=f1_shift(m,stack,20,(chunk+4) as usize,c);counts.extend([w,r]);
        assert_eq!(read_u32(m,RX+chunk as u64)&2,0);
        entry=0x8042_9362;done+=chunk;blocks+=1;
    }
    m.uc.reg_write(RegisterARM::R4,caller).unwrap();m.uc.reg_write(RegisterARM::SP,stack).unwrap();
    counts.push(run_bounded(m,entry,0x8042_938c,"native_read_completion_before_next_stage"));
    assert_eq!(read_u32(m,progress),total);blocks
}
// Independent code-only state38 fixture after the bounded callback boundary.
// Exact owner metadata, native constants and original transport are used;
// no OS callback is synthesized, no NVRAM substituted, no ARM execution.
fn owner_ram_first_blocks(m:&mut Machine<'_>,stack:u64,c:&Rc<RefCell<ModeledF1Control>>,
    package:PackageHypothesis)->Vec<u64>{
    let (config,source,len)=match package {
        PackageHypothesis::Package289=>(0x80b3_09b0u64,0x80b3_0af8u64,239108u32),
        PackageHypothesis::Package182=>(0x80b6_b10cu64,0x80b6_b254u64,197106u32),
        _=>unreachable!(),
    }; // Test both archive containers; package pairing is NOT a hardware rule.
    let ctx=OBJ+0xe00;let blk=OBJ+0xd00;let mut progress=OBJ+0xc00;
    let caller=OBJ+0x600;let readback=OBJ+0x1200;
    let mut counts=Vec::new();
    // Actual owner config flag extraction, and owner code pointer/length
    // conversion snippets, independent of the absent provider's NVRAM pointer.
    m.uc.reg_write(RegisterARM::R4,ctx-0x80).unwrap();
    m.uc.reg_write(RegisterARM::R5,config).unwrap();
    m.uc.reg_write(RegisterARM::SP,stack).unwrap();
    counts.push(run_bounded(m,0x8042_af1a,0x8042_af26,"owner_readback_flag"));
    assert_eq!(read_u32(m,ctx+0x28),0); // both containers disable automatic verify
    write_u32(m,stack+0x3c,source as u32);write_u32(m,stack+0x38,len);
    m.uc.reg_write(RegisterARM::R6,ctx).unwrap();
    counts.push(run_bounded(m,0x8042_af6e,0x8042_af7e,"owner_code_descriptor"));
    assert_eq!(read_u32(m,ctx+0x2c),source as u32);
    assert_eq!(read_u32(m,ctx+0x30),(len+3)&!3);
    assert_eq!(read_u32(m,ctx+8),0x48000); // established by prior actual chip ID branch
    let nvram=std::env::var_os("RM614_MODELED_NVRAM_ONLY").is_some();
    let vars=if nvram {
        let (a,logical,rounded,n)=native_nvram_builder_control(m,stack,config);counts.push(n);
        let selected=if package==PackageHypothesis::Package289{a}else{OBJ+0x56000};
        // Choose alternate scratch-fill hypotheses for both owner controls;
        // one rounded byte differs, exact logical bytes do not. No physical
        // padding value asserted. Copy via original pointer/length parser.
        let builder=OBJ+0x52000+0x11c;
        write_u32(m,builder+4,selected as u32);
        m.uc.reg_write(RegisterARM::R6,ctx).unwrap();
        counts.push(run_bounded(m,0x8042_af7e,0x8042_af90,"owner_actual_generated_NVRAM_pointer"));
        assert_eq!(read_u32(m,ctx+0x38),selected as u32);
        assert_eq!(read_u32(m,ctx+0x3c),rounded);
        Some((selected,logical,rounded))
    } else {
        write_u32(m,ctx+0x3c,0); // explicit code-only initial fixture
        None
    };
    // Restore original state-machine scratch pointers after native builder's
    // separate local call-frame layout. No OS callback run.
    write_u32(m,stack+0x1c,blk as u32);write_u32(m,stack+0x20,(OBJ+0x700) as u32);
    write_u32(m,stack+0x24,progress as u32);write_u32(m,stack+0x28,ctx as u32);
    write_u32(m,stack+0x2c,(OBJ+0xf00) as u32);

    // Actual caller constructor: 64-byte F1 chunk cap.
    m.uc.reg_write(RegisterARM::R1,ctx-0x6c).unwrap();
    counts.push(run_bounded(m,0x8042_8408,0x8042_8412,"native_F1_chunk_cap"));
    assert_eq!(read_u32(m,ctx+0x10),64);
    // Actual SPI provider slot78 returns zero: non-optimized generic path.
    let spi_vtable=read_u32(m,OBJ);
    assert_eq!(read_u32(m,spi_vtable as u64+0x78),0x802c_146f);
    counts.push(run_bounded(m,0x802c_146e,0x802c_1470,"native_SPI_no_optimized_chunk"));
    let cap=m.uc.reg_read(RegisterARM::R0).unwrap();assert_eq!(cap,0);
    write_u32(m,progress+0x38,cap as u32);

    for (entry,state,address,value) in [
        (0x8042_9896,0x3c,0xbf98,0x30001),
        (0x8042_993a,0x3d,0xbf9c,0),
        (0x8042_9958,0x3e,0xbf90,0),
        (0x8042_9978,0x41,0xbf98,0x30000),
    ] {
        let (n,bytes)=next_guest_descriptor(m,stack,entry,state,8,4);counts.push(n);
        verify_write32(&bytes,address,value);
        let (w,r)=f1_shift(m,stack,8,4,c);counts.extend([w,r]);
    }
    let core=c.borrow().model.core_evidence();
    assert!(core.reset_asserted&&core.socram_clock_enabled&&core.socram_released);
    assert!(!core.socram_reset_asserted);
    assert_eq!((core.socram_serror_clear_requests,core.socram_initiator_clear_requests),(1,1));
    // Native code-stage descriptor setup enters generic write, and changes
    // only the high window latch from0x18 to0. The owner-origin pointer is
    // carried by original guest code; no firmware bytes printed.
    let (n,bytes)=next_guest_descriptor(m,stack,0x8042_999a,4,6,4);counts.push(n);
    assert_eq!(&bytes[..5],&[1,0x60,0,0xd8,0]);
    assert_eq!(read_u32(m,blk+8),0);
    assert_eq!(read_u32(m,blk+0xc),(len+3)&!3);
    assert_eq!(read_u32(m,blk+0x10),source as u32);
    let (w,r)=f1_shift(m,stack,6,4,c);counts.extend([w,r]);
    assert_eq!(c.borrow().model.window().base(),Some(0));
    let full=std::env::var_os("RM614_MODELED_RAM_FULL_ONLY").is_some()||nvram;
    let total=if full{(len+3)&!3}else{128};
    let owner_digest=match package{
        PackageHypothesis::Package289=>"d4ec53a01c30c6894a80b94afbbf367172e8885a23a0446a8a4189a3e63b7f01",
        PackageHypothesis::Package182=>"147e57403c51591d9183c15d853f08f48e1448ff93d40dd367ff8f9790296966",
        _=>unreachable!(),
    };
    let mut entry=0x8042_91d2;let mut offset=0u32;let mut write_blocks=0;
    while offset<total {
        entry=native_ram_window(m,stack,c,entry,offset,&mut counts);
        let chunk=(total-offset).min(64);
        let (n,bytes)=next_guest_descriptor(m,stack,entry,7,(chunk+4) as u64,4);counts.push(n);
        verify_header(&bytes,true,1,0x8000+(offset&0x7fff),chunk as u16);
        let expected=m.uc.mem_read_as_vec(source+offset as u64,chunk as usize).unwrap();
        assert!(&bytes[4..]==expected.as_slice(),"owner code payload mismatch");
        let (w,r)=f1_shift(m,stack,(chunk+4) as usize,4,c);counts.extend([w,r]);
        assert_eq!(read_u32(m,RX)&4,0);
        entry=0x8042_9298;offset+=chunk;write_blocks+=1;
    }
    if full {
        // Native generic block completion restores backplane mapping to
        // 0x18011000 (literal at 0x80429554), then resumes state43.
        // Replay exactly the emitted window latch writes, stopping before
        // the optional verify/NVRAM stage; no callback invented.
        entry=native_ram_window(m,stack,c,entry,0x1801_1000,&mut counts);
        m.uc.reg_write(RegisterARM::R4,caller).unwrap();
        m.uc.reg_write(RegisterARM::SP,stack).unwrap();
        counts.push(run_bounded(m,entry,0x8042_99be,"full_native_code_only_state43"));
        assert_eq!(read_u32(m,OBJ+0x700+0x30),0x43);
    } else {
        let (n,bytes)=next_guest_descriptor(m,stack,entry,7,68,4);counts.push(n);
        verify_header(&bytes,true,1,0x8080,64); // third block NOT transferred
    }
    assert_eq!(read_u32(m,progress),total);
    assert_eq!(c.borrow().model.counters().ram_write_bytes,total as usize);
    assert_eq!(write_blocks,(total+63)/64);
    let vars_state=vars.map(|(source,logical,rounded)|{
        let (native_progress,start,token)=native_nvram_and_token(m,stack,c,caller,blk,ctx,progress,source,rounded,&mut counts);
        progress=native_progress;
        assert_eq!(c.borrow().model.counters().ram_write_bytes,(total+rounded+4) as usize);
        (source,logical,rounded,start,token)
    });

    // Separate explicit generic readback check: the native configured
    // owner path does not request the optional full verification.
    let read_blocks=native_read_range(m,stack,c,caller,blk,progress,readback,0,total,&mut counts);
    let original=m.uc.mem_read_as_vec(source,total as usize).unwrap();
    let recovered=m.uc.mem_read_as_vec(readback,total as usize).unwrap();
    assert!(original==recovered,"native owner code readback differs");
    assert_eq!(c.borrow().model.counters().ram_read_bytes,total as usize);
    assert_eq!(read_blocks,write_blocks as usize);
    assert!(c.borrow().model.core_evidence().reset_asserted);
    assert!(!c.borrow().model.clock().availability().unwrap().ht);
    if full {
        assert_eq!(private_sha256(&original[..len as usize]),owner_digest);
        let recovered_digest=private_sha256(&recovered[..len as usize]);
        assert_eq!(recovered_digest,owner_digest);
        let padded_digest=private_sha256(&recovered);
        assert_eq!(padded_digest,private_sha256(&original));
        println!("candidate_full_code_only_native owner_length={} rounded_length={} blocks={} final_chunk={} native_state43=true SHA256_owner_readback={} SHA256_rounded_readback={} model_ARM_reset=true HT_unavailable=true code_only_hash",len,total,write_blocks,(total-1)%64+1,recovered_digest,padded_digest);
        if let Some((vars_ptr,logical,rounded,start,token))=vars_state {
            let vars_dest=OBJ+0x58000;
            let blocks=native_read_range(m,stack,c,caller,blk,progress,vars_dest,start,rounded+4,&mut counts);
            let expected=m.uc.mem_read_as_vec(vars_ptr,rounded as usize).unwrap();
            let received=m.uc.mem_read_as_vec(vars_dest,rounded as usize).unwrap();
            assert!(expected==received,"generated variables readback differs");
            assert_eq!(private_sha256(&expected[..logical as usize]),private_sha256(&received[..logical as usize]));
            assert_eq!(read_u32(m,vars_dest+rounded as u64),token);
            assert_eq!(c.borrow().model.counters().ram_read_bytes,(total+rounded+4) as usize);
            println!("native_variables_token_readback=true logical_bytes={} rounded_bytes={} tail_blocks={} local_hash_match=true token_match=true ARM_still_reset=true",logical,rounded,blocks);
        }
        // Model power-cycle loses code and cannot generate RX while unpowered.
        let mut target=c.borrow_mut();target.model.power_changed(false);
        assert_eq!(target.model.shift_word(0),None);target.model.power_changed(true);
        assert_eq!(target.model.counters().ram_write_bytes,0);
        assert_eq!(target.model.counters().ram_read_bytes,0);
        assert!(!target.model.core_evidence().socram_released);
        println!("candidate_power_cycle_discards_code_state=true no_ARM_execution no_WLAN");
    }else{
        println!("candidate_code_only_native_blocks owner_length={} rounded_length={} F1_cap=64 written_bytes=128 readback_bytes=128 native_compare_equal=true original_owner_verify_flag=0; NVRAM_not_loaded ARM_not_executed no_full_download",len,(len+3)&!3);
    }
    counts
}
fn owner_ram_controls(fw:&[u8],ppm:&[u8]){
    let normal=ClockProfile::default_reference(AvailabilityOrder::AlpBit6HtBit7,
        Oscillator::DocumentedDefault8ms,Pll::NeverLocks);
    for (package,mode,policy) in [
        (PackageHypothesis::Package289,ControlReadback::RetainedWrittenWake,UndefinedSamplePolicy::Fixed(0)),
        (PackageHypothesis::Package182,ControlReadback::ClearedWakeForControl,UndefinedSamplePolicy::Fixed(0xffbf)),
    ]{
        conditional_guest_prefix(fw,ppm,policy,InitialTiming::Retained16BitDelay16,
            Some((normal,10_000,package,BackplaneScope::CoreResetAndF0ControlRam(mode))));
    }
}
fn owner_speed_controls(fw:&[u8],ppm:&[u8]){
    let normal=ClockProfile::default_reference(AvailabilityOrder::AlpBit6HtBit7,
        Oscillator::DocumentedDefault8ms,Pll::NeverLocks);
    let mut results=Vec::new();
    // Both owner configurations agree; test alternate readback semantics,
    // not inferred hardware values. Unknown reserved/wake tests stop
    // before the next write; explicit logical write trials choose reserved0.
    for mode in [ControlReadback::MaskedWakeReserved,ControlReadback::RetainedWrittenWake,ControlReadback::ClearedWakeForControl]{
        let policies=if mode==ControlReadback::MaskedWakeReserved{
            [UndefinedSamplePolicy::Fixed(0),UndefinedSamplePolicy::Fixed(0xffff)]
        }else{
            [UndefinedSamplePolicy::Fixed(0),UndefinedSamplePolicy::Fixed(0xffbf)]
        };
        for (i,policy) in policies.into_iter().enumerate(){
            let package=if i==0{PackageHypothesis::Package289}else{PackageHypothesis::Package182};
            results.push(conditional_guest_prefix(fw,ppm,policy,InitialTiming::Retained16BitDelay16,
                Some((normal,10_000,package,BackplaneScope::CoreResetAndF0Control(mode)))));
        }
    }
    assert_eq!(results.len(),6);
    println!("owner_speed_F0_controls=6 actual_both_IDB_scales=true bounded_initialization_callback=4 unknown_readback_stop=2; no_PMU_lock_or_device_firmware_execution");
}
fn modeled_core_controls(fw:&[u8],ppm:&[u8]){
    let normal=ClockProfile::default_reference(AvailabilityOrder::AlpBit6HtBit7,
        Oscillator::DocumentedDefault8ms,Pll::NeverLocks);
    let mut all=Vec::new();
    for package in [PackageHypothesis::Package289,PackageHypothesis::Package182]{
        for policy in [UndefinedSamplePolicy::Fixed(0),UndefinedSamplePolicy::Fixed(0xffff)]{
            all.push(conditional_guest_prefix(fw,ppm,policy,InitialTiming::Retained16BitDelay16,
                Some((normal,10_000,package,BackplaneScope::CoreResetAndSymbolicChipControl))));
        }
    }
    // Package branch and helper flag's pure conditional may cost different
    // instruction counts; exact each emitted command and end state tested.
    assert_eq!(all.len(),4);
    println!("modeled_native_core_cases=4 counts={:?}; no_executed_device_firmware_no_network",all);
}

fn modeled_f1_controls(fw:&[u8],ppm:&[u8],policies:[UndefinedSamplePolicy;4]){
    let normal=ClockProfile::default_reference(AvailabilityOrder::AlpBit6HtBit7,
        Oscillator::DocumentedDefault8ms,Pll::NeverLocks);
    let mut positive=Vec::new();
    for (i,policy) in policies.into_iter().enumerate(){
        let timing=if i%2==0 {InitialTiming::ResetF0NoDelay}else{InitialTiming::Retained16BitDelay16};
        positive.push(conditional_guest_prefix(fw,ppm,policy,timing,Some((normal,10_000,PackageHypothesis::Unknown,BackplaneScope::IdOnly))));
    }
    assert!(positive.iter().all(|p|p==&positive[0]));
    let reverse=ClockProfile::default_reference(AvailabilityOrder::Rev8AlpBit7HtBit6,
        Oscillator::DocumentedDefault8ms,Pll::NeverLocks);
    let fail=ClockProfile::default_reference(AvailabilityOrder::AlpBit6HtBit7,
        Oscillator::NeverStarts,Pll::NeverLocks);
    let negatives=[(reverse,10_000),(fail,10_000),(normal,8_000)];
    for (profile,elapsed) in negatives {
        conditional_guest_prefix(fw,ppm,UndefinedSamplePolicy::Fixed(0xffff),
            InitialTiming::Retained16BitDelay16,Some((profile,elapsed,PackageHypothesis::Unknown,BackplaneScope::IdOnly)));
    }
    for package in [PackageHypothesis::Package289,PackageHypothesis::Package182]{
        let mut variant=Vec::new();
        for policy in [UndefinedSamplePolicy::Fixed(0),UndefinedSamplePolicy::Fixed(0xffff)]{
            variant.push(conditional_guest_prefix(fw,ppm,policy,InitialTiming::Retained16BitDelay16,
                Some((normal,10_000,package,BackplaneScope::IdOnly))));
        }
        assert_eq!(variant[0],variant[1]);
    }
    println!("modeled_F1_native_controls_unknown_package=4_explicit_package=4_negative=3 same_unknown_counts={:?}; explicit_candidate_only_no_physical_identity_revision_or_WLAN",positive[0]);
}

fn main() {
    let args:Vec<_>=std::env::args_os().skip(1).collect();
    assert_eq!(args.len(),4,"use existing exact-owner-archive runner");
    assert_eq!(args[3],"fixed");
    let fw=fs::read(&args[0]).expect("owner MCUSW");
    let ppm=fs::read(&args[1]).expect("owner PPM");
    let policies=[
        UndefinedSamplePolicy::Fixed(0),
        UndefinedSamplePolicy::Fixed(0xffff),
        UndefinedSamplePolicy::Alternating(0xaa55,0x55aa),
        UndefinedSamplePolicy::Alternating(0x0004,0xfffb),
    ];
    // Select the expanded manual control alone to keep exact-owner-archive
    // runner bounded. Previous controls remain the normal default probe.
    if std::env::var_os("RM614_NATIVE_NVBUILDER_ONLY").is_some(){native_nvram_builder_only(&fw,&ppm);return;}
    if std::env::var_os("RM614_MODELED_RAM_ONLY").is_some()||std::env::var_os("RM614_MODELED_RAM_FULL_ONLY").is_some()||std::env::var_os("RM614_MODELED_NVRAM_ONLY").is_some(){owner_ram_controls(&fw,&ppm);return;}
    if std::env::var_os("RM614_OWNER_SPEED_ONLY").is_some(){
        owner_speed_controls(&fw,&ppm);return;
    }
    if std::env::var_os("RM614_MODELED_CORE_ONLY").is_some(){
        modeled_core_controls(&fw,&ppm);return;
    }
    if std::env::var_os("RM614_MODELED_F1_ONLY").is_some(){
        modeled_f1_controls(&fw,&ppm,policies);return;
    }
    if std::env::var_os("RM614_CONDITIONAL_ONLY").is_some() {
        conditional_controls(&fw,&ppm,policies);
        return;
    }
    let (a,init1a,stopa)=actual_descriptor_path(&fw,&ppm,0xa5);
    let (b,init1b,stopb)=actual_descriptor_path(&fw,&ppm,0x5a);
    assert_eq!((init1a,stopa),(init1b,stopb));
    // Only report the number of scratch bytes left unchanged by constructors,
    // never publish unrelated firmware data. These buffers contain test fills.
    let padding_left_untouched=(4..20).filter(|&i|a[i]==0xa5 && b[i]==0x5a).count();
    let (cmd,read,stop)=documented_read_control(&fw,&ppm);
    let (provider1,_)=provider_route(&fw,&ppm,true);
    let (provider2,provider_read)=provider_route(&fw,&ppm,false);
    let first_a=parser_control(&fw,&ppm,0xfeed_bead,0x1234_5678,false);
    let first_b=parser_control(&fw,&ppm,0x1122_3344,0xaabb_ccdd,false);
    let later_a=parser_control(&fw,&ppm,0xfeed_bead,0x1234_5678,true);
    let later_b=parser_control(&fw,&ppm,0x1122_3344,0xaabb_ccdd,true);
    assert_eq!(first_a,first_b);
    assert_eq!(later_a,later_b);
    let (later_write,later_read,later_status)=later_configured_read_control(&fw,&ppm);
    let variants=[
        (0,0,0),
        (u32::MAX,u32::MAX,4),
        (0xfeed_bead,4,u32::MAX&!4),
        (0xaaaa_5555,0x5555_aaaa,0xaaaa_5554),
    ];
    let mut early_counts=Vec::new();
    for (value,status,next) in variants {
        early_counts.push(early_completion_control(&fw,&ppm,value,status,next));
    }
    assert!(early_counts.iter().all(|x|x.0==early_counts[0].0));
    let mut counts=Vec::new();
    for policy in policies {counts.push(unresolved_early_host_control(&fw,&ppm,policy));}
    assert!(counts.iter().all(|x|*x==counts[0]));
    println!("bounded_unresolved_host_sample_controls={} actual_TX20_write_insns={} actual_RX8_read_insns={} same_next_command_dispatch_insns={} all_14_samples_test_only=true stopped_before_wake_command=true; physical_extended_clock_behavior=not_established",counts.len(),counts[0].0,counts[0].1,counts[0].2);
    println!("early_completion_control_cases={} same_next_INIT3_command=true dispatch_insns={} first_new_status_bit2_controls_return=true; scratch_only_not_bus",early_counts.len(),early_counts[0].0);
    println!("later_configured_control_TX20_write_insns={later_write} RX4_read_insns={later_read} logical_FEEDBEAD_stored=true RX4_status_stop_insns={later_status}; actual_configuration_replay=not_established");
    println!("candidate_provider_dispatch_init1={provider1} init2={provider2} remaining_read_dispatch={provider_read} manual_cs_no_intervening_deassert=true scratch_parser_early_both={first_a} later_compare_both={later_a} earlier_value_discarded=true later_value_compared=true; full_OS_provider_state=not_established");
    println!("actual_INIT1_write_insns={init1a} descriptor_TX20_RX8_untouched_padding={padding_left_untouched}/16 normal_candidate_stops_at_unknown_status_during_write_insns={stopa} documented_control_cmd_insns={cmd} actual_read_helper_insns={read} documented_test_value_recovered=true unsupported_status_stop_insns={stop}; complete_guest_INIT2=not_established");
}
