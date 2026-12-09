//! The dump format: pages as plain data in PDF object syntax, for the CLI,
//! the tests and debugging.
//!
//! ```text
//! %pdftext-dump 1
//! << /MediaBox [0 0 595 842] /Rotate 0 /Contents (...)
//!    /Resources << /Font << /F1 <font> >>
//!                  /XObject << /X1 << /Subtype /Form /Matrix [..] /BBox [..] /Contents (..) /Resources << .. >> >>
//!                              /Im1 << /Subtype /Image /Width 856 /Height 540 >> >>
//!                  /ExtGState << /G1 << /ca 0.6 /BM /Multiply /SMask true >> >> >> >>
//! ```
//!
//! One dictionary per page. A font is flattened (the descendant font's
//! entries sit in the Type0 font): `/Subtype /BaseFont /Encoding` (a name,
//! a `<< /BaseEncoding /Differences >>` dictionary, or a string holding an
//! embedded CMap) `/ToUnicode` (string) `/FirstChar /Widths /MissingWidth
//! /Symbolic /FontMatrix` (simple fonts) `/W /DW /CIDSystemInfo` (Type0).
//! Streams are literal strings; only `\`, `(`, `)` and CR need escaping.
//! A form without `/Resources` uses those of whoever draws it.

use crate::obj::{self, Obj};
use crate::{
    Encoding, FontInput, FontKind, FormInput, GState, ImageInput, PageInput, Resources, WItem,
};
use alloc::vec::Vec;

/// Why a dump could not be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DumpError {
    /// The file does not start with `%pdftext-dump 1`.
    NotADump,
}

impl core::fmt::Display for DumpError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            DumpError::NotADump => f.write_str("not a pdftext dump (no '%pdftext-dump 1' header)"),
        }
    }
}

/// Deepest form nesting kept when reading.
pub const MAX_FORM_DEPTH: usize = 16;

fn arr6(o: Option<&Obj>) -> Option<[f64; 6]> {
    let v = o?.nums();
    if v.len() == 6 {
        Some([v[0], v[1], v[2], v[3], v[4], v[5]])
    } else {
        None
    }
}

fn arr4(o: Option<&Obj>) -> Option<[f64; 4]> {
    let v = o?.nums();
    if v.len() == 4 {
        Some([v[0], v[1], v[2], v[3]])
    } else {
        None
    }
}

fn font(o: &Obj) -> FontInput {
    let mut f = FontInput {
        subtype: match o.get(b"Subtype").and_then(Obj::name) {
            Some(b"Type0") => FontKind::Type0,
            Some(b"TrueType") => FontKind::TrueType,
            Some(b"Type1") => FontKind::Type1,
            Some(b"Type3") => FontKind::Type3,
            Some(b"MMType1") => FontKind::MMType1,
            _ => FontKind::Other,
        },
        base_font: o
            .get(b"BaseFont")
            .and_then(Obj::name)
            .map(<[u8]>::to_vec)
            .unwrap_or_default(),
        to_unicode: o.get(b"ToUnicode").and_then(Obj::str).map(<[u8]>::to_vec),
        first_char: o
            .get(b"FirstChar")
            .and_then(Obj::num)
            .filter(|v| *v >= 0.0 && *v < 1e9)
            .map(|v| v as u32)
            .unwrap_or(0),
        widths: o.get(b"Widths").map(Obj::nums).unwrap_or_default(),
        missing_width: o.get(b"MissingWidth").and_then(Obj::num),
        dw: o.get(b"DW").and_then(Obj::num),
        font_matrix: arr6(o.get(b"FontMatrix")),
        symbolic: matches!(o.get(b"Symbolic"), Some(Obj::Bool(true))),
        ..FontInput::default()
    };
    if let Some(w) = o.get(b"W").and_then(Obj::arr) {
        for x in w {
            match x {
                Obj::Num(v) => f.cid_widths.push(WItem::Num(*v)),
                Obj::Arr(_) => f.cid_widths.push(WItem::List(x.nums())),
                _ => {}
            }
        }
    }
    if let Some(c) = o.get(b"CIDSystemInfo") {
        let s = |k: &[u8]| {
            c.get(k)
                .and_then(Obj::str)
                .map(<[u8]>::to_vec)
                .unwrap_or_default()
        };
        f.cid_system_info = Some((
            s(b"Registry"),
            s(b"Ordering"),
            c.get(b"Supplement").and_then(Obj::num).unwrap_or(0.0) as i32,
        ));
    }
    f.encoding = match o.get(b"Encoding") {
        Some(Obj::Name(n)) => {
            if f.subtype == FontKind::Type0 {
                Encoding::CMapName(n.clone())
            } else {
                Encoding::Named(n.clone())
            }
        }
        Some(Obj::Str(s)) => Encoding::EmbeddedCMap(s.clone()),
        Some(d @ Obj::Dict(_)) => {
            let base = d
                .get(b"BaseEncoding")
                .and_then(Obj::name)
                .map(<[u8]>::to_vec);
            let mut diffs = Vec::new();
            let mut code: i64 = 0;
            if let Some(a) = d.get(b"Differences").and_then(Obj::arr) {
                for x in a {
                    match x {
                        Obj::Num(v) => code = *v as i64,
                        Obj::Name(n) => {
                            if (0..256).contains(&code) {
                                diffs.push((code as u32, n.clone()));
                            }
                            code += 1;
                        }
                        _ => {}
                    }
                }
            }
            Encoding::Differences { base, diffs }
        }
        _ => Encoding::None,
    };
    f
}

