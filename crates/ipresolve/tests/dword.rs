//! Whole-number forms against arithmetic: every 32-bit value written as one
//! decimal, octal (`0...`) or hex (`0x...`) number, and as a dotted quad, must
//! read back as that value under every model; one past the top must fail
//! (32-bit musl instead saturates it to 255.255.255.255).
//!
//! Quick gate: every 4099th value (about 1.05 million values x 4 forms x 2
//! libraries) plus the contiguous ranges at the edges. With IPRESOLVE_FULL=1:
//! all 4,294,967,296 values x 4 forms x 2 libraries, on all cores. The oracle's
//! `dword` mode checks the real libraries the same way (`make verify-full`).

use std::net::Ipv4Addr;

use ipresolve::{glibc, musl};

fn put(buf: &mut [u8; 40], prefix: &[u8], mut n: u64, base: u64) -> usize {
    let mut tmp = [0u8; 34];
    let mut k = 0;
    loop {
        tmp[k] = b"0123456789abcdef"[(n % base) as usize];
        k += 1;
        n /= base;
        if n == 0 {
            break;
        }
    }
    buf[..prefix.len()].copy_from_slice(prefix);
    let mut len = prefix.len();
    while k > 0 {
        k -= 1;
        buf[len] = tmp[k];
        len += 1;
    }
    len
}

fn dotted(buf: &mut [u8; 40], v: u32) -> usize {
    let mut len = 0;
    for (i, b) in v.to_be_bytes().iter().enumerate() {
        if i > 0 {
            buf[len] = b'.';
            len += 1;
        }
        let mut t = [0u8; 40];
        let l = put(&mut t, b"", *b as u64, 10);
        buf[len..len + l].copy_from_slice(&t[..l]);
        len += l;
    }
    len
}

/// Checks one value in all four forms; returns the number of strings checked.
fn check_value(v: u32, buf: &mut [u8; 40]) -> u64 {
    let want = Some(Ipv4Addr::from(v));
    for (prefix, base) in [(&b""[..], 10), (&b"0"[..], 8), (&b"0x"[..], 16)] {
        let n = put(buf, prefix, v as u64, base);
        let s = &buf[..n];
        assert_eq!(glibc::inet_aton(s), want, "glibc {}", String::from_utf8_lossy(s));
        assert_eq!(musl::inet_aton(s), want, "musl {}", String::from_utf8_lossy(s));
        assert_eq!(musl::inet_aton_word(s, musl::Word::Ilp32), want, "musl32 {}", String::from_utf8_lossy(s));
    }
    let n = dotted(buf, v);
    let s = &buf[..n];
    assert_eq!(glibc::inet_aton(s), want, "glibc {}", String::from_utf8_lossy(s));
    assert_eq!(musl::inet_aton(s), want, "musl {}", String::from_utf8_lossy(s));
    assert_eq!(glibc::inet_pton4(s), want, "glibc pton {}", String::from_utf8_lossy(s));
    4
}

fn sweep(stride: u64, threads: u64) -> u64 {
    let handles: Vec<_> = (0..threads)
        .map(|t| {
            std::thread::spawn(move || {
                let mut buf = [0u8; 40];
                let mut checked = 0;
                let mut n = t * stride;
                while n <= u32::MAX as u64 {
                    checked += check_value(n as u32, &mut buf);
                    n += stride * threads;
                }
                checked
            })
        })
        .collect();
    handles.into_iter().map(|h| h.join().unwrap()).sum()
}

#[test]
fn dword_every_form() {
    let full = std::env::var("IPRESOLVE_FULL").is_ok_and(|v| v == "1");
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get() as u64);
    let stride = if full { 1 } else { 4099 };
    let mut checked = sweep(stride, threads);
    // Contiguous edges: the first and last 2^16 values and around 2^24 / 2^31.
    let mut buf = [0u8; 40];
    for range in [0u64..65_536, (1 << 24) - 4096..(1 << 24) + 4096, (1 << 31) - 4096..(1 << 31) + 4096, (1 << 32) - 65_536..1 << 32] {
        for v in range {
            checked += check_value(v as u32, &mut buf);
        }
    }
    // One past the top fails in every radix, and so does every larger number,
    // except on 32-bit musl, where strtoul saturates to 0xffffffff unchecked.
    for v in [1u64 << 32, (1 << 32) + 1, 1 << 40, u64::MAX] {
        for (prefix, base) in [(&b""[..], 10), (&b"0"[..], 8), (&b"0x"[..], 16)] {
            let n = put(&mut buf, prefix, v, base);
            assert_eq!(glibc::inet_aton(&buf[..n]), None);
            assert_eq!(musl::inet_aton(&buf[..n]), None);
            assert_eq!(musl::inet_aton_word(&buf[..n], musl::Word::Ilp32), Some(Ipv4Addr::BROADCAST));
        }
    }
    println!(
        "dword: {checked} strings ({} values x decimal/octal/hex/dotted, glibc + musl + 32-bit musl) read back exactly; 2^32 and above rejected (32-bit musl: 255.255.255.255)",
        if full { "all 2^32".to_string() } else { format!("every {stride}th + edge ranges of the 2^32") }
    );
}

/// Short forms spread the last part over the remaining bytes:
/// a.b = a.(b>>16).(b>>8).b, a.b.c = a.b.(c>>8).c.
#[test]
fn short_forms_spread_the_last_part() {
    let full = std::env::var("IPRESOLVE_FULL").is_ok_and(|v| v == "1");
    let step = if full { 1 } else { 257 };
    let mut buf = [0u8; 40];
    let mut checked = 0u64;
    for a in [0u32, 1, 10, 127, 169, 192, 255] {
        let mut b = 0u32;
        while b <= 0xff_ffff {
            let s = format!("{a}.{b}");
            let want = Some(Ipv4Addr::from(a << 24 | b));
            assert_eq!(glibc::inet_aton(s.as_bytes()), want, "{s}");
            assert_eq!(musl::inet_aton(s.as_bytes()), want, "{s}");
            checked += 1;
            b += step;
        }
        for c in (0u32..=0xffff).step_by(step as usize) {
            let n = put(&mut buf, b"0x", c as u64, 16);
            let s = [format!("{a}.168.").as_bytes(), &buf[..n]].concat();
            let want = Some(Ipv4Addr::from(a << 24 | 168 << 16 | c));
            assert_eq!(glibc::inet_aton(&s), want);
            assert_eq!(musl::inet_aton(&s), want);
            checked += 1;
        }
        // One past each width fails.
        for s in [format!("{a}.16777216"), format!("{a}.1.65536"), format!("{a}.1.1.256")] {
            assert_eq!(glibc::inet_aton(s.as_bytes()), None, "{s}");
            assert_eq!(musl::inet_aton(s.as_bytes()), None, "{s}");
        }
    }
    println!("short forms: {checked} a.b / a.b.0xC strings spread correctly, one-past-width rejected");
}
