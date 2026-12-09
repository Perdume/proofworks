//! The organised layout: a new name and folder for every photo and video,
//! exact and near duplicates, and the list (`정리 목록.csv`) that goes into
//! the ZIP.
//!
//! Names are `YYYY-MM-DD_HHMMSS.ext` from the local capture time. Files taken
//! in the same second get `_2`, `_3`, ... in the order of their milliseconds,
//! then of their original paths, so the same folder always gives the same
//! names. Files with the same name stem in the same folder (an iPhone Live
//! Photo `IMG_0005.HEIC` + `IMG_0005.MOV`, a raw + JPEG pair) keep sharing a
//! stem. Files that are byte for byte the same (same size and SHA-256) are
//! copied once unless the person keeps more; near duplicates are only grouped
//! for the person to choose.

use std::collections::{BTreeMap, HashMap};

use crate::dhash::{self, Hashes};
use crate::probe::{Kind, Source, When, base_name};

/// How copies are put into folders.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Folders {
    /// All in one folder.
    Flat,
    /// `2026/`.
    Year,
    /// `2026/03/` (default).
    Month,
    /// `2026/03/02/`.
    Day,
}

impl Folders {
    /// Parse `flat`, `year`, `month`, `day`.
    pub fn parse(s: &str) -> Option<Folders> {
        Some(match s {
            "flat" | "none" => Folders::Flat,
            "year" => Folders::Year,
            "month" => Folders::Month,
            "day" => Folders::Day,
            _ => return None,
        })
    }
}

/// Options of [`plan`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    /// Folder layout.
    pub folders: Folders,
    /// Copy only one of each set of identical files.
    pub one_of_identical: bool,
    /// Near-duplicate threshold in dHash bits (0..=64); `None` turns grouping off.
    pub near: Option<u32>,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            folders: Folders::Month,
            one_of_identical: true,
            near: Some(DEFAULT_NEAR),
        }
    }
}

/// Default near-duplicate threshold, in bits out of 64 on the bits both
/// pictures are sure about (`dhash::distance`). In the fixture album a
/// half-size re-saved copy and an upright re-save of a photo stored sideways
/// sit at 0, a copy lying on its side at 0 + the turn penalty (4); the closest
/// two different photos at 15. `tests/golden.rs` keeps a margin of 2 bits
/// inside and twice the threshold outside, and the browser test checks that
/// the page's own decoding gives the same sets.
pub const DEFAULT_NEAR: u32 = 7;

/// The folder for files without any time (no metadata, no time in the name,
/// no modified time).
pub const UNDATED: &str = "날짜 모름";

/// One file to place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    /// Path as dropped (`/`-separated, relative to what was dropped).
    pub path: String,
    /// Size in bytes.
    pub size: u64,
    /// SHA-256, lower-case hex (empty when not known).
    pub sha256: String,
    /// Photo, video or other.
    pub kind: Kind,
    /// Extension for the copy (from [`crate::probe::out_ext`]).
    pub ext: String,
    /// Capture time (from [`crate::probe::decide`]).
    pub when: Option<When>,
    /// The person's choice: `Some(true)` keep, `Some(false)` leave out.
    pub keep: Option<bool>,
    /// dHash of the decoded photo, when the page could decode it.
    pub dhash: Option<Hashes>,
    /// Pixel count of the decoded photo (picks the suggested copy in a near group).
    pub pixels: u64,
    /// Camera (make and model), for the list.
    pub camera: Option<String>,
}

/// Why a file is or is not copied.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// Copied.
    Kept,
    /// Copied because the person kept it (an identical copy, or put back).
    KeptByUser,
    /// Identical to the given item, which is copied instead.
    Identical(usize),
    /// Left out by the person.
    LeftOut,
    /// Not a photo or a video.
    NotMedia,
}

impl Why {
    /// Name used in JSON.
    pub fn name(self) -> &'static str {
        match self {
            Why::Kept => "kept",
            Why::KeptByUser => "kept_by_user",
            Why::Identical(_) => "identical",
            Why::LeftOut => "left_out",
            Why::NotMedia => "not_media",
        }
    }
}

/// Where one file goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placed {
    /// Path of the copy, `/`-separated; `None` when not copied.
    pub path: Option<String>,
    /// Why (not) copied.
    pub why: Why,
    /// Index into [`Plan::identical`].
    pub identical: Option<usize>,
    /// Index into [`Plan::near`].
    pub near: Option<usize>,
    /// The suggested one to keep in its near group (most pixels, then largest).
    pub best: bool,
    /// Shares its name stem with other files of the same moment (Live Photo, raw + JPEG).
    pub paired: bool,
}