fn resources(o: &Obj, depth: usize) -> Resources {
    let mut r = Resources::default();
    if let Some(Obj::Dict(fd)) = o.get(b"Font") {
        for (k, v) in fd {
            if matches!(v, Obj::Dict(_)) {
                r.fonts.push((k.clone(), font(v)));
            }
        }
    }
    if let Some(Obj::Dict(xd)) = o.get(b"XObject") {
        for (k, v) in xd {
            match v.get(b"Subtype").and_then(Obj::name) {
                Some(b"Image") => {
                    let n = |key: &[u8]| {
                        v.get(key)
                            .and_then(Obj::num)
                            .filter(|x| *x >= 0.0 && *x < 4e9)
                            .map(|x| x as u32)
                            .unwrap_or(0)
                    };
                    r.images.push((
                        k.clone(),
                        ImageInput {
                            width: n(b"Width"),
                            height: n(b"Height"),
                        },
                    ));
                }
                Some(b"Form") if depth < MAX_FORM_DEPTH => {
                    r.forms.push((
                        k.clone(),
                        FormInput {
                            matrix: arr6(v.get(b"Matrix"))
                                .unwrap_or([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]),
                            bbox: arr4(v.get(b"BBox")),
                            content: v
                                .get(b"Contents")
                                .and_then(Obj::str)
                                .map(<[u8]>::to_vec)
                                .unwrap_or_default(),
                            resources: v.get(b"Resources").map(|x| resources(x, depth + 1)),
                        },
                    ));
                }
                _ => {}
            }
        }
    }
    if let Some(Obj::Dict(gd)) = o.get(b"ExtGState") {
        for (k, v) in gd {
            r.gstates.push((
                k.clone(),
                GState {
                    ca: v.get(b"ca").and_then(Obj::num),
                    blend: v.get(b"BM").and_then(Obj::name).map(<[u8]>::to_vec),
                    smask: matches!(v.get(b"SMask"), Some(Obj::Bool(true))),
                },
            ));
        }
    }
    r
}

/// Reads a dump: one [`PageInput`] per page dictionary.
pub fn read(data: &[u8]) -> Result<Vec<PageInput>, DumpError> {
    if !data.starts_with(b"%pdftext-dump 1") {
        return Err(DumpError::NotADump);
    }
    let mut out = Vec::new();
    for o in obj::read_all(data) {
        if !matches!(o, Obj::Dict(_)) {
            continue;
        }
        out.push(PageInput {
            media_box: arr4(o.get(b"MediaBox")).unwrap_or([0.0, 0.0, 612.0, 792.0]),
            rotate: o
                .get(b"Rotate")
                .and_then(Obj::num)
                .map(|v| v as i32)
                .unwrap_or(0),
            content: o
                .get(b"Contents")
                .and_then(Obj::str)
                .map(<[u8]>::to_vec)
                .unwrap_or_default(),
            resources: o
                .get(b"Resources")
                .map(|r| resources(r, 0))
                .unwrap_or_default(),
        });
    }
    Ok(out)
}

fn lit(out: &mut Vec<u8>, b: &[u8]) {
    out.push(b'(');
    for &c in b {
        match c {
            b'\\' | b'(' | b')' => {
                out.push(b'\\');
                out.push(c);
            }
            b'\r' => out.extend_from_slice(b"\\r"),
            _ => out.push(c),
        }
    }
    out.push(b')');
}

fn name(out: &mut Vec<u8>, n: &[u8]) {
    out.push(b'/');
    for &c in n {
        if c <= 0x20 || c >= 0x7F || b"()<>[]{}/%#".contains(&c) {
            const H: &[u8; 16] = b"0123456789ABCDEF";
            out.push(b'#');
            out.push(H[(c >> 4) as usize]);
            out.push(H[(c & 15) as usize]);
        } else {
            out.push(c);
        }
    }
}

