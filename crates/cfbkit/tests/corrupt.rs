//! Damaged files: every kind of damage the gate names is an error, never a panic,
//! and damage to one stream leaves the others readable.

mod common;
use cfbkit::{Builder, Cfb, Error, MAX_DEPTH, Part, write};
use common::*;

const END: u32 = 0xFFFF_FFFE;

/// Two large streams (A: 10 sectors, B: 9), two small ones (m: 2 mini sectors, n),
/// and a storage holding one stream.
fn base() -> Vec<u8> {
    let mut r = Rng(9);
    write(&[
        ("A", r.bytes(5000)),
        ("B", r.bytes(4500)),
        ("m", r.bytes(100)),
        ("n", r.bytes(30)),
        ("S/T", r.bytes(5000)),
    ])
    .unwrap()
    .into_iter()
    .collect::<Vec<u8>>()
}

/// The start sector field and size field offsets of the entry `name`.
fn fields(f: &[u8], name: &str) -> (usize, usize) {
    let m = Map::of(f);
    let o = m.dir_entry(m.id_of(f, name));
    (o + 116, o + 120)
}

fn start_of(f: &[u8], name: &str) -> u32 {
    u32at(f, fields(f, name).0)
}

fn damage_of(f: &[u8], path: &str) -> Option<Error> {
    let cfb = Cfb::open(f).expect("the structure is intact");
    let e = &cfb.entries()[cfb.find(path).unwrap()];
    assert_eq!(cfb.read(path).err(), e.damage());
    e.damage()
}

fn others_read(f: &[u8], skip: &[&str]) {
    let cfb = Cfb::open(f).unwrap();
    for (p, _) in cfb.streams() {
        if !skip.contains(&p.as_str()) {
            cfb.read(&p).unwrap_or_else(|e| panic!("{p}: {e}"));
        }
    }
}

#[test]
fn stream_chains() {
    let f = base();
    let m = Map::of(&f);
    let a0 = start_of(&f, "A");
    let a1 = m.fat[a0 as usize];

    // A loop: A's second sector leads back to its first.
    let mut g = f.clone();
    set32(&mut g, m.fat_entry(a1), a0);
    assert_eq!(damage_of(&g, "A"), Some(Error::Loop(Part::Stream)));
    others_read(&g, &["A"]);

    // Out of range: a next sector far past the end of the file.
    let mut g = f.clone();
    set32(&mut g, m.fat_entry(a0), 0x00FF_0000);
    assert_eq!(damage_of(&g, "A"), Some(Error::OutOfRange(Part::Stream)));

    // A chain ending early, and a size larger than the chain (a false size).
    let mut g = f.clone();
    set32(&mut g, m.fat_entry(a0), END);
    assert_eq!(damage_of(&g, "A"), Some(Error::Short(Part::Stream)));
    let mut g = f.clone();
    set32(&mut g, fields(&f, "A").1, 0xFFFF_FFF0);
    assert_eq!(damage_of(&g, "A"), Some(Error::Short(Part::Stream)), "no 4 GB allocation either");

    // Overlap: B starts where A does; both are refused.
    let mut g = f.clone();
    set32(&mut g, fields(&f, "B").0, a0);
    assert_eq!(damage_of(&g, "B"), Some(Error::Overlap(Part::Stream)));
    assert_eq!(damage_of(&g, "A"), Some(Error::Overlap(Part::Stream)));
    others_read(&g, &["A", "B"]);
    assert_eq!(cfbkit::read_all(&g).err(), Some(Error::Overlap(Part::Stream)));
    assert_eq!(cfbkit::rewrite(&g).err(), Some(Error::Overlap(Part::Stream)));

    // Overlap with the directory or the FAT.
    let mut g = f.clone();
    set32(&mut g, fields(&f, "B").0, m.dir_secs[0]);
    assert_eq!(damage_of(&g, "B"), Some(Error::Overlap(Part::Stream)));
    let mut g = f.clone();
    set32(&mut g, fields(&f, "B").0, m.fat_secs[0]);
    assert_eq!(damage_of(&g, "B"), Some(Error::Overlap(Part::Stream)));
    println!(
        "corrupt: stream loop, out of range, short chain, false size, overlap (stream/stream, stream/directory, stream/FAT)"
    );
}

