//! Robustness for `mimeword`: decoding never panics, and well-formed
//! encoded-words round-trip (encode a payload, decode it back).
use mimeword::decode_header;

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

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn b64_encode(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    for chunk in data.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = chunk.len();
        out.push(B64[(b[0] >> 2) as usize]);
        out.push(B64[(((b[0] & 3) << 4) | (b[1] >> 4)) as usize]);
        out.push(if n > 1 { B64[(((b[1] & 0xf) << 2) | (b[2] >> 6)) as usize] } else { b'=' });
        out.push(if n > 2 { B64[(b[2] & 0x3f) as usize] } else { b'=' });
    }
    out
}

fn q_encode(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    for &c in data {
        if c == b' ' {
            out.push(b'_');
        } else if (0x21..=0x7e).contains(&c) && c != b'=' && c != b'?' && c != b'_' {
            out.push(c);
        } else {
            out.push(b'=');
            out.push(b"0123456789ABCDEF"[(c >> 4) as usize]);
            out.push(b"0123456789ABCDEF"[(c & 0xf) as usize]);
        }
    }
    out
}

#[test]
fn well_formed_words_round_trip() {
    let mut rng = Rng(0x1111_2222_3333_4444);
    let trials = 200_000usize;
    for _ in 0..trials {
        let n = rng.upto(24);
        let payload: Vec<u8> = (0..n).map(|_| rng.byte()).collect();
        // Build a single encoded-word in B or Q with charset "utf-8".
        let mut header = b"=?utf-8?".to_vec();
        if rng.next() & 1 == 0 {
            header.push(b'B');
            header.push(b'?');
            header.extend_from_slice(&b64_encode(&payload));
        } else {
            header.push(b'Q');
            header.push(b'?');
            header.extend_from_slice(&q_encode(&payload));
        }
        header.extend_from_slice(b"?=");
        let segs = decode_header(&header).expect("well-formed word decodes");
        assert_eq!(segs.len(), 1, "one segment for {header:?}");
        assert_eq!(segs[0].bytes, payload, "payload round-trip for {header:?}");
        assert_eq!(segs[0].charset.as_deref(), Some("utf-8"));
    }
    println!("robustness: {trials} well-formed B/Q encoded-words round-trip (payload recovered exactly)");
}

#[test]
fn decode_never_panics() {
    let mut rng = Rng(0xAAAA_BBBB_CCCC_DDDD);
    let alphabet: &[u8] = b"=?qQbB*utf-8ISO -8859?_ abcXYZ0123+/== \t\r\n";
    let count = 500_000usize;
    let mut acc = 0usize;
    for _ in 0..count {
        let n = rng.upto(28);
        let s: Vec<u8> = (0..n).map(|_| alphabet[rng.upto(alphabet.len())]).collect();
        if let Ok(segs) = decode_header(&s) {
            acc ^= segs.len();
        }
    }
    assert!(acc < usize::MAX);
    println!("robustness: {count} random =?-laden strings decoded without panic");
}
