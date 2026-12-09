//! Ground-truth labeler for ipresolve: asks the real C library how it reads a
//! host string. Build it twice from this one file:
//!
//!   rustc -O --edition 2021 --target x86_64-unknown-linux-gnu  oracle.rs -o oracle-glibc
//!   rustc -O --edition 2021 --target x86_64-unknown-linux-musl oracle.rs -o oracle-musl
//!
//! The musl build links the musl libc.a that ships with Rust's musl target, so
//! both oracles run on any x86_64 Linux host without extra packages.
//!
//! Protocol: one hex-encoded input string per stdin line (no NUL bytes; C
//! strings cannot carry them). One output line per input, ten tab-separated
//! columns:
//!
//!   1 inet_aton               2 __inet_aton_exact (glibc only)
//!   3 inet_pton(AF_INET)      4 inet_pton(AF_INET6)
//!   5 getaddrinfo NUMERICHOST AF_UNSPEC
//!   6 getaddrinfo NUMERICHOST AF_INET
//!   7 getaddrinfo NUMERICHOST AF_INET6
//!   8 getaddrinfo NUMERICHOST|V4MAPPED AF_INET6
//!   9 __nss_hostname_digits_dots AF_INET   (glibc only)
//!  10 __nss_hostname_digits_dots AF_INET6  (glibc only)
//!
//! Cell values: `-` failure, `x` not applicable for this libc, an IPv4 dotted
//! quad, `6:<32 hex digits>%<scope id>` for IPv6, `4:<dotted quad>` for an
//! AF_INET getaddrinfo result, `E<n>` for a getaddrinfo error code, and for
//! digits_dots `N` (not handled: the name goes on to NSS / DNS), `F` (handled:
//! HOST_NOT_FOUND without any lookup) or the address.
//!
//! `if <name>` on a line by itself (not hex) prints if_nametoindex(name).
//!
//! `dword <stride> <threads>` checks inet_aton itself on every 32-bit value
//! n = 0, stride, 2*stride, ... written three ways (decimal, `0` octal,
//! `0x` hex) against the arithmetic answer, and prints
//! `dword <strings checked> <mismatches>`.
#![allow(non_camel_case_types, dead_code)]
use std::ffi::{c_char, c_int, c_void, CString};
use std::io::{BufRead, BufWriter, Write};

const AF_UNSPEC: c_int = 0;
const AF_INET: c_int = 2;
const AF_INET6: c_int = 10;
const SOCK_STREAM: c_int = 1;
const AI_NUMERICHOST: c_int = 0x4;
const AI_V4MAPPED: c_int = 0x8;

#[repr(C)]
struct addrinfo {
    ai_flags: c_int,
    ai_family: c_int,
    ai_socktype: c_int,
    ai_protocol: c_int,
    ai_addrlen: u32,
    ai_addr: *mut sockaddr_storage,
    ai_canonname: *mut c_char,
    ai_next: *mut addrinfo,
}

#[repr(C)]
struct sockaddr_storage {
    family: u16,
    port: u16,
    // sockaddr_in: addr at [0..4]; sockaddr_in6: flowinfo [0..4], addr [4..20], scope [20..24]
    rest: [u8; 124],
}

#[repr(C)]
struct hostent {
    h_name: *mut c_char,
    h_aliases: *mut *mut c_char,
    h_addrtype: c_int,
    h_length: c_int,
    h_addr_list: *mut *mut c_char,
}

extern "C" {
    fn inet_aton(cp: *const c_char, inp: *mut u32) -> c_int;
    fn inet_pton(af: c_int, src: *const c_char, dst: *mut c_void) -> c_int;
    fn getaddrinfo(
        node: *const c_char,
        service: *const c_char,
        hints: *const addrinfo,
        res: *mut *mut addrinfo,
    ) -> c_int;
    fn freeaddrinfo(res: *mut addrinfo);
    fn if_nametoindex(name: *const c_char) -> u32;
}

