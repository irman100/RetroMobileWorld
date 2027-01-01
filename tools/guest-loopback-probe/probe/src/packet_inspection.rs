//! Passive metadata for the explicitly local probe. No packet forwarding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TcpMeta {
    pub length: usize,
    pub flags: u8,
    pub destination_test_port: bool,
    pub source_test_port: bool,
    pub payload_len: usize,
}
pub fn classify_local_tcp(b: &[u8], total_len: usize) -> Option<TcpMeta> {
    if b.len() < 40 || b[0] >> 4 != 4 || b[9] != 6 { return None }
    let ihl = usize::from(b[0] & 15)*4;
    if ihl<20 || ihl+20>b.len() || b[12]!=127 || b[16]!=127 { return None }
    let ip_len=usize::from(u16::from_be_bytes([b[2],b[3]]));
    if u16::from_be_bytes([b[6],b[7]])&0x3fff!=0 || ip_len<ihl+20 || ip_len!=total_len {return None}
    let tcp=&b[ihl..];let thl=usize::from(tcp[12]>>4)*4;
    if thl<20 || ihl+thl>ip_len || thl>tcp.len() {return None}
    let source_test_port=u16::from_be_bytes([tcp[0],tcp[1]])==18080;
    let destination_test_port=u16::from_be_bytes([tcp[2],tcp[3]])==18080;
    if !source_test_port && !destination_test_port {return None}
    Some(TcpMeta{length:ip_len,flags:tcp[13],source_test_port,destination_test_port,payload_len:ip_len-ihl-thl})
}

#[cfg(test)]
mod tests {
    use super::*;
    fn syn()->[u8;40] {
        let mut b=[0;40];b[0]=0x45;b[3]=40;b[9]=6;
        b[12..16].copy_from_slice(&[127,0,0,1]);b[16..20].copy_from_slice(&[127,0,0,1]);
        b[20..22].copy_from_slice(&50000u16.to_be_bytes());b[22..24].copy_from_slice(&18080u16.to_be_bytes());
        b[32]=0x50;b[33]=2;b
    }
    #[test]fn syn_meta(){
        let b=syn();let m=classify_local_tcp(&b,40).unwrap();
        assert_eq!(m.flags,2);assert!(m.destination_test_port);assert!(!m.source_test_port);assert_eq!(m.payload_len,0);
    }
    #[test]fn fragments_malformed_and_nonloopback_are_ignored(){
        let mut b=syn();b[6]=0x20;assert!(classify_local_tcp(&b,40).is_none());b[6]=0;
        b[16]=192;assert!(classify_local_tcp(&b,40).is_none());b[16]=127;
        assert!(classify_local_tcp(&b,41).is_none());b[32]=0xf0;
        assert!(classify_local_tcp(&b,40).is_none());
    }
}
