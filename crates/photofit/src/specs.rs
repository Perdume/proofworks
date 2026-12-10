//! Photo specs (`specs.tsv`, the one data file) and the arithmetic behind them:
//! centimetres and DPI to pixels, pixels back to centimetres, the head-size guide
//! as fractions of the photo height, and the upload size limit in bytes.
//!
//! Lengths are kept in tenths of a millimetre (`mm10`) so that every spec in the
//! table is exact and the pixel count is one integer rounding:
//! `px = round(mm10 × dpi / 254)` (25.4 mm to the inch), halves rounded up.

/// The spec table, verbatim (tab-separated, `#` comments).
pub const TABLE: &str = include_str!("specs.tsv");

/// Head-size guide, in tenths of a millimetre from the top edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Guide {
    /// Where the top of the head (정수리) goes.
    pub top: u32,
    /// Shortest allowed top-of-head-to-chin length.
    pub head_min: u32,
    /// Longest allowed top-of-head-to-chin length.
    pub head_max: u32,
    /// `official` (the numbers are the rule) or `advice` (a reference line).
    pub kind: &'static str,
}

/// One row of `specs.tsv`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Spec {
    /// Stable id (`passport`, `idcard`, ...).
    pub id: &'static str,
    /// Korean name.
    pub name: &'static str,
    /// Print width, tenths of a millimetre.
    pub w_mm10: u32,
    /// Print height, tenths of a millimetre.
    pub h_mm10: u32,
    /// Pixel width.
    pub w: u32,
    /// Pixel height.
    pub h: u32,
    /// Resolution written into the file.
    pub dpi: u32,
    /// Default upload limit in KB (1 KB = 1000 bytes).
    pub kb: u32,
    /// Head guide, when the spec has one.
    pub guide: Option<Guide>,
    /// What the rule says, in Korean.
    pub rule: &'static str,
    /// Where the numbers come from.
    pub source: &'static str,
}

/// Parse a length in millimetres with at most one decimal (`35`, `3.5`, `50.8`) into tenths.
pub fn parse_mm10(s: &str) -> Option<u32> {
    let (i, f) = match s.split_once('.') {
        Some((i, f)) => (i, f),
        None => (s, ""),
    };
    if i.is_empty()
        || i.len() > 5
        || f.len() > 1
        || !i.bytes().all(|b| b.is_ascii_digit())
        || !f.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let i: u32 = i.parse().ok()?;
    let f: u32 = if f.is_empty() { 0 } else { f.parse().ok()? };
    Some(i * 10 + f)
}

/// Pixels for a printed length: `round(mm10 × dpi / 254)`, halves up.
pub fn mm10_to_px(mm10: u32, dpi: u32) -> u32 {
    ((mm10 as u64 * dpi as u64 * 2 + 254) / 508) as u32
}

/// Printed length of a pixel count, in tenths of a millimetre, rounded.
pub fn px_to_mm10(px: u32, dpi: u32) -> u32 {
    if dpi == 0 {
        return 0;
    }
    ((px as u64 * 254 * 2 + dpi as u64) / (2 * dpi as u64)) as u32
}

/// `35` → `"3.5"`, `300` → `"30"`, `508` → `"5.08"` (centimetres from tenths of a millimetre).
pub fn cm_text(mm10: u32) -> String {
    let whole = mm10 / 100;
    let rest = mm10 % 100;
    if rest == 0 {
        format!("{whole}")
    } else if rest % 10 == 0 {
        format!("{whole}.{}", rest / 10)
    } else {
        format!("{whole}.{rest:02}")
    }
}

fn parse_row(line: &'static str) -> Result<Spec, String> {
    let c: Vec<&'static str> = line.split('\t').collect();
    if c.len() != 14 {
        return Err(format!("specs.tsv: {} columns in {line:?}", c.len()));
    }
    let mm = |k: usize| parse_mm10(c[k]).ok_or(format!("specs.tsv: bad length {:?} in {}", c[k], c[0]));
    let int = |k: usize| c[k].parse::<u32>().map_err(|_| format!("specs.tsv: bad number {:?} in {}", c[k], c[0]));
    let (w_mm10, h_mm10, dpi) = (mm(2)?, mm(3)?, int(6)?);
    let (wp, hp) = (int(4)?, int(5)?);
    let w = if wp > 0 { wp } else { mm10_to_px(w_mm10, dpi) };
    let h = if hp > 0 { hp } else { mm10_to_px(h_mm10, dpi) };
    let guide = match c[11] {
        "none" => None,
        k @ ("official" | "advice") => {
            let g = Guide { top: mm(8)?, head_min: mm(9)?, head_max: mm(10)?, kind: k };
            if g.head_min == 0 || g.head_min > g.head_max || g.top + g.head_max > h_mm10 {
                return Err(format!("specs.tsv: guide does not fit the photo in {}", c[0]));
            }
            Some(g)
        }
        k => return Err(format!("specs.tsv: guide {k:?} in {}", c[0])),
    };
    if w == 0 || h == 0 || dpi == 0 {
        return Err(format!("specs.tsv: empty size in {}", c[0]));
    }
    Ok(Spec { id: c[0], name: c[1], w_mm10, h_mm10, w, h, dpi, kb: int(7)?, guide, rule: c[12], source: c[13] })
}

