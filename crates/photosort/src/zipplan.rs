//! The organised copies as a ZIP that is never held in memory.
//!
//! A folder of photos is easily larger than a browser can hold, so the engine
//! writes only the ZIP records: one local header per member, and the central
//! directory and end records after the last one. The page then hands the
//! browser `[header 1, file 1, header 2, file 2, ..., tail]` as one `Blob`,
//! whose file parts the browser reads from disk while saving.
//!
//! Members are stored (photos and videos do not deflate), named in UTF-8 with
//! general-purpose bit 11, made on Unix (Info-ZIP's `unzip` would otherwise
//! translate the names from an OEM code page; see zipkit's `rewrite::Host`),
//! dated with the capture time in MS-DOS fields and as UTC in an extended
//! timestamp, and switch to ZIP64 records only when a size, an offset or the
//! count needs them. The layout follows `zipkit::write::Writer::add_raw`, and
//! the tests read every archive back with `zipkit::read`.

use crate::when::DateTime;

/// One member whose data the caller supplies.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
    /// Path inside the archive, `/`-separated, UTF-8.
    pub name: String,
    /// Size in bytes.
    pub size: u64,
    /// CRC-32 of the data.
    pub crc: u32,
    /// Local wall time for the MS-DOS fields.
    pub local: Option<DateTime>,
    /// The same moment as Unix seconds, for the extended timestamp.
    pub unix: Option<i64>,
}

/// Records written so far.
#[derive(Default)]
pub struct ZipPlan {
    offset: u64,
    central: Vec<u8>,
    count: u64,
    /// Always write ZIP64 records (tests readers; off by default).
    pub force_zip64: bool,
}

fn p16(v: &mut Vec<u8>, x: u16) {
    v.extend_from_slice(&x.to_le_bytes());
}
fn p32(v: &mut Vec<u8>, x: u32) {
    v.extend_from_slice(&x.to_le_bytes());
}
fn p64(v: &mut Vec<u8>, x: u64) {
    v.extend_from_slice(&x.to_le_bytes());
}

/// MS-DOS `(time, date)` of a wall time (1980-01-01 00:00 outside 1980..=2107).
pub fn dos(t: Option<DateTime>) -> (u16, u16) {
    match t {
        Some(t) if (1980..=2107).contains(&t.year) => (
            ((t.hour as u16) << 11) | ((t.minute as u16) << 5) | (t.second as u16 / 2),
            ((t.year - 1980) << 9) | ((t.month as u16) << 5) | t.day as u16,
        ),
        _ => (0, (1 << 5) | 1),
    }
}

const MAX32: u64 = 0xFFFF_FFFF;

impl ZipPlan {
    /// A new archive.
    pub fn new() -> Self {
        Self::default()
    }

    /// Bytes of the archive so far (headers and member data).
    pub fn len(&self) -> u64 {
        self.offset
    }

