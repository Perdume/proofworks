//! Robustness for `fnv`: streaming in arbitrary chunks equals the one-shot
//! hash, for every variant and every input.
use fnv::*;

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
fn streaming_equals_one_shot() {
    let mut rng = Rng(0xA5A5_1234_5678_9ABC);
    let trials = 1_000_000usize;
    for _ in 0..trials {
        let n = rng.upto(80);
        let data: Vec<u8> = (0..n).map(|_| rng.byte()).collect();

        // Split the input at a random point and feed it in two writes.
        let cut = if n == 0 { 0 } else { rng.upto(n + 1) };
        let (a, b) = data.split_at(cut);

        let mut h1 = Fnv32::new();
        h1.write(a);
        h1.write(b);
        assert_eq!(h1.finish(), fnv1_32(&data));

        let mut h2 = Fnv32a::new();
        h2.write(a);
        h2.write(b);
        assert_eq!(h2.finish(), fnv1a_32(&data));

        let mut h3 = Fnv64::new();
        h3.write(a);
        h3.write(b);
        assert_eq!(h3.finish(), fnv1_64(&data));

        let mut h4 = Fnv64a::new();
        h4.write(a);
        h4.write(b);
        assert_eq!(h4.finish(), fnv1a_64(&data));

        let mut h5 = Fnv128::new();
        h5.write(a);
        h5.write(b);
        assert_eq!(h5.finish(), fnv1_128(&data));

        let mut h6 = Fnv128a::new();
        h6.write(a);
        h6.write(b);
        assert_eq!(h6.finish(), fnv1a_128(&data));
    }
    println!("robustness: {trials} inputs — chunked streaming == one-shot for all 6 variants");
}