/// Every spec, in table order. Panics only if `specs.tsv` itself is malformed,
/// which the unit tests rule out.
pub fn all() -> Vec<Spec> {
    try_all().expect("specs.tsv")
}

/// [`all`], with the parse error instead of a panic.
pub fn try_all() -> Result<Vec<Spec>, String> {
    let mut v: Vec<Spec> = Vec::new();
    for line in TABLE.lines().filter(|l| !l.is_empty() && !l.starts_with('#')).skip(1) {
        let s = parse_row(line)?;
        if v.iter().any(|x| x.id == s.id) || s.id == "custom" || s.id == "original" {
            return Err(format!("specs.tsv: id {} repeated or reserved", s.id));
        }
        v.push(s);
    }
    Ok(v)
}

/// The spec with this id.
pub fn find(id: &str) -> Option<Spec> {
    all().into_iter().find(|s| s.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_parses_and_pixels_are_the_published_ones() {
        let all = all();
        let px = |id: &str| {
            let s = all.iter().find(|s| s.id == id).unwrap();
            (s.w, s.h)
        };
        // 3.5×4.5 cm at 300 dpi: the 413×531 the passport office recommends online
        assert_eq!(px("passport"), (413, 531));
        assert_eq!(px("idcard"), (413, 531));
        assert_eq!(px("driver"), (413, 531));
        assert_eq!(px("foreign"), (413, 531));
        assert_eq!(px("half"), (354, 472));
        assert_eq!(px("card"), (591, 827));
        assert_eq!(px("usvisa"), (600, 600));
        assert_eq!(all.len(), 7);
    }

    #[test]
    fn cm_to_px_rounds_half_up() {
        assert_eq!(mm10_to_px(350, 300), 413); // 413.39
        assert_eq!(mm10_to_px(450, 300), 531); // 531.50 -> half up
        assert_eq!(mm10_to_px(254, 300), 300); // one inch
        assert_eq!(mm10_to_px(254, 72), 72);
        assert_eq!(mm10_to_px(300, 600), 709); // 708.66
        assert_eq!(mm10_to_px(0, 300), 0);
        // exact half: 1 mm10 at 127 dpi = 0.5 px
        assert_eq!(mm10_to_px(1, 127), 1);
        // the integer formula agrees with f64 rounding everywhere it matters
        for dpi in [72, 96, 150, 200, 300, 350, 400, 600, 1200] {
            for mm10 in 1..=700u32 {
                let f = mm10 as f64 * dpi as f64 / 254.0;
                let want = (f + 0.5).floor() as u32;
                assert_eq!(mm10_to_px(mm10, dpi), want, "{mm10} mm10 at {dpi}");
            }
        }
    }

    #[test]
    fn px_back_to_cm() {
        assert_eq!(px_to_mm10(413, 300), 350);
        assert_eq!(px_to_mm10(531, 300), 450);
        assert_eq!(px_to_mm10(600, 300), 508);
        assert_eq!(px_to_mm10(600, 0), 0);
        assert_eq!(cm_text(350), "3.5");
        assert_eq!(cm_text(500), "5");
        assert_eq!(cm_text(508), "5.08");
    }

    #[test]
    fn lengths_parse() {
        assert_eq!(parse_mm10("35"), Some(350));
        assert_eq!(parse_mm10("3.5"), Some(35));
        assert_eq!(parse_mm10("50.8"), Some(508));
        assert_eq!(parse_mm10("0"), Some(0));
        for bad in ["", ".5", "3.55", "-1", "1e3", "3,5", "123456"] {
            assert_eq!(parse_mm10(bad), None, "{bad}");
        }
    }

    #[test]
    fn guides_fit_and_follow_the_rules() {
        for s in all() {
            if let Some(g) = s.guide {
                assert!(g.top + g.head_max <= s.h_mm10, "{}", s.id);
            }
            assert!(!s.rule.is_empty() && !s.source.is_empty(), "{}", s.id);
        }
        let p = find("passport").unwrap().guide.unwrap();
        assert_eq!((p.head_min, p.head_max, p.kind), (320, 360, "official"));
        let f = find("foreign").unwrap().guide.unwrap();
        assert_eq!((f.head_min, f.head_max), (250, 350));
        // US visa: head 50 % to 69 % of the height
        let u = find("usvisa").unwrap();
        let g = u.guide.unwrap();
        assert!(g.head_min * 100 >= u.h_mm10 * 50 && g.head_max * 100 <= u.h_mm10 * 69);
        assert!(find("custom").is_none());
    }
}
