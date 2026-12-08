//! Tiny canonical tar writer for docs and tests. Not a stable API.

use alloc::vec::Vec;

/// Append one POSIX ustar header + data for a regular file or directory.
pub fn entry(out: &mut Vec<u8>, name: &[u8], typeflag: u8, data: &[u8]) {
    let mut h = [0u8; 512];
    h[..name.len()].copy_from_slice(name);
    let mode: &[u8] = if typeflag == b'5' { b"0000755\0" } else { b"0000644\0" };
    h[100..108].copy_from_slice(mode);
    h[108..116].copy_from_slice(b"0000000\0");
    h[116..124].copy_from_slice(b"0000000\0");
    octal(&mut h[124..136], data.len() as u64);
    h[136..148].copy_from_slice(b"14000000000\0");
    h[156] = typeflag;
    h[257..265].copy_from_slice(b"ustar\x0000");
    h[148..156].copy_from_slice(b"        ");
    let sum: u64 = h.iter().map(|&c| u64::from(c)).sum();
    octal(&mut h[148..155], sum);
    h[155] = b' ';
    out.extend_from_slice(&h);
    out.extend_from_slice(data);
    out.resize(out.len().div_ceil(512) * 512, 0);
}

fn octal(field: &mut [u8], mut v: u64) {
    let n = field.len() - 1;
    for i in (0..n).rev() {
        field[i] = b'0' + (v & 7) as u8;
        v >>= 3;
    }
    field[n] = 0;
}

/// Append the end-of-archive marker.
pub fn end(out: &mut Vec<u8>) {
    out.resize(out.len() + 1024, 0);
}

/// `hello.txt` ("hello\n") and `dir/`.
pub fn simple() -> Vec<u8> {
    let mut v = Vec::new();
    entry(&mut v, b"hello.txt", b'0', b"hello\n");
    entry(&mut v, b"dir/", b'5', b"");
    end(&mut v);
    v
}