#[cfg(target_env = "gnu")]
extern "C" {
    fn __inet_aton_exact(cp: *const c_char, inp: *mut u32) -> c_int;
    fn __nss_hostname_digits_dots(
        name: *const c_char,
        resbuf: *mut hostent,
        buffer: *mut *mut c_char,
        buffer_size: *mut usize,
        buflen: usize,
        result: *mut *mut hostent,
        status: *mut c_int,
        af: c_int,
        h_errnop: *mut c_int,
    ) -> c_int;
}

fn v4(word_be: u32) -> String {
    let b = word_be.to_ne_bytes();
    format!("{}.{}.{}.{}", b[0], b[1], b[2], b[3])
}

fn v6(b: &[u8]) -> String {
    let mut s = String::from("6:");
    for x in &b[..16] {
        s.push_str(&format!("{x:02x}"));
    }
    s
}

fn aton(s: &CString) -> String {
    let mut a = 0u32;
    if unsafe { inet_aton(s.as_ptr(), &mut a) } != 0 { v4(a) } else { "-".into() }
}

#[cfg(target_env = "gnu")]
fn aton_exact(s: &CString) -> String {
    let mut a = 0u32;
    if unsafe { __inet_aton_exact(s.as_ptr(), &mut a) } != 0 { v4(a) } else { "-".into() }
}
#[cfg(not(target_env = "gnu"))]
fn aton_exact(_: &CString) -> String {
    "x".into()
}

fn pton(af: c_int, s: &CString) -> String {
    let mut b = [0u8; 16];
    let r = unsafe { inet_pton(af, s.as_ptr(), b.as_mut_ptr() as *mut c_void) };
    if r <= 0 {
        return "-".into();
    }
    if af == AF_INET { v4(u32::from_ne_bytes([b[0], b[1], b[2], b[3]])) } else { v6(&b) }
}

fn gai(s: &CString, family: c_int, flags: c_int) -> String {
    let hints = addrinfo {
        ai_flags: flags,
        ai_family: family,
        ai_socktype: SOCK_STREAM,
        ai_protocol: 0,
        ai_addrlen: 0,
        ai_addr: std::ptr::null_mut(),
        ai_canonname: std::ptr::null_mut(),
        ai_next: std::ptr::null_mut(),
    };
    let mut res: *mut addrinfo = std::ptr::null_mut();
    let rc = unsafe { getaddrinfo(s.as_ptr(), std::ptr::null(), &hints, &mut res) };
    if rc != 0 {
        return format!("E{rc}");
    }
    let out = unsafe {
        let ai = &*res;
        let sa = &*ai.ai_addr;
        if ai.ai_family == AF_INET {
            format!("4:{}", v4(u32::from_ne_bytes([sa.rest[0], sa.rest[1], sa.rest[2], sa.rest[3]])))
        } else {
            let scope = u32::from_ne_bytes([sa.rest[20], sa.rest[21], sa.rest[22], sa.rest[23]]);
            format!("{}%{}", v6(&sa.rest[4..20]), scope)
        }
    };
    unsafe { freeaddrinfo(res) };
    out
}

#[cfg(target_env = "gnu")]
fn digits_dots(s: &CString, af: c_int) -> String {
    let mut buf = vec![0u8; 16 + 16 + 8 + s.as_bytes().len() + 64];
    let mut bufp = buf.as_mut_ptr() as *mut c_char;
    let mut he = hostent {
        h_name: std::ptr::null_mut(),
        h_aliases: std::ptr::null_mut(),
        h_addrtype: 0,
        h_length: 0,
        h_addr_list: std::ptr::null_mut(),
    };
    let mut result: *mut hostent = std::ptr::null_mut();
    let mut status: c_int = 99;
    let mut herr: c_int = 0;
    let handled = unsafe {
        __nss_hostname_digits_dots(
            s.as_ptr(),
            &mut he,
            &mut bufp,
            std::ptr::null_mut(),
            buf.len(),
            &mut result,
            &mut status,
            af,
            &mut herr,
        )
    };
    if handled == 0 {
        return "N".into();
    }
    // NSS_STATUS_SUCCESS == 1
    if status != 1 {
        return "F".into();
    }
    unsafe {
        let p = *he.h_addr_list as *const u8;
        if he.h_addrtype == AF_INET {
            let b = std::slice::from_raw_parts(p, 4);
            v4(u32::from_ne_bytes([b[0], b[1], b[2], b[3]]))
        } else {
            v6(std::slice::from_raw_parts(p, 16))
        }
    }
}
#[cfg(not(target_env = "gnu"))]
fn digits_dots(_: &CString, _: c_int) -> String {
    "x".into()
}

