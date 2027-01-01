//! The command header constructed by RM-614 MCUSW 08.71's BcmSpiG driver.
//!
//! This is a bounded four-byte guest-memory codec, **not** a WLAN target or
//! a physical wire decoder. It does not determine CS boundaries, byte/word
//! order on the wire, bus delays, register readiness, or a response value.
//! In particular, a zero length field is preserved as raw data; the caller
//! must establish framing and its semantics before handling a transaction.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GspiHeader {
    write: bool,
    increment: bool,
    function: u8,
    address: u32,
    length_field: u16,
}

impl GspiHeader {
    pub fn new(
        write: bool,
        increment: bool,
        function: u8,
        address: u32,
        length_field: u16,
    ) -> Option<Self> {
        if function > 3 || address > 0x1_FFFF || length_field > 0x7FF {
            return None;
        }
        Some(Self { write, increment, function, address, length_field })
    }

    pub fn from_guest_le(bytes: [u8; 4]) -> Self {
        let word = u32::from_le_bytes(bytes);
        Self {
            write: word & (1 << 31) != 0,
            increment: word & (1 << 30) != 0,
            function: ((word >> 28) & 3) as u8,
            address: (word >> 11) & 0x1_FFFF,
            length_field: (word & 0x7FF) as u16,
        }
    }

    /// Inspect an already delimited header, not an arbitrary SPI byte stream.
    /// Never reads beyond four bytes or allocates based on an untrusted length.
    pub fn parse_guest_le(bytes: &[u8]) -> Option<Self> {
        Some(Self::from_guest_le(bytes.try_into().ok()?))
    }

    pub fn to_guest_le(self) -> [u8; 4] {
        let word = ((self.write as u32) << 31)
            | ((self.increment as u32) << 30)
            | ((self.function as u32) << 28)
            | (self.address << 11)
            | self.length_field as u32;
        word.to_le_bytes()
    }

    pub fn is_write(self) -> bool { self.write }
    pub fn increment(self) -> bool { self.increment }
    pub fn function(self) -> u8 { self.function }
    pub fn address(self) -> u32 { self.address }
    pub fn length_field(self) -> u16 { self.length_field }
}

#[cfg(test)]
mod tests {
    use super::GspiHeader;

    #[test]
    fn matches_headers_constructed_by_actual_rm614_guest() {
        let cases = [
            ((false, false, 0, 0x14, 4), [0x04, 0xA0, 0x00, 0x00]),
            ((true, true, 0, 0, 1), [0x01, 0x00, 0x00, 0xC0]),
            ((false, true, 0, 0x14, 4), [0x04, 0xA0, 0x00, 0x40]),
            ((true, true, 0, 1, 1), [0x01, 0x08, 0x00, 0xC0]),
            ((true, true, 0, 2, 1), [0x01, 0x10, 0x00, 0xC0]),
            ((true, true, 0, 6, 2), [0x02, 0x30, 0x00, 0xC0]),
        ];
        for ((write, increment, function, address, length), bytes) in cases {
            let decoded = GspiHeader::parse_guest_le(&bytes).unwrap();
            assert_eq!(decoded.is_write(), write);
            assert_eq!(decoded.increment(), increment);
            assert_eq!(decoded.function(), function);
            assert_eq!(decoded.address(), address);
            assert_eq!(decoded.length_field(), length);
            assert_eq!(decoded.to_guest_le(), bytes);
        }
    }

    #[test]
    fn preserves_raw_length_field_and_all_32_bits() {
        for word in [0, u32::MAX, 0xDEAD_BEEF, 0x1234_5678] {
            let bytes = word.to_le_bytes();
            assert_eq!(GspiHeader::from_guest_le(bytes).to_guest_le(), bytes);
        }
        assert_eq!(GspiHeader::from_guest_le([0; 4]).length_field(), 0);
    }

    #[test]
    fn does_not_truncate_out_of_range_fields_or_accept_wrong_frame_size() {
        assert!(GspiHeader::new(false, true, 4, 0, 1).is_none());
        assert!(GspiHeader::new(false, true, 0, 0x2_0000, 1).is_none());
        assert!(GspiHeader::new(false, true, 0, 0, 0x800).is_none());
        assert!(GspiHeader::parse_guest_le(&[]).is_none());
        assert!(GspiHeader::parse_guest_le(&[0; 3]).is_none());
        assert!(GspiHeader::parse_guest_le(&[0; 5]).is_none());
        let h = GspiHeader::new(true, true, 3, 0x1_FFFF, 0x7FF).unwrap();
        assert_eq!(h.to_guest_le(), [0xFF; 4]);
    }
}