fn num(out: &mut Vec<u8>, v: f64) {
    use core::fmt::Write;
    let mut s = alloc::string::String::new();
    if v.is_finite() && v == (v as i64) as f64 && v.abs() < 1e15 {
        let _ = write!(s, "{}", v as i64);
    } else if v.is_finite() {
        let _ = write!(s, "{v}");
    } else {
        s.push('0');
    }
    out.extend_from_slice(s.as_bytes());
}

fn nums(out: &mut Vec<u8>, v: &[f64]) {
    out.push(b'[');
    for (i, x) in v.iter().enumerate() {
        if i > 0 {
            out.push(b' ');
        }
        num(out, *x);
    }
    out.push(b']');
}

fn write_font(out: &mut Vec<u8>, f: &FontInput) {
    out.extend_from_slice(b"<< /Subtype ");
    name(
        out,
        match f.subtype {
            FontKind::Type0 => b"Type0",
            FontKind::TrueType => b"TrueType",
            FontKind::Type1 => b"Type1",
            FontKind::Type3 => b"Type3",
            FontKind::MMType1 => b"MMType1",
            FontKind::Other => b"Unknown",
        },
    );
    out.extend_from_slice(b" /BaseFont ");
    name(out, &f.base_font);
    match &f.encoding {
        Encoding::None => {}
        Encoding::Named(n) | Encoding::CMapName(n) => {
            out.extend_from_slice(b" /Encoding ");
            name(out, n);
        }
        Encoding::EmbeddedCMap(s) => {
            out.extend_from_slice(b" /Encoding ");
            lit(out, s);
        }
        Encoding::Differences { base, diffs } => {
            out.extend_from_slice(b" /Encoding <<");
            if let Some(b) = base {
                out.extend_from_slice(b" /BaseEncoding ");
                name(out, b);
            }
            out.extend_from_slice(b" /Differences [");
            for (c, n) in diffs {
                out.push(b' ');
                num(out, *c as f64);
                out.push(b' ');
                name(out, n);
            }
            out.extend_from_slice(b"] >>");
        }
    }
    if let Some(t) = &f.to_unicode {
        out.extend_from_slice(b" /ToUnicode ");
        lit(out, t);
    }
    if f.subtype == FontKind::Type0 {
        if !f.cid_widths.is_empty() {
            out.extend_from_slice(b" /W [");
            for w in &f.cid_widths {
                out.push(b' ');
                match w {
                    WItem::Num(v) => num(out, *v),
                    WItem::List(l) => nums(out, l),
                }
            }
            out.extend_from_slice(b"]");
        }
        if let Some(d) = f.dw {
            out.extend_from_slice(b" /DW ");
            num(out, d);
        }
        if let Some((r, o, s)) = &f.cid_system_info {
            out.extend_from_slice(b" /CIDSystemInfo << /Registry ");
            lit(out, r);
            out.extend_from_slice(b" /Ordering ");
            lit(out, o);
            out.extend_from_slice(b" /Supplement ");
            num(out, *s as f64);
            out.extend_from_slice(b" >>");
        }
    } else {
        if f.first_char != 0 || !f.widths.is_empty() {
            out.extend_from_slice(b" /FirstChar ");
            num(out, f.first_char as f64);
        }
        if !f.widths.is_empty() {
            out.extend_from_slice(b" /Widths ");
            nums(out, &f.widths);
        }
        if let Some(m) = f.missing_width {
            out.extend_from_slice(b" /MissingWidth ");
            num(out, m);
        }
        if f.symbolic {
            out.extend_from_slice(b" /Symbolic true");
        }
        if let Some(m) = f.font_matrix {
            out.extend_from_slice(b" /FontMatrix ");
            nums(out, &m);
        }
    }
    out.extend_from_slice(b" >>");
}