fn unhex(line: &str) -> Option<Vec<u8>> {
    let b = line.as_bytes();
    if b.len() % 2 != 0 {
        return None;
    }
    let h = |c: u8| (c as char).to_digit(16).map(|d| d as u8);
    b.chunks(2).map(|p| Some(h(p[0])? << 4 | h(p[1])?)).collect()
}

/// Writes `n` in `base` with `prefix` into `buf` (NUL-terminated); returns length.
fn put(buf: &mut [u8; 40], prefix: &[u8], mut n: u32, base: u32) -> usize {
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
    buf[len] = 0;
    len
}

fn dword(stride: u64, threads: u64) -> (u64, u64) {
    let handles: Vec<_> = (0..threads)
        .map(|t| {
            std::thread::spawn(move || {
                let (mut checked, mut bad) = (0u64, 0u64);
                let mut buf = [0u8; 40];
                let mut n = t * stride;
                while n <= u32::MAX as u64 {
                    let v = n as u32;
                    for (prefix, base) in [(&b""[..], 10), (&b"0"[..], 8), (&b"0x"[..], 16)] {
                        put(&mut buf, prefix, v, base);
                        let mut a = 0u32;
                        let ok = unsafe { inet_aton(buf.as_ptr() as *const c_char, &mut a) } != 0;
                        checked += 1;
                        if !ok || u32::from_be(a) != v {
                            bad += 1;
                            if bad <= 5 {
                                eprintln!("dword mismatch: {:?}", std::str::from_utf8(&buf[..buf.iter().position(|&b| b == 0).unwrap()]));
                            }
                        }
                    }
                    n += stride * threads;
                }
                (checked, bad)
            })
        })
        .collect();
    handles.into_iter().map(|h| h.join().unwrap()).fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1))
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() == 4 && args[1] == "dword" {
        let (c, b) = dword(args[2].parse().unwrap(), args[3].parse().unwrap());
        println!("dword {c} {b}");
        std::process::exit(if b == 0 { 0 } else { 1 });
    }
    let stdin = std::io::stdin();
    let mut out = BufWriter::new(std::io::stdout().lock());
    for line in stdin.lock().lines() {
        let line = line.expect("stdin");
        if let Some(name) = line.strip_prefix("if ") {
            let c = CString::new(name).expect("no NUL");
            writeln!(out, "{}", unsafe { if_nametoindex(c.as_ptr()) }).unwrap();
            continue;
        }
        let bytes = unhex(&line).expect("hex input line");
        let s = CString::new(bytes).expect("input must not contain NUL");
        writeln!(
            out,
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            aton(&s),
            aton_exact(&s),
            pton(AF_INET, &s),
            pton(AF_INET6, &s),
            gai(&s, AF_UNSPEC, AI_NUMERICHOST),
            gai(&s, AF_INET, AI_NUMERICHOST),
            gai(&s, AF_INET6, AI_NUMERICHOST),
            gai(&s, AF_INET6, AI_NUMERICHOST | AI_V4MAPPED),
            digits_dots(&s, AF_INET),
            digits_dots(&s, AF_INET6),
        )
        .unwrap();
    }
}