#[test]
fn mini_chains() {
    let f = base();
    let mf0 = u32at(&f, 60) as usize;
    let mfat = |s: u32| (mf0 + 1) * 512 + 4 * s as usize;
    let m0 = start_of(&f, "m");
    let mut g = f.clone();
    set32(&mut g, mfat(m0 + 1), m0);
    // m has two mini sectors; its second now points back, but only two are read.
    assert_eq!(damage_of(&g, "m"), None);
    let mut g = f.clone();
    set32(&mut g, mfat(m0), m0);
    assert_eq!(damage_of(&g, "m"), Some(Error::Loop(Part::Stream)));
    let mut g = f.clone();
    set32(&mut g, mfat(m0), 5000);
    assert_eq!(damage_of(&g, "m"), Some(Error::OutOfRange(Part::Stream)));
    let mut g = f.clone();
    set32(&mut g, fields(&f, "n").0, m0);
    assert_eq!(damage_of(&g, "n"), Some(Error::Overlap(Part::Stream)));
    assert_eq!(damage_of(&g, "m"), Some(Error::Overlap(Part::Stream)));
    // A false mini stream size spoils the small streams only.
    let mut g = f.clone();
    let m = Map::of(&f);
    set32(&mut g, m.dir_entry(0) + 120, 0x0FFF_FFC0);
    assert_eq!(damage_of(&g, "m"), Some(Error::Short(Part::MiniStream)));
    others_read(&g, &["m", "n"]);
    // A mini FAT chain that loops.
    let mut g = f.clone();
    let mf0 = u32at(&f, 60);
    set32(&mut g, m.fat_entry(mf0), mf0);
    assert_eq!(damage_of(&g, "n"), Some(Error::Loop(Part::MiniFat)));
    println!("corrupt: mini chain loop, out of range, overlap, false mini stream size, mini FAT loop");
}

#[test]
fn structure() {
    let f = base();
    let m = Map::of(&f);
    let open = |g: &[u8]| Cfb::open(g).err();
    assert_eq!(open(&[]), Some(Error::NotCfb));
    assert_eq!(open(b"PK\x03\x04 a zip file"), Some(Error::NotCfb));
    assert!(matches!(open(&f[..300]), Some(Error::BadHeader(_))));
    let mut g = f.clone();
    g[30] = 10;
    assert!(matches!(open(&g), Some(Error::BadHeader(_))), "sector shift 10");
    let mut g = f.clone();
    g[32] = 7;
    assert!(matches!(open(&g), Some(Error::BadHeader(_))), "mini sector shift 7");
    let mut g = f.clone();
    set32(&mut g, 44, 0x7FFF_FFFF);
    assert!(matches!(open(&g), Some(Error::BadHeader(_))), "FAT count");
    let mut g = f.clone();
    set32(&mut g, 76, 0x00FF_FFFF);
    assert_eq!(open(&g), Some(Error::OutOfRange(Part::Fat)));
    let mut g = f.clone();
    set32(&mut g, 48, m.fat_secs[0]);
    assert_eq!(open(&g), Some(Error::Overlap(Part::Directory)), "directory inside the FAT");
    let mut g = f.clone();
    set32(&mut g, m.fat_entry(m.dir_secs[0]), m.dir_secs[0]);
    assert_eq!(open(&g), Some(Error::Loop(Part::Directory)));
    let mut g = f.clone();
    set32(&mut g, 48, 0x00FF_0000);
    assert_eq!(open(&g), Some(Error::OutOfRange(Part::Directory)));

    // Directory tree damage.
    let d = |id: usize| m.dir_entry(id);
    let id_a = m.id_of(&f, "A");
    let mut g = f.clone();
    g[d(0) + 66] = 1;
    assert!(matches!(open(&g), Some(Error::BadDirectory(_))), "root is not type 5");
    let mut g = f.clone();
    set32(&mut g, d(id_a) + 72, id_a as u32);
    assert!(matches!(open(&g), Some(Error::BadDirectory(_))), "sibling loop");
    let mut g = f.clone();
    set32(&mut g, d(id_a) + 68, 0);
    assert!(matches!(open(&g), Some(Error::BadDirectory(_))), "sibling is the root");
    let mut g = f.clone();
    set32(&mut g, d(id_a) + 72, 1_000_000);
    assert!(matches!(open(&g), Some(Error::BadDirectory(_))), "sibling past the directory");
    let mut g = f.clone();
    g[d(id_a) + 64] = 66;
    assert!(matches!(open(&g), Some(Error::BadDirectory(_))), "name length 66");
    let mut g = f.clone();
    g[d(id_a) + 66] = 5;
    assert!(matches!(open(&g), Some(Error::BadDirectory(_))), "second root");
    let mut g = f.clone();
    g[d(id_a)] = b'/';
    assert!(matches!(open(&g), Some(Error::BadDirectory(_))), "'/' in a name");
    let mut g = f.clone();
    let id_b = m.id_of(&f, "B");
    g[d(id_b)] = b'A';
    assert!(matches!(open(&g), Some(Error::BadDirectory(_))), "two entries named A");
    // An unallocated entry in the tree is skipped, its siblings still read.
    let mut g = f.clone();
    g[d(m.id_of(&f, "n")) + 66] = 0;
    let cfb = Cfb::open(&g).unwrap();
    assert!(cfb.find("n").is_none() && cfb.find("A").is_some());
    println!(
        "corrupt: header fields, FAT out of range, directory overlap/loop/range, tree loops, bad names, duplicates"
    );
}