fn write_res(out: &mut Vec<u8>, r: &Resources) {
    out.extend_from_slice(b"<<");
    if !r.fonts.is_empty() {
        out.extend_from_slice(b" /Font <<");
        for (k, f) in &r.fonts {
            out.push(b' ');
            name(out, k);
            out.push(b' ');
            write_font(out, f);
            out.push(b'\n');
        }
        out.extend_from_slice(b">>");
    }
    if !r.forms.is_empty() || !r.images.is_empty() {
        out.extend_from_slice(b" /XObject <<");
        for (k, f) in &r.forms {
            out.push(b' ');
            name(out, k);
            out.extend_from_slice(b" << /Subtype /Form /Matrix ");
            nums(out, &f.matrix);
            if let Some(b) = f.bbox {
                out.extend_from_slice(b" /BBox ");
                nums(out, &b);
            }
            out.extend_from_slice(b" /Contents ");
            lit(out, &f.content);
            if let Some(r2) = &f.resources {
                out.extend_from_slice(b" /Resources ");
                write_res(out, r2);
            }
            out.extend_from_slice(b" >>\n");
        }
        for (k, i) in &r.images {
            out.push(b' ');
            name(out, k);
            out.extend_from_slice(b" << /Subtype /Image /Width ");
            num(out, i.width as f64);
            out.extend_from_slice(b" /Height ");
            num(out, i.height as f64);
            out.extend_from_slice(b" >>");
        }
        out.extend_from_slice(b">>");
    }
    if !r.gstates.is_empty() {
        out.extend_from_slice(b" /ExtGState <<");
        for (k, g) in &r.gstates {
            out.push(b' ');
            name(out, k);
            out.extend_from_slice(b" <<");
            if let Some(ca) = g.ca {
                out.extend_from_slice(b" /ca ");
                num(out, ca);
            }
            if let Some(b) = &g.blend {
                out.extend_from_slice(b" /BM ");
                name(out, b);
            }
            if g.smask {
                out.extend_from_slice(b" /SMask true");
            }
            out.extend_from_slice(b" >>");
        }
        out.extend_from_slice(b">>");
    }
    out.extend_from_slice(b" >>");
}

/// Writes pages as a dump ([`read`] gives them back).
pub fn write(pages: &[PageInput]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"%pdftext-dump 1\n");
    for p in pages {
        out.extend_from_slice(b"<< /MediaBox ");
        nums(&mut out, &p.media_box);
        out.extend_from_slice(b" /Rotate ");
        num(&mut out, p.rotate as f64);
        out.extend_from_slice(b"\n/Contents ");
        lit(&mut out, &p.content);
        out.extend_from_slice(b"\n/Resources ");
        write_res(&mut out, &p.resources);
        out.extend_from_slice(b"\n>>\n");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let src = b"%pdftext-dump 1\n<< /MediaBox [0 0 595.5 842] /Rotate 90 /Contents (BT /F1 1 Tf \\(a\\\\\\) Tj ET\\r)
/Resources << /Font << /F1 << /Subtype /Type0 /BaseFont /A#20B /Encoding /Identity-H /ToUnicode (x) /W [1 [500 600] 3 9 700] /DW 900 /CIDSystemInfo << /Registry (Adobe) /Ordering (Korea1) /Supplement 2 >> >>
/F2 << /Subtype /Type1 /BaseFont /Helvetica /Encoding << /BaseEncoding /WinAnsiEncoding /Differences [65 /B /A 128 /uniAC00] >> /FirstChar 32 /Widths [250 300] >> >>
/XObject << /X1 << /Subtype /Form /Matrix [1 0 0 1 0 -200] /BBox [0 0 10 10] /Contents (q Q) >> /Im0 << /Subtype /Image /Width 8 /Height 4 >> >>
/ExtGState << /G0 << /ca 0.5 /BM /Multiply /SMask true >> >> >>\n>>\n";
        let p = read(src).unwrap();
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].rotate, 90);
        assert_eq!(p[0].content, b"BT /F1 1 Tf (a\\) Tj ET\r");
        let f1 = &p[0].resources.fonts[0].1;
        assert_eq!(f1.base_font, b"A B");
        assert_eq!(f1.encoding, Encoding::CMapName(b"Identity-H".to_vec()));
        assert_eq!(f1.cid_widths.len(), 5);
        let f2 = &p[0].resources.fonts[1].1;
        assert_eq!(
            f2.encoding,
            Encoding::Differences {
                base: Some(b"WinAnsiEncoding".to_vec()),
                diffs: alloc::vec![
                    (65, b"B".to_vec()),
                    (66, b"A".to_vec()),
                    (128, b"uniAC00".to_vec())
                ]
            }
        );
        assert_eq!(
            p[0].resources.forms[0].1.matrix,
            [1.0, 0.0, 0.0, 1.0, 0.0, -200.0]
        );
        assert_eq!(
            p[0].resources.images[0].1,
            ImageInput {
                width: 8,
                height: 4
            }
        );
        assert_eq!(
            p[0].resources.gstates[0].1,
            GState {
                ca: Some(0.5),
                blend: Some(b"Multiply".to_vec()),
                smask: true
            }
        );
        let again = read(&write(&p)).unwrap();
        assert_eq!(again, p);
    }
}