    /// No member yet.
    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    /// The local header of `m`; the caller writes `m.size` bytes of data after it.
    pub fn add(&mut self, m: &Member) -> Result<Vec<u8>, &'static str> {
        let name = m.name.as_bytes();
        if name.is_empty() || name.len() > 0xFFFF {
            return Err("member name empty or longer than 65535 bytes");
        }
        let (time, date) = dos(m.local);
        let mut ts = Vec::new();
        if let Some(u) = m.unix.filter(|u| (0..=u32::MAX as i64).contains(u)) {
            p16(&mut ts, 0x5455);
            p16(&mut ts, 5);
            ts.push(1);
            p32(&mut ts, u as u32);
        }
        let offset = self.offset;
        let big = m.size >= MAX32 || self.force_zip64;
        let needed: u16 = if big || offset >= MAX32 { 45 } else { 20 };
        let flags: u16 = 0x0800;
        let mut h = Vec::with_capacity(30 + name.len() + 20 + ts.len());
        p32(&mut h, 0x0403_4b50);
        p16(&mut h, needed);
        p16(&mut h, flags);
        p16(&mut h, 0);
        p16(&mut h, time);
        p16(&mut h, date);
        p32(&mut h, m.crc);
        if big {
            p32(&mut h, MAX32 as u32);
            p32(&mut h, MAX32 as u32);
        } else {
            p32(&mut h, m.size as u32);
            p32(&mut h, m.size as u32);
        }
        p16(&mut h, name.len() as u16);
        p16(&mut h, (if big { 20 } else { 0 } + ts.len()) as u16);
        h.extend_from_slice(name);
        if big {
            p16(&mut h, 0x0001);
            p16(&mut h, 16);
            p64(&mut h, m.size);
            p64(&mut h, m.size);
        }
        h.extend_from_slice(&ts);
        // central directory record
        let mut z = Vec::new();
        if big {
            p64(&mut z, m.size);
            p64(&mut z, m.size);
        }
        if offset >= MAX32 || self.force_zip64 {
            p64(&mut z, offset);
        }
        let c = &mut self.central;
        p32(c, 0x0201_4b50);
        p16(c, 0x0300 | 63);
        p16(c, needed);
        p16(c, flags);
        p16(c, 0);
        p16(c, time);
        p16(c, date);
        p32(c, m.crc);
        let size32 = if big { MAX32 as u32 } else { m.size as u32 };
        p32(c, size32);
        p32(c, size32);
        p16(c, name.len() as u16);
        p16(
            c,
            (if z.is_empty() { 0 } else { 4 + z.len() } + ts.len()) as u16,
        );
        p16(c, 0);
        p16(c, 0);
        p16(c, 0);
        p32(c, (0o100644u32) << 16);
        p32(
            c,
            if offset >= MAX32 || self.force_zip64 {
                MAX32 as u32
            } else {
                offset as u32
            },
        );
        c.extend_from_slice(name);
        if !z.is_empty() {
            p16(c, 0x0001);
            p16(c, z.len() as u16);
            c.extend_from_slice(&z);
        }
        c.extend_from_slice(&ts);
        self.count += 1;
        self.offset = offset + h.len() as u64 + m.size;
        Ok(h)
    }

    /// A member whose data is in memory: header and data together.
    pub fn add_inline(
        &mut self,
        name: &str,
        data: &[u8],
        local: Option<DateTime>,
        unix: Option<i64>,
    ) -> Result<Vec<u8>, &'static str> {
        let m = Member {
            name: name.into(),
            size: data.len() as u64,
            crc: zipkit::crc32::crc32(data),
            local,
            unix,
        };
        let mut h = self.add(&m)?;
        h.extend_from_slice(data);
        Ok(h)
    }

    /// The central directory and end records.
    pub fn finish(self) -> Vec<u8> {
        let cd_off = self.offset;
        let cd_size = self.central.len() as u64;
        let mut out = self.central;
        let zip64 = self.force_zip64 || self.count >= 0xFFFF || cd_off >= MAX32 || cd_size >= MAX32;
        if zip64 {
            let at = cd_off + cd_size;
            p32(&mut out, 0x0606_4b50);
            p64(&mut out, 44);
            p16(&mut out, 0x0300 | 63);
            p16(&mut out, 45);
            p32(&mut out, 0);
            p32(&mut out, 0);
            p64(&mut out, self.count);
            p64(&mut out, self.count);
            p64(&mut out, cd_size);
            p64(&mut out, cd_off);
            p32(&mut out, 0x0706_4b50);
            p32(&mut out, 0);
            p64(&mut out, at);
            p32(&mut out, 1);
        }
        p32(&mut out, 0x0605_4b50);
        p16(&mut out, 0);
        p16(&mut out, 0);
        let n16 = if zip64 { 0xFFFF } else { self.count as u16 };
        p16(&mut out, n16);
        p16(&mut out, n16);
        p32(&mut out, if zip64 { MAX32 as u32 } else { cd_size as u32 });
        p32(&mut out, if zip64 { MAX32 as u32 } else { cd_off as u32 });
        p16(&mut out, 0);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zipkit::read::Archive;

    fn build(files: &[(&str, &[u8])], force: bool) -> Vec<u8> {
        let mut z = ZipPlan::new();
        z.force_zip64 = force;
        let mut out = Vec::new();
        let t = DateTime::new(2026, 3, 2, 14, 30, 15);
        for (name, data) in files {
            let m = Member {
                name: name.to_string(),
                size: data.len() as u64,
                crc: zipkit::crc32::crc32(data),
                local: t,
                unix: Some(1_772_429_415),
            };
            out.extend(z.add(&m).unwrap());
            out.extend_from_slice(data);
        }
        out.extend(
            z.add_inline("정리 목록.csv", "\u{feff}a,b\r\n".as_bytes(), t, None)
                .unwrap(),
        );
        let planned = z.len();
        assert_eq!(planned, out.len() as u64);
        out.extend(z.finish());
        out
    }

    #[test]
    fn zipkit_reads_it_back() {
        let files: [(&str, &[u8]); 3] = [
            ("2026/03/2026-03-02_143015.jpg", b"\xff\xd8 jpeg"),
            ("2026/03/2026-03-02_143015_2.jpg", b""),
            ("날짜 모름/사진.png", &[7; 1000]),
        ];
        for force in [false, true] {
            let zip = build(&files, force);
            let a = Archive::open(zip.as_slice()).unwrap();
            assert_eq!(a.entries.len(), 4);
            for (e, (name, data)) in a.entries.iter().zip(files.iter()) {
                assert_eq!(e.name, name.as_bytes());
                assert!(e.utf8_flag());
                assert_eq!(e.method, 0);
                assert_eq!(a.extract(zip.as_slice(), e, 1 << 20).unwrap(), *data);
                assert_eq!(e.mtime_unix(), Some(1_772_429_415));
                assert_eq!(
                    (e.dos_time, e.dos_date),
                    dos(DateTime::new(2026, 3, 2, 14, 30, 15))
                );
            }
            assert_eq!(
                a.extract(zip.as_slice(), &a.entries[3], 1 << 20).unwrap(),
                "\u{feff}a,b\r\n".as_bytes()
            );
        }
    }

    #[test]
    fn dos_fields() {
        assert_eq!(dos(None), (0, 33));
        assert_eq!(dos(DateTime::new(1979, 12, 31, 23, 59, 59)), (0, 33));
        let (t, d) = dos(DateTime::new(2026, 3, 2, 14, 30, 15));
        assert_eq!((t >> 11, (t >> 5) & 63, (t & 31) * 2), (14, 30, 14));
        assert_eq!((1980 + (d >> 9), (d >> 5) & 15, d & 31), (2026, 3, 2));
    }

    #[test]
    fn sizes_past_four_gib_switch_to_zip64_records() {
        // the records alone: a 5 GB member and a member after it
        let mut z = ZipPlan::new();
        let h1 = z
            .add(&Member {
                name: "a.mov".into(),
                size: 5_000_000_000,
                crc: 1,
                local: None,
                unix: None,
            })
            .unwrap();
        assert_eq!(&h1[18..26], &[0xFF; 8]);
        let h2 = z
            .add(&Member {
                name: "b.jpg".into(),
                size: 10,
                crc: 2,
                local: None,
                unix: None,
            })
            .unwrap();
        assert_eq!(
            u16::from_le_bytes([h2[4], h2[5]]),
            45,
            "offset past 4 GiB needs version 4.5"
        );
        let tail = z.finish();
        assert!(tail.windows(4).any(|w| w == b"PK\x06\x06"));
        assert!(tail.windows(4).any(|w| w == b"PK\x06\x07"));
    }
}
