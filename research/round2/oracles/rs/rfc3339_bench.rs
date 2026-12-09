// RFC 3339 formatting throughput: chrono / jiff / humantime vs a table-driven Joffe64 formatter (probe).
use std::fmt::Write;
use std::time::Instant;
#[inline] fn joffe(days: i64) -> (i64, u32, u32) {
    const ERAS: u64 = 4726498270; const D_SHIFT: u64 = 146097 * ERAS - 719469; const Y_SHIFT: u64 = 400 * ERAS - 1;
    let rev = D_SHIFT.wrapping_sub(days as u64); let cen = ((rev as u128 * 505054698555331u128) >> 64) as u64;
    let jul = rev + cen - cen / 4; let num = jul as u128 * 50504432782230121u128; let yrs = Y_SHIFT - (num >> 64) as u64;
    let low = num as u64; let ypt = ((782432u128 * low as u128) >> 64) as u64; let bump = ypt < 126464;
    let shift = if bump { 191360 } else { 977792 }; let n = (yrs % 4) * 512 + shift - ypt;
    let d = (((n % 65536) as u128 * 8619973866219416u128) >> 64) as u64;
    ((yrs + bump as u64) as i64, (n / 65536) as u32, d as u32 + 1)
}
const DIG: &[u8; 200] = b"00010203040506070809101112131415161718192021222324252627282930313233343536373839404142434445464748495051525354555657585960616263646566676869707172737475767778798081828384858687888990919293949596979899";
#[inline] fn put2(b: &mut [u8], v: u32) { b.copy_from_slice(&DIG[2 * v as usize..2 * v as usize + 2]) }
fn fast(ts: i64, out: &mut [u8; 20]) {
    let (days, sod) = (ts.div_euclid(86400), ts.rem_euclid(86400) as u32); let (y, m, d) = joffe(days);
    put2(&mut out[0..2], (y / 100) as u32); put2(&mut out[2..4], (y % 100) as u32); out[4] = b'-'; put2(&mut out[5..7], m); out[7] = b'-';
    put2(&mut out[8..10], d); out[10] = b'T'; put2(&mut out[11..13], sod / 3600); out[13] = b':'; put2(&mut out[14..16], sod / 60 % 60); out[16] = b':';
    put2(&mut out[17..19], sod % 60); out[19] = b'Z';
}
fn main() {
    let n = 5_000_000i64; let base = 1_700_000_000i64; let mut s = String::with_capacity(64); let mut chk = 0usize;
    let t = Instant::now(); for i in 0..n { s.clear(); let dt = chrono::DateTime::from_timestamp(base + i * 37, 0).unwrap(); write!(s, "{}", dt.format("%Y-%m-%dT%H:%M:%SZ")).unwrap(); chk += s.len(); }
    println!("chrono format(): {:.1} ns/ts", t.elapsed().as_nanos() as f64 / n as f64);
    let t = Instant::now(); for i in 0..n { let dt = chrono::DateTime::from_timestamp(base + i * 37, 0).unwrap(); chk += dt.to_rfc3339().len(); }
    println!("chrono to_rfc3339(): {:.1} ns/ts", t.elapsed().as_nanos() as f64 / n as f64);
    let t = Instant::now(); for i in 0..n { s.clear(); let ts = jiff::Timestamp::from_second(base + i * 37).unwrap(); write!(s, "{ts}").unwrap(); chk += s.len(); }
    println!("jiff Timestamp Display: {:.1} ns/ts", t.elapsed().as_nanos() as f64 / n as f64);
    let t = Instant::now(); for i in 0..n { s.clear(); write!(s, "{}", humantime::format_rfc3339_seconds(std::time::UNIX_EPOCH + std::time::Duration::from_secs((base + i * 37) as u64))).unwrap(); chk += s.len(); }
    println!("humantime rfc3339: {:.1} ns/ts", t.elapsed().as_nanos() as f64 / n as f64);
    let mut b = [0u8; 20]; let t = Instant::now(); for i in 0..n { fast(base + i * 37, &mut b); chk += b[18] as usize; }
    println!("joffe64 + digit table: {:.1} ns/ts", t.elapsed().as_nanos() as f64 / n as f64);
    // differential on 1e6 timestamps across 1900..2200
    let mut bad = 0; for i in 0..1_000_000i64 { let ts = -2_208_988_800 + i * 9_467; fast(ts, &mut b);
        let c = chrono::DateTime::from_timestamp(ts, 0).unwrap().format("%Y-%m-%dT%H:%M:%SZ").to_string(); if c.as_bytes() != b { bad += 1 } }
    println!("differential vs chrono 1e6 ts (1900-2200): mismatches {bad} (chk {chk})");
}