#[test]
fn difat_chain() {
    let mut r = Rng(4);
    let f = write(&[("Big", r.bytes(16_000_000))]).unwrap();
    let dif0 = u32at(&f, 68);
    assert!(u32at(&f, 72) >= 2);
    let next = (dif0 as usize + 1) * 512 + 508;
    let mut g = f.clone();
    set32(&mut g, next, dif0);
    assert_eq!(Cfb::open(&g).err(), Some(Error::Loop(Part::Difat)));
    let mut g = f.clone();
    set32(&mut g, next, END);
    assert_eq!(Cfb::open(&g).err(), Some(Error::Short(Part::Difat)));
    let mut g = f.clone();
    set32(&mut g, next, 0x00FF_FFFF);
    assert_eq!(Cfb::open(&g).err(), Some(Error::OutOfRange(Part::Difat)));
    let mut g = f.clone();
    set32(&mut g, 68, 0);
    assert_eq!(Cfb::open(&g).err(), Some(Error::Overlap(Part::Difat)), "DIFAT on a FAT sector");
    println!("corrupt: DIFAT loop, early end, out of range, overlap with the FAT");
}

#[test]
fn tolerated() {
    let mut r = Rng(5);
    let data = r.bytes(5000);
    let f = write(&[("tail", data.clone()), ("x", vec![1, 2, 3])]).unwrap();
    // The last sector cut short after the stream's last byte (seen in real files).
    let cut = f.len() - 512 + (5000 % 512);
    let cfb = Cfb::open(&f[..cut]).unwrap();
    assert_eq!(cfb.read("tail").unwrap(), data);
    assert_eq!(Cfb::open(&f[..cut - 1]).unwrap().read("tail").err(), Some(Error::Short(Part::Stream)));
    // Old writers left junk in the high half of version 3 sizes.
    let mut g = f.clone();
    let (_, size) = fields(&f, "tail");
    set32(&mut g, size + 4, 0xDEAD_BEEF);
    assert_eq!(Cfb::open(&g).unwrap().read("tail").unwrap(), data);
    // Letter case in a lookup.
    assert_eq!(Cfb::open(&f).unwrap().read("TAIL").unwrap(), data);
    assert_eq!(Cfb::open(&f).unwrap().read("tail/x").err(), Some(Error::NotFound));
    assert_eq!(Cfb::open(&f).unwrap().read("").err(), Some(Error::NotAStream));
    println!("corrupt: cut last sector, junk high size bits, case-insensitive lookup tolerated");
}

#[test]
fn depth() {
    let deep: Vec<String> = (0..MAX_DEPTH).map(|i| format!("d{i}")).collect();
    let path = deep.join("/");
    let f = write(&[(path.as_str(), &b"deep"[..])]).unwrap();
    assert_eq!(Cfb::open(&f).unwrap().read(&path).unwrap(), b"deep");
    let too = format!("{path}/x");
    assert!(matches!(write(&[(too.as_str(), &b"x"[..])]), Err(Error::BadName(_))));
    // A file nested one deeper (made by renaming the stream into a storage) is refused.
    let mut b = Builder::new();
    b.stream(&path, b"x");
    let mut g = b.finish().unwrap();
    let m = Map::of(&g);
    let id = m.id_of(&g, &format!("d{}", MAX_DEPTH - 1));
    let o = m.dir_entry(id);
    g[o + 66] = 1;
    set32(&mut g, o + 76, 0); // its child: the root, which is a loop anyway
    assert!(Cfb::open(&g).is_err());
    println!("corrupt: {MAX_DEPTH} names deep reads and writes, one more is refused");
}
