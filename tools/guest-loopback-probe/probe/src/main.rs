mod ifnet_inspection;
mod fs;
mod packet_inspection;
use std::{cell::RefCell,collections::BTreeMap,io::{self,BufRead,Write},rc::Rc,process::Command,time::{Duration,Instant}};
use c3emu::{boot::{setup,BootOptions},machine::{parse_mmio_model,DEFAULT_MMIO_MODEL,Machine},storage::{MemDisks,Backend,DEFAULT_DEV_SECTORS,SECTOR},keypad,soc};
fn get(z:&str,n:&str)->Vec<u8> {let p=Command::new("unzip").args(["-p",z,&format!("RM-614/{n}")]).output().unwrap();assert!(p.status.success()&&!p.stdout.is_empty());p.stdout}
fn elapsed(m:&Machine)->u32 {soc::now(&m.st.borrow())}
fn sig(b:&[u8])->u64 {b.iter().fold(14695981039346656037u64,|v,&x|(v^(x as u64)).wrapping_mul(1099511628211))}
fn focus(gram:&[u8])->String {
 let mut cells=[0u32;12];
 for y in 25..207 { for x in 7..296 {let j=(y*320+x)*3;let r=gram[j]as u16;let g=gram[j+1]as u16;let b=gram[j+2]as u16;
  let row=((y-25)*3/182).min(2);let col=((x-7)*4/289).min(3);if g>95 && g>r+32 && g>b+45{cells[row*4+col]+=1;}
 }}
 cells.iter().enumerate().max_by_key(|(_,v)|**v).map(|(i,v)| if *v>1200{format!("r{}c{}:{}",i/4+1,i%4+1,v)} else{"none".to_string()}).unwrap()
}
fn install_observers(m:&mut Machine){
 // observers do not consume or replace guest operations.
 m.iolog(0x088ce080,0x40).unwrap();
 for (tag,pc) in [("lisr",0x807c1c6c),("hisr",0x80723bcc),("edge_callback",0x80723bf6)]{
  m.hle_fn(pc,tag,Box::new(move |u,s|{
   let r=|x|u.reg_read(x).unwrap();
   let tick=(u.icount/c3emu::layout::TIMER_INSNS_PER_TICK + s.soc.clock_skip)as u32;
   println!("GUEST tick={tick} ic={} tag={tag} r0={:x} r1={:x} callback={:08x} lr={:08x}",u.icount,r(c3emu::uc::RegisterARM::R0),r(c3emu::uc::RegisterARM::R1),r(c3emu::uc::RegisterARM::R2),r(c3emu::uc::RegisterARM::LR));None}));
 }
}
fn mbuf_header(u:&c3emu::uc::Uc<'_>, mut m:u32)->Option<packet_inspection::TcpMeta> {
    // Observed original gprs_if_output and looutput copy loop use m_next+0,
    // m_data+8, m_len+12, and first mbuf packet header length+0x20.
    // This function reads only bounded header bytes, no data payload emitted.
    fn word(b:&[u8],off:usize)->u32{
        u32::from_le_bytes(b[off..off+4].try_into().unwrap())
    }
    let mut seen=std::collections::BTreeSet::new();
    let mut total_len=0;let mut logical_total=0usize;let mut header=Vec::<u8>::with_capacity(120);
    while m!=0 {
        if seen.len()>=16 || !seen.insert(m) || m&3!=0 {return None}
        let mut h=[0u8;0x24];
        if !c3emu::mmu::read_virt(u,m,&mut h){return None}
        if seen.len()==1{
            total_len=usize::try_from(word(&h,0x20)).ok()?;
            if !(40..=65535).contains(&total_len) || word(&h,0x10)&2==0{return None}
        }
        let data=word(&h,8);let seg=usize::try_from(word(&h,12)).ok()?;
        logical_total=logical_total.checked_add(seg)?;
        if logical_total>total_len{return None}
        let amount=seg.min(120-header.len());
        if amount!=0 {
            let l=header.len();header.resize(l+amount,0);
            if !c3emu::mmu::read_virt(u,data,&mut header[l..]){return None}
        }
        m=word(&h,0);
    }
    if total_len!=logical_total{return None}
    packet_inspection::classify_local_tcp(&header,total_len)
}
fn install_net_observers(m:&mut Machine) {
    for (name,pc) in [
      ("nga_socket",0x8067492a),("nga_connect",0x80674874),("nga_recv",0x8067400c),("nga_send",0x80674076),
      ("nga_select",0x806741be),("nga_gethostbyname",0x80673fc6),
      ("lower_socket",0x80670bd4),("lower_connect",0x80670d20),("lower_send",0x806710f0),("lower_recv",0x80671138),
      ("socreate",0x803832ee),("soclose",0x80383ca6),("sosend",0x80384528),("soreceive",0x803851a4),("gprs_if_output",0x802374f6),("gprs_uplink",0x8091dd70),("gprs_pch_send",0x807c7580),("gprs_attach",0x808d0e4c),("gprs_activate",0x808d17f4)
    ] {
       m.hle_fn(pc,name,Box::new(move |_u,s| {
          let count=s.hle_calls.entry(format!("net_{name}")).or_default();*count+=1;
          if *count<=3 { println!("NET_CALL {name} count={count}"); }
          None
       }));
    }
    let allocs=std::rc::Rc::new(std::cell::RefCell::new(std::collections::BTreeMap::<u32,(u8,u32,u32)>::new()));
    let awaiting=std::rc::Rc::new(std::cell::RefCell::new(std::collections::BTreeMap::<u32,Vec<(u32,u32)>>::new()));
    // Instrument the original allocator calls/returns, without creating memory
    // ourselves and without executing any call outside its original guest task.
    for (kind,entry,ret) in [(1u8,0x8037f12c,0x8037f142),(2,0x8037f144,0x8037f15a),(3,0x8037f15c,0x8037f170)]{
        let waits=awaiting.clone();
        m.hle_fn(entry,"net_mbuf_alloc_enter",Box::new(move |u,_s|{
            let sp=u.reg_read(c3emu::uc::RegisterARM::SP).unwrap_or(0)as u32;
            let a=u.reg_read(c3emu::uc::RegisterARM::R0).unwrap_or(0)as u32;
            let b=u.reg_read(c3emu::uc::RegisterARM::R1).unwrap_or(0)as u32;
            let mut w=waits.borrow_mut(); if w.len()<256 {w.entry(sp).or_default().push((a,b));}
            None
        }));
        let waits=awaiting.clone();let store=allocs.clone();
        m.hle_fn(ret,"net_mbuf_alloc_ret",Box::new(move |u,_s|{
            let sp=u.reg_read(c3emu::uc::RegisterARM::SP).unwrap_or(0)as u32+16;
            let p=u.reg_read(c3emu::uc::RegisterARM::R0).unwrap_or(0)as u32;
            let args=waits.borrow_mut().remove(&sp).and_then(|mut x|x.pop());
            if p!=0 {if let Some((a,b))=args {
               let mut m=store.borrow_mut();if m.len()<4096 {m.insert(p,(kind,a,b));}
            }}
            None
        }));
    }
    // Common allocator's successful return. R6 is allocated object, R4
    // pool descriptor, whose +0x4c holds its own allocation size. No calls.
    let pool_allocs=std::rc::Rc::new(std::cell::RefCell::new(std::collections::BTreeMap::<u32,(u32,u32)>::new()));
    let pool_store=pool_allocs.clone();
    m.hle_fn(0x8037e492,"net_common_alloc_ret",Box::new(move |u,_s|{
        let p=u.reg_read(c3emu::uc::RegisterARM::R6).unwrap_or(0)as u32;
        let pool=u.reg_read(c3emu::uc::RegisterARM::R4).unwrap_or(0)as u32;
        let mut b=[0u8;4];
        if p!=0 && c3emu::mmu::read_virt(u,pool.wrapping_add(0x4c),&mut b) {
            let size=u32::from_le_bytes(b);
            if (0x18..=0x100000).contains(&size) {
                let mut map=pool_store.borrow_mut();if map.len()<8192 || map.contains_key(&p){map.insert(p,(pool,size));}
            }
        }
        None
    }));
    let delivered=std::rc::Rc::new(std::cell::RefCell::new(std::collections::BTreeSet::<u32>::new()));
    let consumed=delivered.clone();
    let free_allocs=allocs.clone();let free_consumed=delivered.clone();let free_pool=pool_allocs.clone();
    m.hle_fn(0x8037f328,"net_mbuf_free",Box::new(move |u,_s|{
        let p=u.reg_read(c3emu::uc::RegisterARM::R0).unwrap_or(0)as u32;
        free_allocs.borrow_mut().remove(&p);free_pool.borrow_mut().remove(&p);
        if free_consumed.borrow_mut().remove(&p){println!("LOCAL_TCP original_input_mbuf_freed=true");}
        None
    }));
    let seen=std::rc::Rc::new(std::cell::RefCell::new(std::collections::BTreeSet::<u32>::new()));
    let output_seen=seen.clone(); let output_alloc=allocs.clone();let output_pool=pool_allocs.clone();
    m.hle_fn(0x80237ace,"net_loop_output",Box::new(move |u,_s|{
        ifnet_inspection::loopback_output(u);
        let p=u.reg_read(c3emu::uc::RegisterARM::R1).unwrap_or(0)as u32;
        if let Some(meta)=mbuf_header(u,p){
            if output_seen.borrow().len()<128{output_seen.borrow_mut().insert(p);}
            if let Some((kind,how,typ))=output_alloc.borrow().get(&p){println!("LOCAL_TCP original_allocator_kind={kind} how={how:#x} type={typ:#x}");}
            else {println!("LOCAL_TCP original_allocator_not_tracked");}
            let mut b=[0u8;0x24];
            if c3emu::mmu::read_virt(u,p,&mut b) {
                let wd=|i:usize|u32::from_le_bytes(b[i..i+4].try_into().unwrap());
                let offset=wd(8).checked_sub(p);
                let size=output_pool.borrow().get(&p).map(|(_pool,size)|*size);
                let inline_remaining=size.zip(offset).and_then(|(sz,off)|sz.checked_sub(off));
                println!("LOCAL_TCP allocation_observed={} flags={:#x} segments_first={} inline_offset={offset:?} pool_size={size:?} inline_remaining={inline_remaining:?}",size.is_some(),wd(0x10),wd(12));
            }
            println!("LOCAL_TCP output len={} flags={:02x} dst_test={} src_test={} data={}",
                meta.length,meta.flags,meta.destination_test_port,meta.source_test_port,meta.payload_len);
        }else{println!("LOCAL_TCP output unclassified")}
        None
    }));
    m.hle_fn(0x80237f06,"net_input_dispatch",Box::new(move |u,_s|{
        let p=u.reg_read(c3emu::uc::RegisterARM::R1).unwrap_or(0)as u32;
        let af=u.reg_read(c3emu::uc::RegisterARM::R0).unwrap_or(0);
        if let Some(meta)=mbuf_header(u,p){
            println!("LOCAL_TCP ingress af={af} same_mbuf={} len={} flags={:02x} dst_test={} src_test={} data={}",
                seen.borrow_mut().remove(&p),meta.length,meta.flags,meta.destination_test_port,meta.source_test_port,meta.payload_len);
        }
        None
    }));
    m.hle_fn(0x80237e22,"net_input_consumer",Box::new(move |u,_s|{
        let p=u.reg_read(c3emu::uc::RegisterARM::R0).unwrap_or(0)as u32;
        let handler=u.reg_read(c3emu::uc::RegisterARM::R2).unwrap_or(0);
        if let Some(meta)=mbuf_header(u,p){
            if consumed.borrow().len()<128 {consumed.borrow_mut().insert(p);}
            println!("LOCAL_TCP original_input_consumer handler={handler:#x} len={} flags={:02x} dst_test={} src_test={}",
                meta.length,meta.flags,meta.destination_test_port,meta.source_test_port);
        }
        None
    }));
    m.hle_fn(c3emu::isi::ISI_SEND,"net_gpds_observe",Box::new(|u,_s|{
       let ptr=u.reg_read(c3emu::uc::RegisterARM::R0).unwrap_or(0)as u32;
       let mut header=[0u8;10];
       if c3emu::mmu::read_virt(u,ptr,&mut header)&& matches!(header[3],0x31|0x09|0x0a){
          println!("NET_ISI res={:02x} msg={:02x} same={}",header[3],header[9],header[1]&0xfc==header[2]&0xfc);
       }
       None
    }));
}
fn advance(m:&mut Machine,dt:u32){
 let start=Instant::now();let tick=elapsed(m);
 let mut seen=0; let observed=!m.st.borrow().iolog.is_empty();let mut prev=None;let irqs=m.st.borrow().soc.irqs_taken.get(&5).copied().unwrap_or(0);
 let (ic, cpu, changed,wfi,blocks,dec,schain,slow)={let s=m.st.borrow();(s.icount,s.cpu_time,s.panel.frames_changed,s.soc.wfi_count,m.uc.stat_blocks,m.uc.stat_decodes,m.uc.stat_chained,m.uc.stat_slow)};
 while elapsed(m).wrapping_sub(tick)<dt {
  let lim=m.st.borrow().icount.saturating_add(8192);
  if let Err(e)=m.fast_slice(lim){panic!("{e}")}
  let mut s=m.st.borrow_mut();
  if observed {
   for (ic,entry) in &s.events {
    if entry.starts_with("io ")&&seen<100 {println!("BUS tick={} ic={ic} {entry}",soc::now(&s));seen+=1;}
   }
   if prev!=Some(s.panel.pixels_written){let key=focus(&s.panel.gram); println!("LCD tick={} ic={} panel={} focus={key}",soc::now(&s),s.icount,s.panel.frames_changed);prev=Some(s.panel.pixels_written);}
  }
  s.events.clear();drop(s);
  if start.elapsed()>Duration::from_secs(100){panic!("wall timeout");}
 }
 let t=start.elapsed();let s=m.st.borrow();
 println!("tick={} dt={} icount={} instructions={} wall_ms={} cpu_ms={:.1} changed={} totalchanged={} wfi={} pc={:08x} screen={:016x} blocks={} dec={} chains={} slow={}",
   elapsed(m),elapsed(m)-tick,s.icount,s.icount-ic,t.as_millis(),(s.cpu_time-cpu)*1000.0,s.panel.frames_changed-changed,s.panel.frames_changed,s.soc.wfi_count-wfi,
   m.uc.reg_read(c3emu::uc::RegisterARM::PC).unwrap_or(0),sig(&s.panel.gram),m.uc.stat_blocks-blocks,m.uc.stat_decodes-dec,m.uc.stat_chained-schain,m.uc.stat_slow-slow);if observed {println!("irqs5_delta={} focus={}",s.soc.irqs_taken.get(&5).copied().unwrap_or(0)-irqs,focus(&s.panel.gram));}
}
fn main(){
 let mut args=std::env::args().skip(1);let z=args.next().expect("local archive path");let dir=args.next().expect("private temp folder");
 let fw=get(&z,"rm614__08.71.mcusw");let ppm=get(&z,"rm614__08.71.ppm_mr");let content=get(&z,"rm614__08.71.image_mr_059B810");
 let mut disk=c3emu::content::to_disk(&content,DEFAULT_DEV_SECTORS as u64*SECTOR).unwrap();
 let test_dir=std::env::var("OWN_MIDLET").unwrap();
 for name in ["ClockProbe.jar","ClockProbe.jad"]{
  let data=std::fs::read(std::path::Path::new(&test_dir).join(name)).unwrap();
  fs::write(&mut disk,&format!("/predefjava/predefgames/{name}"),&data).unwrap();
 }
 let disks:MemDisks=Rc::new(RefCell::new(BTreeMap::from([(0,disk)])));
 let mut m=Machine::new(0,parse_mmio_model(DEFAULT_MMIO_MODEL).unwrap()).unwrap();
 let (entry,_)=setup(&mut m,&fw,Some(&ppm),BootOptions{oslog_echo:false,isi:false,storage:Backend::Memory(disks)}).unwrap();
 m.st.borrow_mut().rtc.epoch=c3emu::rtc::epoch_from_unix(1798790400,0);
 keypad::config_trace(&mut m.st.borrow_mut(),true);install_net_observers(&mut m);ifnet_inspection::observe(&mut m);m.fast_start(entry);println!("Ready: <t> ticks; key:<n> <t> gap; snap; end");
 for line in io::stdin().lock().lines(){
 let l=line.unwrap();let v:Vec<_>=l.split_ascii_whitespace().collect();
 if v.is_empty(){continue};if v[0]=="end"{break}
 if v[0]=="observe"{install_observers(&mut m);} else if v[0]=="netobserve"{}
 else if v[0]=="trace"{println!("MATRIX {}",keypad::trace_snapshot(&m.st.borrow()));}
 else if let Some(k)=v[0].strip_prefix("down:"){keypad::host_down(&mut m.st.borrow_mut(),k.parse().unwrap());advance(&mut m,v.get(1).unwrap_or(&"1").parse().unwrap());}
 else if let Some(k)=v[0].strip_prefix("up:"){keypad::host_up(&mut m.st.borrow_mut(),k.parse().unwrap());advance(&mut m,v.get(1).unwrap_or(&"1").parse().unwrap());}
 else if let Some(k)=v[0].strip_prefix("key:"){let key=k.parse().unwrap();keypad::host_down(&mut m.st.borrow_mut(),key);advance(&mut m,512);keypad::host_up(&mut m.st.borrow_mut(),key);advance(&mut m,v.get(1).unwrap_or(&"2560").parse().unwrap());}
 else if v[0]!="snap"{advance(&mut m,v[0].parse().unwrap());}
 if v[0]=="snap" {let mut f=std::fs::File::create(format!("{dir}/private-screen.ppm")).unwrap();f.write_all(b"P6\n320 240\n255\n").unwrap();f.write_all(&m.st.borrow().panel.gram).unwrap(); }
 println!("OK {}",l);io::stdout().flush().unwrap();
 }
}