/// The whole layout.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    /// One entry per input item, same order.
    pub items: Vec<Placed>,
    /// Sets of identical files (two or more), each listed best first, sets in
    /// the path order of their first members.
    pub identical: Vec<Vec<usize>>,
    /// Sets of near duplicates (two or more different files), members and sets
    /// in path order.
    pub near: Vec<Vec<usize>>,
}

fn rank(it: &Item) -> u8 {
    it.when.map_or(99, |w| w.source.rank())
}

fn dir_of(p: &str) -> &str {
    match p.rfind('/') {
        Some(i) => &p[..i],
        None => "",
    }
}

fn stem_of(p: &str) -> &str {
    let b = base_name(p);
    match b.rfind('.') {
        Some(i) if i > 0 => &b[..i],
        _ => b,
    }
}

/// A file name part safe on Windows, macOS and Linux.
pub fn safe_part(s: &str) -> String {
    let mut o: String = s
        .chars()
        .map(|c| {
            if c < ' '
                || matches!(
                    c,
                    '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\u{7f}'
                )
            {
                '_'
            } else {
                c
            }
        })
        .collect();
    while o.ends_with(['.', ' ']) {
        o.pop();
    }
    if o.is_empty() {
        o.push('_');
    }
    o
}

struct Dsu(Vec<usize>);
impl Dsu {
    fn find(&mut self, x: usize) -> usize {
        let mut r = x;
        while self.0[r] != r {
            r = self.0[r];
        }
        let mut x = x;
        while self.0[x] != r {
            let n = self.0[x];
            self.0[x] = r;
            x = n;
        }
        r
    }
    fn union(&mut self, a: usize, b: usize) {
        let (a, b) = (self.find(a), self.find(b));
        if a != b {
            // the smaller index is the root: the result does not depend on the pair order
            let (lo, hi) = if a < b { (a, b) } else { (b, a) };
            self.0[hi] = lo;
        }
    }
}

