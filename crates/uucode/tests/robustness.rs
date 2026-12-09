//! Robustness for `uucode`: the line codec round-trips, the whole-file
//! envelope round-trips, and decoding arbitrary lines never panics.
use uucode::{a2b_uu, b2a_uu, uudecode, uuencode, MAX_LINE};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn byte(&mut self) -> u8 {
        (self.next() >> 56) as u8
    }
    fn upto(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

#[test]
fn line_round_trip() {
    // For any data up to MAX_LINE bytes, a2b_uu(b2a_uu(x)) == x, in both modes.
    let mut rng = Rng(0x5151_1515_ABCD_1234);
    let trials = 300_000usize;
    for _ in 0..trials {
        let n = rng.upto(MAX_LINE + 1);
        let data: Vec<u8> = (0..n).map(|_| rng.byte()).collect();
        for backtick in [false, true] {
            let line = b2a_uu(&data, backtick).expect("<=45 bytes encodes");
            assert!(line.is_ascii(), "encode produced non-ASCII");
            assert_eq!(a2b_uu(&line).unwrap(), data, "round-trip (backtick={backtick})");
        }
    }
    println!("robustness: {trials} byte strings round-trip a2b_uu(b2a_uu(x)) == x (both modes)");
}

#[test]
fn file_round_trip() {
    // The begin/end envelope recovers arbitrary payloads of any length.
    let mut rng = Rng(0xBEEF_CAFE_0F0F_1E1E);
    let trials = 20_000usize;
    for _ in 0..trials {
        let n = rng.upto(400);
        let data: Vec<u8> = (0..n).map(|_| rng.byte()).collect();
        for backtick in [false, true] {
            let file = uuencode(&data, 0o600, "payload.bin", backtick);
            let got = uudecode(&file).expect("decode own encoding");
            assert_eq!(got.data, data, "file round-trip (backtick={backtick})");
            assert_eq!(got.mode, 0o600);
            assert_eq!(got.name, "payload.bin");
        }
    }
    println!("robustness: {trials} payloads round-trip through the begin/end file envelope (both modes)");
}

#[test]
fn decode_never_panics() {
    // Arbitrary byte lines decode to Ok or a UuError, never a panic.
    let mut rng = Rng(0x1234_5678_9ABC_DEF0);
    let trials = 500_000usize;
    let mut ok = 0usize;
    for _ in 0..trials {
        let n = rng.upto(70);
        let line: Vec<u8> = (0..n).map(|_| rng.byte()).collect();
        if a2b_uu(&line).is_ok() {
            ok += 1;
        }
    }
    println!("robustness: {trials} random byte lines decoded without panic ({ok} ok)");
}
