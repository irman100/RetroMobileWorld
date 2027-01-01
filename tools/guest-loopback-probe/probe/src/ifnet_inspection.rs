//! Original interface lifecycle observers, deliberately do not allocate or write.
use c3emu::{machine::Machine,uc::{RegisterARM,Uc}};
fn r(u:&Uc<'_>,reg:impl Into<i32>)->u32{u.reg_read(reg).unwrap_or(0)as u32}
fn word(u:&Uc<'_>,address:u32)->Option<u32>{
 let mut b=[0u8;4];
 c3emu::mmu::read_virt(u,address,&mut b).then(||u32::from_le_bytes(b))
}
fn field(u:&Uc<'_>,ifp:u32,off:u32)->Option<u32>{word(u,ifp.checked_add(off)?)}
fn byte(u:&Uc<'_>,a:u32)->Option<u8>{
 let mut b=[0u8;1];c3emu::mmu::read_virt(u,a,&mut b).then(||b[0])
}
fn short(u:&Uc<'_>,a:u32)->Option<u16>{
 let mut b=[0u8;2];c3emu::mmu::read_virt(u,a,&mut b).then(||u16::from_le_bytes(b))
}
fn name(u:&Uc<'_>,a:u32)->String{
 let mut b=[0u8;16];if !c3emu::mmu::read_virt(u,a,&mut b){return "unreadable".into()}
 let n=b.iter().position(|v|*v==0).unwrap_or(b.len());let Ok(s)=std::str::from_utf8(&b[..n])else{return "other".into()};
 safe_interface_name(s)

}
fn safe_interface_name(s:&str)->String {
    // No arbitrary guest text emitted, only recognized interface labels/units.
    for p in ["eth_netif","gprs_netif","eth","gprs","lo","wlan"] {
        if s.strip_prefix(p).is_some_and(|t|t.len()<=5&&t.bytes().all(|b|b.is_ascii_digit())){
            return s.to_string();
        }
    }
    "other".into()
}
fn snapshot(u:&Uc<'_>,p:u32,stage:&str){
 if p==0 {println!("IFNET {stage} null");return}
 let Some(base)=p.checked_add(0x10)else{return};
 let label=name(u,base);
 let index=short(u,p.wrapping_add(0x50)).unwrap_or(0);
 let itype=byte(u,p.wrapping_add(0x70)).unwrap_or(0);
 let active=word(u,0x80f9cb28);
 let context=field(u,p,0x10c);
 let table=word(u,0x80f9b1bc);
 let registered=table.and_then(|table|table.checked_add(u32::from(index)*8)).and_then(|slot|word(u,slot))==Some(p);
 println!("IFNET {stage} name={label} index={index} type={itype} flags={:?} mtu={:?} registry_index_matches={registered} context={context:?} active_context={active:?} output={:#x} input={:#x} ioctl={:#x}",
 field(u,p,0x58),field(u,p,0x78),field(u,p,0xdc).unwrap_or(0),field(u,p,0xe0).unwrap_or(0),field(u,p,0xe8).unwrap_or(0));
}
pub fn observe(m:&mut Machine){
 for (label,constructor) in [("eth",0x80236292),("gprs",0x802376aa),("lo",0x80237bea)] {
  m.hle_fn(constructor,"ifnet_clone_enter",Box::new(move |u,_s|{
    println!("IFNET clone_enter class={label} unit={} context={:?}",r(u,RegisterARM::R1),word(u,0x80f9cb28));None
  }));
 }
 m.hle_fn(0x80390964,"ifnet_alloc",Box::new(|u,_s|{println!("IFNET Alloc_enter type={}",r(u,RegisterARM::R0));None}));
 m.hle_fn(0x80390a08,"ifnet_alloc_return",Box::new(|u,_s|{snapshot(u,r(u,RegisterARM::R0),"Alloc_return");None}));
 m.hle_fn(0x80391a82,"ifnet_initname",Box::new(|u,_s|{
    println!("IFNET Initname base={} unit={}",name(u,r(u,RegisterARM::R1)),r(u,RegisterARM::R2));None
 }));
 m.hle_fn(0x80390e92,"ifnet_attach",Box::new(|u,_s|{snapshot(u,r(u,RegisterARM::R0),"Attach_enter");None}));
 m.hle_fn(0x80391192,"ifnet_attach_return",Box::new(|u,_s|{snapshot(u,r(u,RegisterARM::R4),"Attach_return");None}));
 for (stage,pc,reg) in [("eth_ctor_done",0x8023633e,RegisterARM::R4),("gprs_ctor_done",0x802378c2,RegisterARM::R4),("lo_ctor_done",0x80237c7e,RegisterARM::R4)]{
    m.hle_fn(pc,"ifnet_ctor_final",Box::new(move |u,_s|{snapshot(u,r(u,reg),stage);None}));
 }
 for (stage,pc) in [("eth_rx",0x802360b8),("gprs_rx",0x8023747e)]{
 m.hle_fn(pc,"ifnet_rx",Box::new(move |u,_s|{snapshot(u,r(u,RegisterARM::R0),stage);println!("IFNET raw_receive_len={}",r(u,RegisterARM::R2));None}));
 }
 m.hle_fn(0x803801e8,"ifnet_m_devget",Box::new(|u,_s|{
    let p=r(u,RegisterARM::R3);snapshot(u,p,"Fresh_rx_allocator");
    println!("IFNET fresh_rx_length={} leading_offset={} copier_null={}",r(u,RegisterARM::R1),r(u,RegisterARM::R2),word(u,r(u,RegisterARM::SP))==Some(0));None
 }));
 m.hle_fn(0x80391432,"ifnet_detach",Box::new(|u,_s|{snapshot(u,r(u,RegisterARM::R0),"Detach");None}));
 m.hle_fn(0x80390a78,"ifnet_free",Box::new(|u,_s|{snapshot(u,r(u,RegisterARM::R0),"Free");None}));
}

pub fn loopback_output(u:&Uc<'_>){snapshot(u,r(u,RegisterARM::R0),"loopback_tx");}

#[cfg(test)]
mod tests {
    use super::safe_interface_name;
    #[test]
    fn identifies_only_interface_classes() {
        for s in ["lo0","eth_netif0","gprs_netif2","wlan1","eth"] {
            assert_eq!(safe_interface_name(s),s);
        }
        for s in ["","eth-username","local-secret","wlan_phone","lo123456","eth123x"] {
            assert_eq!(safe_interface_name(s),"other");
        }
    }
}