/// Place every item.
pub fn plan(items: &[Item], o: &Options) -> Plan {
    let n = items.len();
    let pref = |i: usize| (rank(&items[i]), items[i].path.as_str(), i);
    let mut placed: Vec<Placed> = (0..n)
        .map(|_| Placed {
            path: None,
            why: Why::Kept,
            identical: None,
            near: None,
            best: false,
            paired: false,
        })
        .collect();

    // identical files
    let mut by_content: BTreeMap<(u64, &str), Vec<usize>> = BTreeMap::new();
    for (i, it) in items.iter().enumerate() {
        if it.kind != Kind::Other && !it.sha256.is_empty() {
            by_content
                .entry((it.size, it.sha256.as_str()))
                .or_default()
                .push(i);
        }
    }
    let mut identical: Vec<Vec<usize>> = by_content.into_values().filter(|g| g.len() > 1).collect();
    for g in &mut identical {
        g.sort_by_key(|&i| pref(i));
    }
    // sets in the order of their best member's path: the answer does not depend on the input order
    identical
        .sort_by(|a, b| (items[a[0]].path.as_str(), a[0]).cmp(&(items[b[0]].path.as_str(), b[0])));
    for (k, g) in identical.iter().enumerate() {
        for &i in g {
            placed[i].identical = Some(k);
        }
    }

    // keep or leave out
    for (i, it) in items.iter().enumerate() {
        placed[i].why = if it.kind == Kind::Other {
            Why::NotMedia
        } else if let Some(k) = it.keep {
            if k { Why::KeptByUser } else { Why::LeftOut }
        } else {
            match placed[i].identical.map(|k| identical[k][0]) {
                Some(first) if first != i && o.one_of_identical => Why::Identical(first),
                _ => Why::Kept,
            }
        };
    }

    // near duplicates among photos, one representative per identical set
    let mut near: Vec<Vec<usize>> = Vec::new();
    if let Some(t) = o.near {
        let reps: Vec<usize> = (0..n)
            .filter(|&i| items[i].kind == Kind::Photo && items[i].dhash.is_some())
            .filter(|&i| placed[i].identical.is_none_or(|k| identical[k][0] == i))
            .collect();
        let mut dsu = Dsu((0..n).collect());
        let hs: Vec<dhash::Hashes> = reps
            .iter()
            .map(|&i| *items[i].dhash.as_ref().unwrap())
            .collect();
        for (a, ha) in hs.iter().enumerate() {
            for (b, hb) in hs.iter().enumerate().skip(a + 1) {
                if dhash::within(ha, hb, t) {
                    dsu.union(reps[a], reps[b]);
                }
            }
        }
        let mut sets: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for &i in &reps {
            let r = dsu.find(i);
            sets.entry(r).or_default().push(i);
        }
        near = sets.into_values().filter(|s| s.len() > 1).collect();
        for s in &mut near {
            s.sort_by(|&a, &b| (items[a].path.as_str(), a).cmp(&(items[b].path.as_str(), b)));
        }
        near.sort_by(|a, b| {
            (items[a[0]].path.as_str(), a[0]).cmp(&(items[b[0]].path.as_str(), b[0]))
        });
        for (k, s) in near.iter().enumerate() {
            // most pixels, then largest file, then the first path
            let best = *s
                .iter()
                .max_by(|&&a, &&b| {
                    (items[a].pixels, items[a].size)
                        .cmp(&(items[b].pixels, items[b].size))
                        .then_with(|| items[b].path.cmp(&items[a].path))
                })
                .unwrap();
            for &i in s {
                placed[i].near = Some(k);
                placed[i].best = i == best;
            }
        }
    }

    // naming units: files sharing a stem in a folder, or single files
    let kept: Vec<usize> = (0..n)
        .filter(|&i| matches!(placed[i].why, Why::Kept | Why::KeptByUser))
        .collect();
    let mut by_stem: BTreeMap<(String, String), Vec<usize>> = BTreeMap::new();
    for &i in &kept {
        let p = &items[i].path;
        by_stem
            .entry((dir_of(p).to_lowercase(), stem_of(p).to_lowercase()))
            .or_default()
            .push(i);
    }
    let mut units: Vec<Vec<usize>> = Vec::new();
    for (_, mut g) in by_stem {
        g.sort_by_key(|&i| pref(i));
        let mut unit: Vec<usize> = Vec::new();
        for i in g {
            if unit.iter().any(|&j| items[j].ext == items[i].ext) {
                units.push(vec![i]);
            } else {
                unit.push(i);
            }
        }
        units.push(unit);
    }
    // the unit's time is its best member's (the photo of a Live Photo)
    let lead = |u: &Vec<usize>| u[0];
    let mut by_name: HashMap<(String, String), Vec<usize>> = HashMap::new();
    for (k, u) in units.iter().enumerate() {
        let it = &items[lead(u)];
        let key = match it.when {
            Some(w) => {
                let a = w.at;
                let folder = match o.folders {
                    Folders::Flat => String::new(),
                    Folders::Year => format!("{:04}", a.year),
                    Folders::Month => format!("{:04}/{:02}", a.year, a.month),
                    Folders::Day => format!("{:04}/{:02}/{:02}", a.year, a.month, a.day),
                };
                let base = format!(
                    "{:04}-{:02}-{:02}_{:02}{:02}{:02}",
                    a.year, a.month, a.day, a.hour, a.minute, a.second
                );
                (folder, base)
            }
            None => (
                UNDATED.to_string(),
                safe_part(stem_of(&it.path)).to_lowercase(),
            ),
        };
        by_name.entry(key).or_default().push(k);
    }
    let mut keys: Vec<_> = by_name.into_iter().collect();
    keys.sort();
    for ((folder, base), mut us) in keys {
        us.sort_by_key(|&k| {
            let it = &items[lead(&units[k])];
            (
                it.when.and_then(|w| w.ms).unwrap_or(1000),
                rank(it),
                it.path.clone(),
                lead(&units[k]),
            )
        });
        for (s, &k) in us.iter().enumerate() {
            let suffix = if s == 0 {
                String::new()
            } else {
                format!("_{}", s + 1)
            };
            let paired = units[k].len() > 1;
            let first = &items[lead(&units[k])];
            // undated files keep their own stem (the key above only groups them case-blind)
            let stem = if first.when.is_some() {
                base.clone()
            } else {
                safe_part(stem_of(&first.path))
            };
            for &i in &units[k] {
                let ext = &items[i].ext;
                let file = if ext.is_empty() {
                    format!("{stem}{suffix}")
                } else {
                    format!("{stem}{suffix}.{ext}")
                };
                placed[i].path = Some(if folder.is_empty() {
                    file
                } else {
                    format!("{folder}/{file}")
                });
                placed[i].paired = paired;
            }
        }
    }
    Plan {
        items: placed,
        identical,
        near,
    }
}

