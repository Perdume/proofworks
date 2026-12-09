//! A minimal Compound File (MS-CFB) reader and writer for the command line
//! and the tests: enough to take the `EncryptionInfo` and `EncryptedPackage`
//! streams out of an encrypted Office file and to wrap new ones (with the
//! `\x06DataSpaces` storage). Products use the `cfbkit` engine instead; this
//! file is not part of the library.

const FREE: u32 = 0xFFFF_FFFF;
const END: u32 = 0xFFFF_FFFE;
const FATSECT: u32 = 0xFFFF_FFFD;
const DIFSECT: u32 = 0xFFFF_FFFC;
const NOSTREAM: u32 = 0xFFFF_FFFF;
const MAGIC: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
const MINI_CUTOFF: usize = 4096;

/// Whether `b` starts like a Compound File.
pub fn is_cfb(b: &[u8]) -> bool {
    b.len() >= 512 && b[..8] == MAGIC
}

fn u16_at(b: &[u8], o: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(o..o + 2)?.try_into().ok()?))
}

fn u32_at(b: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(o..o + 4)?.try_into().ok()?))
}

/// Every stream of the file as `(path, bytes)`, storages joined with `/`.
pub fn read(b: &[u8]) -> Result<Vec<(String, Vec<u8>)>, &'static str> {
    const BAD: &str = "not a valid Compound File";
    if !is_cfb(b) {
        return Err("not a Compound File (an encrypted Office file is one)");
    }
    let shift = u16_at(b, 30).ok_or(BAD)?;
    let ssz = match shift {
        9 | 12 => 1usize << shift,
        _ => return Err(BAD),
    };
    let msz = 1usize << u16_at(b, 32).ok_or(BAD)?.min(12);
    let nfat = u32_at(b, 44).ok_or(BAD)? as usize;
    let dir0 = u32_at(b, 48).ok_or(BAD)?;
    let cutoff = u32_at(b, 56).ok_or(BAD)? as usize;
    let mfat0 = u32_at(b, 60).ok_or(BAD)?;
    let dif0 = u32_at(b, 68).ok_or(BAD)?;
    let nsec = b.len().saturating_sub(ssz) / ssz + 1;
    let sector = |i: u32| -> Option<&[u8]> {
        let o = (i as usize + 1).checked_mul(ssz)?;
        b.get(o..o + ssz)
            .or_else(|| b.get(o..).filter(|s| !s.is_empty())) // a short last sector is read as is
    };
    let mut difat: Vec<u32> = (0..109).map(|i| u32_at(b, 76 + 4 * i).unwrap()).collect();
    let mut d = dif0;
    let mut guard = 0;
    while d < DIFSECT && guard <= nsec {
        let s = sector(d).ok_or(BAD)?;
        for i in 0..ssz / 4 - 1 {
            difat.push(u32_at(s, 4 * i).unwrap_or(FREE));
        }
        d = u32_at(s, ssz - 4).unwrap_or(END);
        guard += 1;
    }
    let mut fat = Vec::new();
    for &f in difat.iter().take(nfat) {
        let s = sector(f).ok_or(BAD)?;
        fat.extend((0..s.len() / 4).map(|i| u32_at(s, 4 * i).unwrap()));
    }
    let chain = |start: u32,
                 table: &[u32],
                 get: &dyn Fn(u32) -> Option<Vec<u8>>|
     -> Result<Vec<u8>, &'static str> {
        let mut out = Vec::new();
        let mut i = start;
        let mut n = 0;
        while i < DIFSECT {
            out.extend_from_slice(&get(i).ok_or(BAD)?);
            i = *table.get(i as usize).ok_or(BAD)?;
            n += 1;
            if n > table.len() {
                return Err("Compound File has a sector loop");
            }
        }
        Ok(out)
    };
    let big = |i: u32| sector(i).map(<[u8]>::to_vec);
    let dirs = chain(dir0, &fat, &big)?;
    let ent = |k: u32| -> Option<&[u8]> { dirs.get(k as usize * 128..k as usize * 128 + 128) };
    let root = ent(0).ok_or(BAD)?;
    let ministream = if root[66] == 5 {
        chain(u32_at(root, 116).unwrap(), &fat, &big)?
    } else {
        Vec::new()
    };
    let minifat: Vec<u32> = if mfat0 < DIFSECT {
        let m = chain(mfat0, &fat, &big)?;
        (0..m.len() / 4)
            .map(|i| u32_at(&m, 4 * i).unwrap())
            .collect()
    } else {
        Vec::new()
    };
    let mini = |i: u32| {
        ministream
            .get(i as usize * msz..i as usize * msz + msz)
            .map(<[u8]>::to_vec)
    };
    let mut out = Vec::new();
    // Walk each storage's red-black tree (left, self, right; children below).
    let mut stack: Vec<(u32, String)> = vec![(u32_at(root, 76).unwrap(), String::new())];
    let mut seen = vec![false; dirs.len() / 128];
    while let Some((k, prefix)) = stack.pop() {
        if k == NOSTREAM {
            continue;
        }
        let e = ent(k).ok_or(BAD)?;
        if std::mem::replace(seen.get_mut(k as usize).ok_or(BAD)?, true) {
            return Err("Compound File directory has a loop");
        }
        let nl = (u16_at(e, 64).unwrap() as usize).min(64);
        let units: Vec<u16> = (0..nl.saturating_sub(2) / 2)
            .map(|i| u16_at(e, 2 * i).unwrap())
            .collect();
        let name = String::from_utf16_lossy(&units);
        stack.push((u32_at(e, 68).unwrap(), prefix.clone()));
        stack.push((u32_at(e, 72).unwrap(), prefix.clone()));
        let path = if prefix.is_empty() {
            name
        } else {
            format!("{prefix}/{name}")
        };
        match e[66] {
            1 => stack.push((u32_at(e, 76).unwrap(), path)),
            2 => {
                let size = u32_at(e, 120).unwrap() as usize
                    | if ssz == 4096 {
                        (u32_at(e, 124).unwrap() as usize) << 32
                    } else {
                        0
                    };
                let start = u32_at(e, 116).unwrap();
                let mut data = if size < cutoff {
                    chain(start, &minifat, &mini)?
                } else {
                    chain(start, &fat, &big)?
                };
                if data.len() < size {
                    return Err("Compound File stream is shorter than its size");
                }
                data.truncate(size);
                out.push((path, data));
            }
            _ => {}
        }
    }
    Ok(out)
}

