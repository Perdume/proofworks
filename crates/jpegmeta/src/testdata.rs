//! Small images built in code, for doc tests and examples.
use alloc::vec::Vec;

/// A 16x16 grey baseline JPEG (one DQT, one DHT pair, one scan) with an EXIF block
/// holding orientation 6 and a GPS position (37.5665 N, 126.9780 E).
pub fn tiny_jpeg_with_gps() -> Vec<u8> {
    let mut v = Vec::new();
    v.extend_from_slice(&[0xFF, 0xD8]);
    // EXIF: IFD0 { Orientation = 6, GPS -> IFD }, GPS { LatRef N, Lat, LonRef E, Lon }
    let mut t: Vec<u8> = Vec::new();
    t.extend_from_slice(b"II*\0");
    t.extend_from_slice(&8u32.to_le_bytes());
    let entry = |t: &mut Vec<u8>, tag: u16, typ: u16, count: u32, val: u32| {
        t.extend_from_slice(&tag.to_le_bytes());
        t.extend_from_slice(&typ.to_le_bytes());
        t.extend_from_slice(&count.to_le_bytes());
        t.extend_from_slice(&val.to_le_bytes());
    };
    // IFD0 at 8: 2 entries -> 2 + 24 + 4 = 30 bytes, GPS IFD at 38
    t.extend_from_slice(&2u16.to_le_bytes());
    entry(&mut t, 0x0112, 3, 1, 6);
    entry(&mut t, 0x8825, 4, 1, 38);
    t.extend_from_slice(&0u32.to_le_bytes());
    // GPS IFD at 38: 4 entries -> 2 + 48 + 4 = 54 bytes, values at 92
    t.extend_from_slice(&4u16.to_le_bytes());
    entry(&mut t, 1, 2, 2, u32::from_le_bytes([b'N', 0, 0, 0]));
    entry(&mut t, 2, 5, 3, 92);
    entry(&mut t, 3, 2, 2, u32::from_le_bytes([b'E', 0, 0, 0]));
    entry(&mut t, 4, 5, 3, 116);
    t.extend_from_slice(&0u32.to_le_bytes());
    for (n, d) in [(37, 1), (33, 1), (5940, 1000), (126, 1), (58, 1), (4080, 1000)] {
        t.extend_from_slice(&(n as u32).to_le_bytes());
        t.extend_from_slice(&(d as u32).to_le_bytes());
    }
    v.extend_from_slice(&[0xFF, 0xE1]);
    v.extend_from_slice(&((2 + 6 + t.len()) as u16).to_be_bytes());
    v.extend_from_slice(b"Exif\0\0");
    v.extend_from_slice(&t);
    // DQT: all ones
    v.extend_from_slice(&[0xFF, 0xDB, 0x00, 0x43, 0x00]);
    v.extend_from_slice(&[1u8; 64]);
    // SOF0 16x16, 1 component
    v.extend_from_slice(&[0xFF, 0xC0, 0x00, 0x0B, 0x08, 0x00, 0x10, 0x00, 0x10, 0x01, 0x01, 0x11, 0x00]);
    // DHT DC 0: one code of length 1 for category 0; AC 0: one code of length 1 for EOB
    v.extend_from_slice(&[0xFF, 0xC4, 0x00, 0x14, 0x00, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x00]);
    v.extend_from_slice(&[0xFF, 0xC4, 0x00, 0x14, 0x10, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x00]);
    // SOS + 4 blocks of (DC diff 0, EOB) = bits 00 per block -> one zero byte, padded with ones
    v.extend_from_slice(&[0xFF, 0xDA, 0x00, 0x08, 0x01, 0x01, 0x00, 0x00, 0x3F, 0x00]);
    v.extend_from_slice(&[0x00, 0x00]);
    v.extend_from_slice(&[0xFF, 0xD9]);
    v
}