fn csv_field(out: &mut String, s: &str) {
    let s = if s.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        format!("'{s}")
    } else {
        s.to_string()
    };
    if s.contains([',', '"', '\r', '\n']) {
        out.push('"');
        out.push_str(&s.replace('"', "\"\""));
        out.push('"');
    } else {
        out.push_str(&s);
    }
}

/// `정리 목록.csv`: one row per dropped file, UTF-8 with a byte-order mark so
/// Excel opens it as UTF-8.
pub fn manifest(items: &[Item], p: &Plan) -> String {
    let mut s = String::from(
        "\u{feff}원본,정리된 이름,찍은 시각,시각 근거,기종,크기(바이트),SHA-256,결과,비슷한 사진 묶음\r\n",
    );
    for (i, (it, pl)) in items.iter().zip(&p.items).enumerate() {
        let _ = i;
        let row: [String; 9] = [
            it.path.clone(),
            pl.path.clone().unwrap_or_default(),
            it.when.map(|w| w.at.display()).unwrap_or_default(),
            it.when
                .map(|w| source_text(w.source).to_string())
                .unwrap_or_else(|| "없음".into()),
            it.camera.clone().unwrap_or_default(),
            it.size.to_string(),
            it.sha256.clone(),
            match pl.why {
                Why::Kept => "정리함".into(),
                Why::KeptByUser => "정리함(직접 남김)".into(),
                Why::Identical(j) => format!("같은 파일이라 뺌 → {}", items[j].path),
                Why::LeftOut => "직접 뺌".into(),
                Why::NotMedia => "사진·동영상이 아니라 뺌".into(),
            },
            pl.near.map(|k| (k + 1).to_string()).unwrap_or_default(),
        ];
        for (k, f) in row.iter().enumerate() {
            if k > 0 {
                s.push(',');
            }
            csv_field(&mut s, f);
        }
        s.push_str("\r\n");
    }
    s
}