struct Node {
    name: String,
    data: Option<Vec<u8>>, // None for a storage
    kids: Vec<usize>,
}

/// CFB name order: shorter first, then by upper-cased UTF-16 units.
fn cmp_names(a: &str, b: &str) -> std::cmp::Ordering {
    let ua: Vec<u16> = a.encode_utf16().collect();
    let ub: Vec<u16> = b.encode_utf16().collect();
    ua.len().cmp(&ub.len()).then_with(|| {
        let up = |u: &[u16]| -> Vec<u16> {
            String::from_utf16_lossy(u)
                .to_uppercase()
                .encode_utf16()
                .collect()
        };
        up(&ua).cmp(&up(&ub))
    })
}

/// Writes a version 3 Compound File (512-byte sectors) holding `streams`
/// (`path` with `/` between storage names).
pub fn write(streams: &[(&str, &[u8])]) -> Vec<u8> {
    // Build the storage tree.
    let mut nodes = vec![Node {
        name: "Root Entry".into(),
        data: None,
        kids: vec![],
    }];
    for (path, data) in streams {
        let mut cur = 0;
        let parts: Vec<&str> = path.split('/').collect();
        for (i, p) in parts.iter().enumerate() {
            let last = i + 1 == parts.len();
            let found = nodes[cur]
                .kids
                .iter()
                .copied()
                .find(|&k| nodes[k].name == *p);
            cur = match found {
                Some(k) => k,
                None => {
                    nodes.push(Node {
                        name: p.to_string(),
                        data: if last { Some(data.to_vec()) } else { None },
                        kids: vec![],
                    });
                    let k = nodes.len() - 1;
                    nodes[cur].kids.push(k);
                    k
                }
            };
        }
    }
    // Sector allocation.
    let pad = |v: &mut Vec<u8>, n: usize| v.resize(v.len().div_ceil(n) * n, 0);
    let mut ministream = Vec::new();
    let mut minifat: Vec<u32> = Vec::new();
    let mut start = vec![END; nodes.len()];
    let mut bigs: Vec<(usize, &[u8])> = Vec::new();
    for (k, n) in nodes.iter().enumerate() {
        let Some(d) = &n.data else { continue };
        if d.is_empty() {
            continue;
        }
        if d.len() < MINI_CUTOFF {
            let first = ministream.len() / 64;
            let count = d.len().div_ceil(64);
            start[k] = first as u32;
            for j in 0..count {
                minifat.push(if j + 1 < count {
                    (first + j + 1) as u32
                } else {
                    END
                });
            }
            ministream.extend_from_slice(d);
            pad(&mut ministream, 64);
        } else {
            bigs.push((k, d.as_slice()));
        }
    }
    let ndir = nodes.len().div_ceil(4);
    let nmfat = (minifat.len() * 4).div_ceil(512);
    let nms = ministream.len().div_ceil(512);
    let nbig: usize = bigs.iter().map(|(_, d)| d.len().div_ceil(512)).sum();
    let ndata = ndir + nmfat + nms + nbig;
    let (mut nfat, mut ndif) = (1usize, 0usize);
    loop {
        let need = (ndata + nfat + ndif).div_ceil(128);
        let dif = need.saturating_sub(109).div_ceil(127);
        if need == nfat && dif == ndif {
            break;
        }
        (nfat, ndif) = (need, dif);
    }
    let mut fat: Vec<u32> = Vec::with_capacity(nfat * 128);
    let mut alloc_chain = |count: usize| -> u32 {
        if count == 0 {
            return END;
        }
        let first = fat.len();
        for j in 0..count {
            fat.push(if j + 1 < count {
                (first + j + 1) as u32
            } else {
                END
            });
        }
        first as u32
    };
    let dir0 = alloc_chain(ndir);
    let mfat0 = alloc_chain(nmfat);
    let ms0 = alloc_chain(nms);
    for (k, d) in &bigs {
        start[*k] = alloc_chain(d.len().div_ceil(512));
    }
    let fat0 = fat.len();
    fat.extend(std::iter::repeat_n(FATSECT, nfat));
    let dif_start = fat.len();
    fat.extend(std::iter::repeat_n(DIFSECT, ndif));
    fat.resize(nfat * 128, FREE);

    // Directory: each storage's children as a balanced tree, colored so the
    // red-black rules hold (the deepest level red, everything else black).
    let mut left = vec![NOSTREAM; nodes.len()];
    let mut right = vec![NOSTREAM; nodes.len()];
    let mut child = vec![NOSTREAM; nodes.len()];
    let mut red = vec![false; nodes.len()];
    fn build(
        ids: &[usize],
        depth: usize,
        left: &mut [u32],
        right: &mut [u32],
        out_depth: &mut Vec<(usize, usize)>,
    ) -> u32 {
        if ids.is_empty() {
            return NOSTREAM;
        }
        let m = ids.len() / 2;
        let id = ids[m];
        out_depth.push((id, depth));
        left[id] = build(&ids[..m], depth + 1, left, right, out_depth);
        right[id] = build(&ids[m + 1..], depth + 1, left, right, out_depth);
        id as u32
    }
    for k in 0..nodes.len() {
        if nodes[k].kids.is_empty() {
            continue;
        }
        let mut ids = nodes[k].kids.clone();
        ids.sort_by(|&a, &b| cmp_names(&nodes[a].name, &nodes[b].name));
        let mut depths = Vec::new();
        child[k] = build(&ids, 0, &mut left, &mut right, &mut depths);
        let maxd = depths.iter().map(|d| d.1).max().unwrap_or(0);
        if maxd > 0 {
            for (id, d) in depths {
                red[id] = d == maxd;
            }
        }
    }
    let mut dir = Vec::with_capacity(ndir * 512);
    for (k, n) in nodes.iter().enumerate() {
        let mut e = [0u8; 128];
        let units: Vec<u16> = n.name.encode_utf16().take(31).collect();
        for (i, u) in units.iter().enumerate() {
            e[2 * i..2 * i + 2].copy_from_slice(&u.to_le_bytes());
        }
        e[64..66].copy_from_slice(&((units.len() as u16 + 1) * 2).to_le_bytes());
        e[66] = if k == 0 {
            5
        } else if n.data.is_some() {
            2
        } else {
            1
        };
        e[67] = if red[k] { 0 } else { 1 };
        e[68..72].copy_from_slice(&left[k].to_le_bytes());
        e[72..76].copy_from_slice(&right[k].to_le_bytes());
        e[76..80].copy_from_slice(&child[k].to_le_bytes());
        let (st, size) = if k == 0 {
            (
                if ministream.is_empty() { END } else { ms0 },
                ministream.len(),
            )
        } else {
            (
                if n.data.is_some() { start[k] } else { 0 },
                n.data.as_ref().map_or(0, Vec::len),
            )
        };
        e[116..120].copy_from_slice(&st.to_le_bytes());
        e[120..128].copy_from_slice(&(size as u64).to_le_bytes());
        dir.extend_from_slice(&e);
    }
    while dir.len() < ndir * 512 {
        let mut e = [0u8; 128];
        e[68..80].fill(0xff);
        dir.extend_from_slice(&e);
    }

    let mut out = Vec::with_capacity(512 * (1 + ndata + nfat + ndif));
    out.extend_from_slice(&MAGIC);
    out.extend_from_slice(&[0; 16]);
    for v in [0x3Eu16, 3, 0xFFFE, 9, 6] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.extend_from_slice(&[0; 6]);
    let first_dif = if ndif > 0 { dif_start as u32 } else { END };
    for v in [
        0u32,
        nfat as u32,
        dir0,
        0,
        MINI_CUTOFF as u32,
        if nmfat > 0 { mfat0 } else { END },
        nmfat as u32,
        first_dif,
        ndif as u32,
    ] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    let fat_ids: Vec<u32> = (fat0..fat0 + nfat).map(|i| i as u32).collect();
    for i in 0..109 {
        out.extend_from_slice(&fat_ids.get(i).copied().unwrap_or(FREE).to_le_bytes());
    }
    out.extend_from_slice(&dir);
    let mut mf: Vec<u8> = minifat.iter().flat_map(|x| x.to_le_bytes()).collect();
    while mf.len() < nmfat * 512 {
        mf.extend_from_slice(&FREE.to_le_bytes());
    }
    out.extend_from_slice(&mf);
    let mut ms = ministream.clone();
    pad(&mut ms, 512);
    out.extend_from_slice(&ms);
    for (_, d) in &bigs {
        let mut v = d.to_vec();
        pad(&mut v, 512);
        out.extend_from_slice(&v);
    }
    for x in &fat {
        out.extend_from_slice(&x.to_le_bytes());
    }
    let rest: Vec<u32> = fat_ids.iter().skip(109).copied().collect();
    for (j, c) in rest.chunks(127).enumerate() {
        for i in 0..127 {
            out.extend_from_slice(&c.get(i).copied().unwrap_or(FREE).to_le_bytes());
        }
        let next = if j + 1 < ndif {
            (dif_start + j + 1) as u32
        } else {
            END
        };
        out.extend_from_slice(&next.to_le_bytes());
    }
    out
}