/// Korean label of a time source, as the page shows it.
pub fn source_text(s: Source) -> &'static str {
    match s {
        Source::Exif(crate::exif::TakenTag::Xmp) => "사진 정보(XMP)",
        Source::Exif(_) => "사진 정보(EXIF)",
        Source::QuickTime | Source::UserData => "동영상 정보",
        Source::Mvhd => "동영상 정보(UTC)",
        Source::FileName => "파일 이름",
        Source::Modified => "수정한 시각",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::exif::TakenTag;
    use crate::when::DateTime;

    fn when(s: &str, ms: Option<u16>, source: Source) -> Option<When> {
        Some(When {
            at: DateTime::parse_display(s).unwrap(),
            ms,
            offset: None,
            source,
        })
    }
    fn item(path: &str, sha: &str, w: Option<When>) -> Item {
        Item {
            path: path.into(),
            size: 10,
            sha256: sha.into(),
            kind: if path.ends_with(".mov") || path.ends_with(".MOV") {
                Kind::Video
            } else {
                Kind::Photo
            },
            ext: crate::probe::extension(path).replace("jpeg", "jpg"),
            when: w,
            keep: None,
            dhash: None,
            pixels: 0,
            camera: None,
        }
    }
    const EXIF: Source = Source::Exif(TakenTag::DateTimeOriginal);

    #[test]
    fn same_second_suffixes_follow_milliseconds_then_paths() {
        let items = vec![
            item(
                "b/IMG_0003.jpg",
                "c",
                when("2026-03-02 14:30:15", None, EXIF),
            ),
            item(
                "a/IMG_0002.jpg",
                "b",
                when("2026-03-02 14:30:15", Some(480), EXIF),
            ),
            item(
                "a/IMG_0001.jpg",
                "a",
                when("2026-03-02 14:30:15", Some(120), EXIF),
            ),
            item(
                "a/IMG_0004.jpg",
                "d",
                when("2026-03-02 14:30:16", None, EXIF),
            ),
        ];
        let p = plan(&items, &Options::default());
        let names: Vec<_> = p.items.iter().map(|x| x.path.clone().unwrap()).collect();
        assert_eq!(
            names,
            [
                "2026/03/2026-03-02_143015_3.jpg",
                "2026/03/2026-03-02_143015_2.jpg",
                "2026/03/2026-03-02_143015.jpg",
                "2026/03/2026-03-02_143016.jpg"
            ]
        );
        // reversing the input gives the same names
        let mut rev = items.clone();
        rev.reverse();
        let mut back: Vec<_> = plan(&rev, &Options::default())
            .items
            .iter()
            .map(|x| x.path.clone().unwrap())
            .collect();
        back.reverse();
        assert_eq!(back, names);
    }

    #[test]
    fn identical_files_live_photos_and_undated() {
        let mut items = vec![
            item(
                "phone/IMG_0001.jpg",
                "aa",
                when("2026-03-02 14:30:15", Some(120), EXIF),
            ),
            item(
                "backup/IMG_0001 copy.jpg",
                "aa",
                when("2026-03-02 14:30:15", Some(120), EXIF),
            ),
            item(
                "phone/IMG_0005.HEIC",
                "h",
                when("2026-03-03 08:00:00", None, EXIF),
            ),
            item(
                "phone/IMG_0005.MOV",
                "m",
                when("2026-03-03 08:00:01", None, Source::QuickTime),
            ),
            item("scans/old photo.png", "p", None),
            item("scans/IMG_0001.AAE", "x", None),
        ];
        items[5].kind = Kind::Other;
        let p = plan(
            &items,
            &Options {
                folders: Folders::Year,
                ..Options::default()
            },
        );
        let names: Vec<_> = p.items.iter().map(|x| x.path.clone()).collect();
        assert_eq!(names[0], None);
        // the backup copy sorts first by path but has the same rank: it is the one kept
        assert_eq!(p.identical, vec![vec![1, 0]]);
        assert_eq!(p.items[0].why, Why::Identical(1));
        assert_eq!(names[1].as_deref(), Some("2026/2026-03-02_143015.jpg"));
        assert_eq!(names[2].as_deref(), Some("2026/2026-03-03_080000.heic"));
        assert_eq!(names[3].as_deref(), Some("2026/2026-03-03_080000.mov"));
        assert!(p.items[2].paired && p.items[3].paired);
        assert_eq!(names[4].as_deref(), Some("날짜 모름/old photo.png"));
        assert_eq!((names[5].as_deref(), p.items[5].why), (None, Why::NotMedia));
        // keeping both identical copies names the second one _2
        items[0].keep = Some(true);
        let p = plan(&items, &Options::default());
        assert_eq!(p.items[0].why, Why::KeptByUser);
        assert_eq!(
            p.items[0].path.as_deref(),
            Some("2026/03/2026-03-02_143015_2.jpg")
        );
        assert_eq!(
            p.items[1].path.as_deref(),
            Some("2026/03/2026-03-02_143015.jpg")
        );
        let csv = manifest(&items, &p);
        assert!(csv.starts_with("\u{feff}원본,"));
        assert!(csv.contains("scans/IMG_0001.AAE,,,없음,,10,x,사진·동영상이 아니라 뺌,\r\n"));
    }

    #[test]
    fn near_groups_are_union_closed_and_pick_the_largest() {
        let b = |x: u64| dhash::Bits {
            bits: x,
            sure: u64::MAX,
        };
        let h = |x: u64| {
            Some([
                b(x),
                b(x.rotate_left(1)),
                b(x.rotate_left(2)),
                b(x.rotate_left(3)),
            ])
        };
        let mut items: Vec<Item> = (0..5)
            .map(|k| {
                item(
                    &format!("p/{k}.jpg"),
                    &format!("s{k}"),
                    when("2026-01-01 00:00:00", None, EXIF),
                )
            })
            .collect();
        items[0].dhash = h(0);
        items[1].dhash = h(0b1111); // 4 bits from 0
        items[2].dhash = h(0xFF); // 4 bits from 1, 8 from 0
        items[3].dhash = h(u64::MAX); // far from everything
        items[4].dhash = h(0b111);
        items[2].pixels = 12_000_000;
        let p = plan(
            &items,
            &Options {
                near: Some(4),
                ..Options::default()
            },
        );
        assert_eq!(p.near, vec![vec![0, 1, 2, 4]]);
        assert!(p.items[2].best);
        assert_eq!(
            plan(
                &items,
                &Options {
                    near: None,
                    ..Options::default()
                }
            )
            .near,
            Vec::<Vec<usize>>::new()
        );
    }

    #[test]
    fn csv_quoting() {
        let mut s = String::new();
        csv_field(&mut s, "a,\"b\"");
        csv_field(&mut s, "=1+1");
        assert_eq!(s, "\"a,\"\"b\"\"\"'=1+1");
        assert_eq!(safe_part("a:b*?. "), "a_b__");
    }
}
