//! Excel 97-2003 (BIFF8) and Excel 5.0/95 (BIFF5/7) binary workbooks: the records of the
//! `Workbook` (or `Book`) stream, as MS-XLS describes them.
//!
//! The workbook globals give the sheet list (`BOUNDSHEET8`: name, hidden state, where the
//! sheet's records start), the shared strings (`SST`, with the `CONTINUE` records that
//! carry the rest: a string cut at a record boundary goes on after a new flags byte that
//! says whether the next characters take one byte or two), the number formats (`FORMAT`,
//! `XF`), the date system (`DATEMODE`) and, for BIFF5, the code page of every byte string
//! (`CODEPAGE`; 949 is CP949, and a file without one is read as CP949). A `FILEPASS`
//! record means the rest is encrypted: [`Error::Encrypted`].
//!
//! A sheet's cells come from `LABELSST`, `LABEL`, `RSTRING`, `NUMBER`, `RK`, `MULRK`,
//! `BOOLERR` and `FORMULA` (its cached result, and the `STRING` record after it for a text
//! result), merged ranges from `MERGEDCELLS`. Charts embedded in a sheet (a nested
//! `BOF`..`EOF`) are skipped.

use crate::formula;
use crate::text::{self, Charset};
use crate::{
    Builder, Cell, Error, Limits, NumFmt, Range, SheetInfo, SheetState, Source, Table, Value, Workbook, error_text,
    number_cell, number_text, text_cell,
};
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

const BOF: u16 = 0x0809;
const EOF: u16 = 0x000A;
const FILEPASS: u16 = 0x002F;
const CODEPAGE: u16 = 0x0042;
const DATEMODE: u16 = 0x0022;
const FORMAT: u16 = 0x041E;
const XF: u16 = 0x00E0;
const BOUNDSHEET: u16 = 0x0085;
const SST: u16 = 0x00FC;
const CONTINUE: u16 = 0x003C;
const LABELSST: u16 = 0x00FD;
const LABEL: u16 = 0x0204;
const RSTRING: u16 = 0x00D6;
const NUMBER: u16 = 0x0203;
const RK: u16 = 0x027E;
const MULRK: u16 = 0x00BD;
const BOOLERR: u16 = 0x0205;
const FORMULA: u16 = 0x0006;
const STRING: u16 = 0x0207;
const MERGEDCELLS: u16 = 0x00E5;
const EXTERNSHEET: u16 = 0x0017;
const SUPBOOK: u16 = 0x01AE;
const NAME: u16 = 0x0018;
const EXTERNNAME: u16 = 0x0023;
const SHRFMLA: u16 = 0x04BC;
const ARRAY: u16 = 0x0221;

fn u16le(b: &[u8], o: usize) -> u16 {
    match b.get(o..o + 2) {
        Some(s) => u16::from_le_bytes([s[0], s[1]]),
        None => 0,
    }
}

fn u32le(b: &[u8], o: usize) -> u32 {
    match b.get(o..o + 4) {
        Some(s) => u32::from_le_bytes([s[0], s[1], s[2], s[3]]),
        None => 0,
    }
}

fn f64le(b: &[u8], o: usize) -> Option<f64> {
    let s = b.get(o..o + 8)?;
    Some(f64::from_le_bytes([s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]]))
}

/// One record: type, data, and where the next one starts.
#[derive(Clone, Copy)]
struct Rec<'a> {
    typ: u16,
    data: &'a [u8],
    next: usize,
}

fn rec_at(s: &[u8], o: usize) -> Option<Rec<'_>> {
    let typ = u16le(s, o);
    let len = u16le(s, o + 2) as usize;
    if o.checked_add(4)? > s.len() {
        return None;
    }
    let data = s.get(o + 4..o + 4 + len)?;
    Some(Rec { typ, data, next: o + 4 + len })
}

/// True when `bytes` start with a BIFF `BOF` record of a plausible size and sheet type
/// (BIFF2 to BIFF8).
pub fn looks_like_bof(bytes: &[u8]) -> bool {
    if bytes.len() < 8 {
        return false;
    }
    let typ = u16le(bytes, 0);
    let len = u16le(bytes, 2);
    let dt = u16le(bytes, 6);
    matches!(typ, 0x0809 | 0x0409 | 0x0209 | 0x0009)
        && (4..=20).contains(&len)
        && matches!(dt, 0x0005 | 0x0006 | 0x0010 | 0x0020 | 0x0040 | 0x0100)
}

/// A record's data and the `CONTINUE` records after it, read as one byte sequence that
/// knows where the records end.
struct Segs<'a> {
    segs: Vec<&'a [u8]>,
    i: usize,
    off: usize,
}

impl<'a> Segs<'a> {
    fn new(segs: Vec<&'a [u8]>) -> Segs<'a> {
        Segs { segs, i: 0, off: 0 }
    }

    /// Steps over finished segments (between fields, a boundary carries nothing).
    fn norm(&mut self) {
        while self.i < self.segs.len() && self.off >= self.segs[self.i].len() {
            self.i += 1;
            self.off = 0;
        }
    }

    fn at_end(&mut self) -> bool {
        self.norm();
        self.i >= self.segs.len()
    }

    fn byte(&mut self) -> Option<u8> {
        self.norm();
        let b = *self.segs.get(self.i)?.get(self.off)?;
        self.off += 1;
        Some(b)
    }

    fn u16(&mut self) -> Option<u16> {
        Some(u16::from_le_bytes([self.byte()?, self.byte()?]))
    }

    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes([self.byte()?, self.byte()?, self.byte()?, self.byte()?]))
    }

    fn skip(&mut self, mut n: usize) -> Option<()> {
        while n > 0 {
            self.norm();
            let seg = self.segs.get(self.i)?;
            let take = n.min(seg.len() - self.off);
            self.off += take;
            n -= take;
        }
        Some(())
    }

    /// `cch` characters, one byte each (`high` false) or two; where a record ends inside
    /// them, the next record starts with a flags byte that sets `high` again.
    fn chars(&mut self, cch: usize, mut high: bool, units: &mut Vec<u16>) -> Option<()> {
        let mut left = cch;
        while left > 0 {
            if self.off >= self.segs.get(self.i)?.len() {
                self.i += 1;
                self.off = 1;
                high = self.segs.get(self.i)?.first()? & 1 != 0;
                continue;
            }
            let seg = self.segs[self.i];
            let avail = seg.len() - self.off;
            if high {
                let take = left.min(avail / 2);
                if take == 0 {
                    return None;
                }
                units.extend((0..take).map(|k| u16le(seg, self.off + 2 * k)));
                self.off += 2 * take;
                left -= take;
            } else {
                let take = left.min(avail);
                units.extend(seg[self.off..self.off + take].iter().map(|&b| b as u16));
                self.off += take;
                left -= take;
            }
        }
        Some(())
    }

    /// BIFF5 byte string: `n` bytes in the code page (records may split it anywhere).
    fn bytes(&mut self, n: usize, out: &mut Vec<u8>) -> Option<()> {
        let mut left = n;
        while left > 0 {
            self.norm();
            let seg = self.segs.get(self.i)?;
            let take = left.min(seg.len() - self.off);
            out.extend_from_slice(&seg[self.off..self.off + take]);
            self.off += take;
            left -= take;
        }
        Some(())
    }
}

/// The records of `s` from `o` that continue the one before (`CONTINUE`), and where the
/// first record after them starts.
fn continues(s: &[u8], mut o: usize) -> (Vec<&[u8]>, usize) {
    let mut out = Vec::new();
    while let Some(r) = rec_at(s, o) {
        if r.typ != CONTINUE {
            break;
        }
        out.push(r.data);
        o = r.next;
    }
    (out, o)
}

/// Reads an `XLUnicodeString` (BIFF8: 16-bit count, flags, characters) or a BIFF5 string
/// (16-bit count, bytes in the code page) from `r`.
fn read_string(r: &mut Segs<'_>, biff5: bool, cs: Charset) -> Option<String> {
    let cch = r.u16()? as usize;
    if biff5 {
        let mut b = Vec::with_capacity(cch);
        r.bytes(cch, &mut b)?;
        return Some(text::decode(&b, cs));
    }
    let flags = r.byte()?;
    let mut units = Vec::with_capacity(cch);
    r.chars(cch, flags & 1 != 0, &mut units)?;
    Some(text::from_units(&units))
}

/// The shared strings of an `SST` record and its `CONTINUE` records.
fn read_sst(segs: Vec<&[u8]>, unique: u32) -> Result<Vec<String>, Error> {
    let mut r = Segs::new(segs);
    let mut out = Vec::new();
    let mut units = Vec::new();
    let cut = || Error::Damaged(String::from("a shared string is cut short"));
    for _ in 0..unique {
        // some writers count more strings than they write
        if r.at_end() {
            break;
        }
        let cch = r.u16().ok_or_else(cut)? as usize;
        let flags = r.byte().ok_or_else(cut)?;
        let runs = if flags & 8 != 0 { r.u16().ok_or_else(cut)? as usize } else { 0 };
        let ext = if flags & 4 != 0 { r.u32().ok_or_else(cut)? as usize } else { 0 };
        units.clear();
        r.chars(cch, flags & 1 != 0, &mut units).ok_or_else(cut)?;
        r.skip(runs * 4).ok_or_else(cut)?;
        r.skip(ext).ok_or_else(cut)?;
        out.push(text::from_units(&units));
    }
    Ok(out)
}

/// A binary workbook ready to read its sheets.
pub(crate) struct Book {
    stream: Vec<u8>,
    starts: Vec<Option<usize>>,
    sst: Vec<String>,
    xf: Vec<usize>,
    fmts: Vec<NumFmt>,
    pub(crate) biff5: bool,
    cs: Charset,
    pub(crate) from_cfb: bool,
    /// `EXTERNSHEET` entries: `SUPBOOK` index and what they point to.
    ext: Vec<(usize, formula::ExtSheet)>,
    /// `EXTERNNAME` names of each `SUPBOOK`.
    ext_names: Vec<Vec<String>>,
    /// Defined names, for formulas that use them.
    names: Vec<String>,
    /// Sheet names in tab order.
    sheet_names: Vec<String>,
}

fn filepass_method(data: &[u8], biff5: bool) -> &'static str {
    if biff5 {
        return "XOR obfuscation";
    }
    match (u16le(data, 0), u16le(data, 2)) {
        (0, _) => "XOR obfuscation",
        (1, 1) => "RC4",
        (1, _) => "RC4 CryptoAPI",
        _ => "unknown method",
    }
}

/// Opens the records of a `Workbook` (BIFF8) or `Book` (BIFF5) stream.
pub fn open(stream: &[u8]) -> Result<Workbook, Error> {
    let first = rec_at(stream, 0).ok_or_else(|| Error::Damaged(String::from("no BOF record")))?;
    match first.typ {
        BOF => {}
        0x0009 | 0x0209 | 0x0409 => {
            return Err(Error::Unsupported(String::from("an Excel 2.x-4.0 workbook (BIFF2-4)")));
        }
        _ => return Err(Error::Damaged(String::from("the stream does not start with a BOF record"))),
    }
    let vers = u16le(first.data, 0);
    let biff5 = match vers {
        0x0600 => false,
        0x0500 => true,
        _ => first.data.len() < 16,
    };
    let dt = u16le(first.data, 2);
    let mut sheets = Vec::new();
    let mut starts: Vec<Option<usize>> = Vec::new();
    let mut cs = if biff5 { Charset::Cp949 } else { Charset::Utf16Le };
    let mut date1904 = false;
    let mut custom: BTreeMap<u16, String> = BTreeMap::new();
    let mut xf_ids: Vec<u16> = Vec::new();
    let mut sst = Vec::new();
    let mut ext_sheets_raw: Vec<(u16, u16, u16)> = Vec::new();
    // per SUPBOOK: this workbook's own (or its add-ins), and its EXTERNNAME names
    let mut supbooks: Vec<(bool, Vec<String>)> = Vec::new();
    let mut names = Vec::new();
    if dt != 0x0005 {
        // a stream with one sheet and no workbook globals (as BIFF4 worksheets were)
        sheets.push(SheetInfo { name: String::from("Sheet1"), state: SheetState::Visible, index: 0 });
        starts.push(Some(0));
    } else {
        let mut o = 0usize;
        let mut depth = 0usize;
        let mut sst_unique = None;
        let mut sst_segs = Vec::new();
        let mut planned: Vec<(u32, u8, String)> = Vec::new();
        let globals_end = loop {
            let r =
                rec_at(stream, o).ok_or_else(|| Error::Damaged(String::from("the workbook globals are cut short")))?;
            let d = r.data;
            match r.typ {
                BOF => depth += 1,
                EOF => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        break r.next;
                    }
                }
                FILEPASS => return Err(Error::Encrypted(filepass_method(d, biff5))),
                CODEPAGE if biff5 => cs = Charset::from_codepage(u16le(d, 0)),
                DATEMODE => date1904 = u16le(d, 0) != 0,
                FORMAT => {
                    let id = u16le(d, 0);
                    let code = if biff5 {
                        let n = d.get(2).copied().unwrap_or(0) as usize;
                        d.get(3..3 + n).map(|b| text::decode(b, cs))
                    } else {
                        let (more, _) = continues(stream, r.next);
                        let mut segs = Vec::with_capacity(1 + more.len());
                        segs.push(d.get(2..).unwrap_or(&[]));
                        segs.extend(more);
                        read_string(&mut Segs::new(segs), false, cs)
                    };
                    if let Some(code) = code {
                        custom.insert(id, code);
                    }
                }
                XF => xf_ids.push(u16le(d, 2)),
                BOUNDSHEET => {
                    let pos = u32le(d, 0);
                    let state = d.get(4).copied().unwrap_or(0) & 3;
                    let name = if biff5 {
                        let n = d.get(6).copied().unwrap_or(0) as usize;
                        text::decode(d.get(7..7 + n).unwrap_or(&d[d.len().min(7)..]), cs)
                    } else {
                        let n = d.get(6).copied().unwrap_or(0) as usize;
                        let high = d.get(7).copied().unwrap_or(0) & 1 != 0;
                        let mut units = Vec::new();
                        let mut s = Segs::new(alloc::vec![d.get(8..).unwrap_or(&[])]);
                        if s.chars(n, high, &mut units).is_none() {
                            return Err(Error::Damaged(String::from("a sheet name is cut short")));
                        }
                        text::from_units(&units)
                    };
                    planned.push((pos, state, name));
                }
                SST if !biff5 => {
                    let (more, _) = continues(stream, r.next);
                    sst_unique = Some(u32le(d, 4));
                    sst_segs.clear();
                    sst_segs.push(d.get(8..).unwrap_or(&[]));
                    sst_segs.extend(more);
                }
                SUPBOOK if !biff5 => {
                    let tag = u16le(d, 2);
                    supbooks.push((tag == 0x0401 || tag == 0x3A01, Vec::new()));
                }
                EXTERNNAME if !biff5 => {
                    // options, 4 bytes, name length, flags, characters
                    let n = d.get(6).copied().unwrap_or(0) as usize;
                    let high = d.get(7).copied().unwrap_or(0) & 1 != 0;
                    let mut units = Vec::new();
                    let mut seg = Segs::new(alloc::vec![d.get(8..).unwrap_or(&[])]);
                    if seg.chars(n, high, &mut units).is_none() {
                        units.clear();
                    }
                    if let Some((_, list)) = supbooks.last_mut() {
                        list.push(text::from_units(&units));
                    }
                }
                EXTERNSHEET if !biff5 => {
                    let n = u16le(d, 0) as usize;
                    for k in 0..n {
                        let at = 2 + 6 * k;
                        if at + 6 > d.len() {
                            break;
                        }
                        ext_sheets_raw.push((u16le(d, at), u16le(d, at + 2), u16le(d, at + 4)));
                    }
                }
                NAME => {
                    // BIFF8: flags, shortcut, name length, formula length, sheet index...
                    let n = d.get(3).copied().unwrap_or(0) as usize;
                    let flags = u16le(d, 0);
                    let builtin = flags & 0x20 != 0;
                    let name = if biff5 {
                        d.get(14..14 + n).map(|b| text::decode(b, cs)).unwrap_or_default()
                    } else {
                        let high = d.get(14).copied().unwrap_or(0) & 1 != 0;
                        let mut units = Vec::new();
                        let mut s = Segs::new(alloc::vec![d.get(15..).unwrap_or(&[])]);
                        if builtin {
                            let code = if high { u16le(d, 15) } else { d.get(15).copied().unwrap_or(0) as u16 };
                            units.extend(formula::builtin_name(code).encode_utf16());
                        } else if s.chars(n, high, &mut units).is_none() {
                            units.clear();
                        }
                        text::from_units(&units)
                    };
                    names.push(name);
                }
                _ => {}
            }
            o = r.next;
        };
        if let Some(unique) = sst_unique {
            sst = read_sst(sst_segs, unique)?;
        }
        // where each sheet's records start: its BOUNDSHEET offset when that holds a sheet
        // BOF, otherwise the sheets' BOF records in order after the globals
        let is_sheet_bof = |p: usize| rec_at(stream, p).is_some_and(|r| r.typ == BOF && u16le(r.data, 2) != 0x0005);
        let all_ok = planned.iter().all(|(p, _, _)| is_sheet_bof(*p as usize));
        let in_order = if all_ok { Vec::new() } else { top_level_bofs(stream, globals_end) };
        for (k, (pos, state, name)) in planned.into_iter().enumerate() {
            let state = match state {
                1 => SheetState::Hidden,
                2 | 3 => SheetState::VeryHidden,
                _ => SheetState::Visible,
            };
            sheets.push(SheetInfo { name, state, index: k });
            starts.push(if all_ok { Some(pos as usize) } else { in_order.get(k).copied() });
        }
    }
    let mut by_id: BTreeMap<u16, usize> = BTreeMap::new();
    let mut fmts = Vec::new();
    let mut xf = Vec::with_capacity(xf_ids.len());
    for id in xf_ids {
        let k = *by_id.entry(id).or_insert_with(|| {
            fmts.push(NumFmt::for_id(id as u32, custom.get(&id).map(String::as_str)));
            fmts.len() - 1
        });
        xf.push(k);
    }
    let sheet_names: Vec<String> = sheets.iter().map(|s| s.name.clone()).collect();
    let ext = ext_sheets_raw
        .iter()
        .map(|&(book, first, last)| {
            let own = supbooks.get(book as usize).is_some_and(|(own, _)| *own);
            let name = |i: u16| sheet_names.get(i as usize).cloned();
            let target = match (own, first, last) {
                (false, _, _) => formula::ExtSheet::Unknown,
                (true, 0xFFFE, _) => formula::ExtSheet::Book,
                (true, 0xFFFF, _) | (true, _, 0xFFFF) => formula::ExtSheet::Deleted,
                (true, f, l) => match (name(f), name(l)) {
                    (Some(a), Some(_)) if f == l => formula::ExtSheet::Named(a),
                    (Some(a), Some(b)) => formula::ExtSheet::Range(a, b),
                    _ => formula::ExtSheet::Unknown,
                },
            };
            (book as usize, target)
        })
        .collect();
    let ext_names = supbooks.into_iter().map(|(_, n)| n).collect();
    let book = Book {
        stream: stream.to_vec(),
        starts,
        sst,
        xf,
        fmts,
        biff5,
        cs,
        from_cfb: false,
        ext,
        ext_names,
        names,
        sheet_names,
    };
    Ok(Workbook { sheets, src: Source::Biff(book), date1904, charset: cs })
}

/// The offsets of the `BOF` records after the globals that start a sheet (not one nested
/// inside a sheet, as an embedded chart's is).
fn top_level_bofs(s: &[u8], mut o: usize) -> Vec<usize> {
    let mut out = Vec::new();
    let mut depth = 0usize;
    while let Some(r) = rec_at(s, o) {
        match r.typ {
            BOF => {
                if depth == 0 {
                    out.push(o);
                }
                depth += 1;
            }
            EOF => depth = depth.saturating_sub(1),
            _ => {}
        }
        o = r.next;
    }
    out
}

/// The number an `RK` value stands for.
pub fn rk(v: u32) -> f64 {
    let n = if v & 2 != 0 { ((v as i32) >> 2) as f64 } else { f64::from_bits(((v & 0xFFFF_FFFC) as u64) << 32) };
    if v & 1 != 0 { n / 100.0 } else { n }
}

const GENERAL: &str = "General";

/// Shared (`SHRFMLA`) or array (`ARRAY`) formulas by their top-left cell: tokens, and the
/// data after them.
type Shared = BTreeMap<(u16, u16), (Vec<u8>, Vec<u8>)>;

impl Book {
    fn fmt<'a>(&'a self, ixfe: u16, general: &'a NumFmt) -> &'a NumFmt {
        self.xf.get(ixfe as usize).and_then(|&k| self.fmts.get(k)).unwrap_or(general)
    }

    fn num(&self, n: f64, ixfe: u16, general: &NumFmt, date1904: bool) -> Cell {
        if !n.is_finite() {
            return Cell { value: Value::Err(String::from("#NUM!")), display: String::from("#NUM!"), formula: None };
        }
        number_cell(n, number_text(n), self.fmt(ixfe, general), date1904)
    }

    pub(crate) fn read(&self, index: usize, date1904: bool, limits: &Limits) -> Result<Table, Error> {
        let s = &self.stream[..];
        let general = NumFmt::parse(GENERAL);
        let mut b = Builder::new(s.len(), limits);
        let Some(Some(start)) = self.starts.get(index).copied() else {
            return Ok(b.finish());
        };
        let mut o = start;
        let mut depth = 0usize;
        // a formula whose text result is in the STRING record that follows
        let mut pending: Option<(usize, usize, u16, Option<String>)> = None;
        let mut shared: Shared = BTreeMap::new();
        let mut arrays: Shared = BTreeMap::new();
        let ctx = formula::Ctx {
            ext: &self.ext,
            ext_names: &self.ext_names,
            names: &self.names,
            sheets: &self.sheet_names,
            biff5: self.biff5,
            cs: self.cs,
        };
        // formula tokens decompiled: a FORMULA record of a few bytes may point to a shared
        // formula of 64 KiB, so this work is bounded in proportion to the stream
        let mut work = 0usize;
        let max_work = s.len().saturating_mul(64).saturating_add(16 << 20);
        while let Some(r) = rec_at(s, o) {
            o = r.next;
            let d = r.data;
            match r.typ {
                BOF => {
                    depth += 1;
                    continue;
                }
                EOF => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        break;
                    }
                    continue;
                }
                _ if depth > 1 => continue,
                _ => {}
            }
            if let Some((row, col, ixfe, f)) = pending.take() {
                if r.typ == STRING {
                    let (more, next) = continues(s, o);
                    o = next;
                    let mut segs = Vec::with_capacity(1 + more.len());
                    segs.push(d);
                    segs.extend(more);
                    let text = read_string(&mut Segs::new(segs), self.biff5, self.cs).unwrap_or_default();
                    b.check_text(&text)?;
                    let mut cell = text_cell(text, self.fmt(ixfe, &general));
                    cell.formula = f;
                    b.put(row, col, cell)?;
                    continue;
                }
                if r.typ == SHRFMLA || r.typ == ARRAY {
                    // these come between a formula and its STRING; keep waiting
                    self.note_shared(r.typ, d, &mut shared, &mut arrays);
                    pending = Some((row, col, ixfe, f));
                    continue;
                }
                // no STRING record: an empty text result
                let mut cell = text_cell(String::new(), self.fmt(ixfe, &general));
                cell.formula = f;
                b.put(row, col, cell)?;
            }
            let row = u16le(d, 0) as usize;
            let col = u16le(d, 2) as usize;
            let ixfe = u16le(d, 4);
            match r.typ {
                LABELSST if d.len() >= 10 => {
                    let cell = match self.sst.get(u32le(d, 6) as usize) {
                        Some(t) => text_cell(t.clone(), self.fmt(ixfe, &general)),
                        None => Cell::empty(),
                    };
                    b.put(row, col, cell)?;
                }
                LABEL | RSTRING if d.len() >= 8 => {
                    let (more, next) = continues(s, o);
                    if r.typ == LABEL {
                        o = next;
                    }
                    let mut segs = Vec::with_capacity(1 + more.len());
                    segs.push(&d[6..]);
                    if r.typ == LABEL {
                        segs.extend(more);
                    }
                    let text = read_string(&mut Segs::new(segs), self.biff5, self.cs)
                        .ok_or_else(|| Error::Damaged(format!("a text cell at row {} is cut short", row + 1)))?;
                    b.check_text(&text)?;
                    b.put(row, col, text_cell(text, self.fmt(ixfe, &general)))?;
                }
                NUMBER if d.len() >= 14 => {
                    let n = f64le(d, 6).unwrap_or(0.0);
                    b.put(row, col, self.num(n, ixfe, &general, date1904))?;
                }
                RK if d.len() >= 10 => {
                    b.put(row, col, self.num(rk(u32le(d, 6)), ixfe, &general, date1904))?;
                }
                MULRK if d.len() >= 6 => {
                    let n = (d.len() - 6) / 6;
                    for k in 0..n {
                        let at = 4 + 6 * k;
                        let x = u16le(d, at);
                        let v = rk(u32le(d, at + 2));
                        b.put(row, col + k, self.num(v, x, &general, date1904))?;
                    }
                }
                BOOLERR if d.len() >= 8 => {
                    let v = d[6];
                    let cell = if d[7] == 0 {
                        Cell {
                            value: Value::Bool(v != 0),
                            display: String::from(if v != 0 { "TRUE" } else { "FALSE" }),
                            formula: None,
                        }
                    } else {
                        let e = error_text(v);
                        Cell { value: Value::Err(String::from(e)), display: String::from(e), formula: None }
                    };
                    b.put(row, col, cell)?;
                }
                FORMULA if d.len() >= 20 => {
                    // the first cell of a shared or array formula comes before the SHRFMLA or
                    // ARRAY record that holds the tokens: read that record now
                    if let Some(nr) = rec_at(s, o) {
                        if nr.typ == SHRFMLA || nr.typ == ARRAY {
                            self.note_shared(nr.typ, nr.data, &mut shared, &mut arrays);
                        }
                    }
                    let f = self.formula_text(d, row, col, &ctx, &shared, &arrays, &mut work);
                    if work > max_work {
                        return Err(Error::Limit("formula tokens"));
                    }
                    let val = &d[6..14];
                    if val[6] == 0xFF && val[7] == 0xFF {
                        let mut cell = match val[0] {
                            0 => {
                                pending = Some((row, col, ixfe, f));
                                continue;
                            }
                            1 => Cell {
                                value: Value::Bool(val[2] != 0),
                                display: String::from(if val[2] != 0 { "TRUE" } else { "FALSE" }),
                                formula: None,
                            },
                            2 => {
                                let e = error_text(val[2]);
                                Cell { value: Value::Err(String::from(e)), display: String::from(e), formula: None }
                            }
                            3 => text_cell(String::new(), self.fmt(ixfe, &general)),
                            _ => Cell::empty(),
                        };
                        cell.formula = f;
                        b.put(row, col, cell)?;
                    } else {
                        let n = f64le(val, 0).unwrap_or(0.0);
                        let mut cell = self.num(n, ixfe, &general, date1904);
                        cell.formula = f;
                        b.put(row, col, cell)?;
                    }
                }
                SHRFMLA | ARRAY => self.note_shared(r.typ, d, &mut shared, &mut arrays),
                MERGEDCELLS if d.len() >= 2 => {
                    let n = u16le(d, 0) as usize;
                    for k in 0..n {
                        let at = 2 + 8 * k;
                        if at + 8 > d.len() {
                            break;
                        }
                        let (r0, r1) = (u16le(d, at) as usize, u16le(d, at + 2) as usize);
                        let (c0, c1) = (u16le(d, at + 4) as usize, u16le(d, at + 6) as usize);
                        b.merge(Range {
                            first_row: r0.min(r1),
                            first_col: c0.min(c1),
                            last_row: r0.max(r1),
                            last_col: c0.max(c1),
                        })?;
                    }
                }
                _ => {}
            }
        }
        if let Some((row, col, ixfe, f)) = pending.take() {
            let mut cell = text_cell(String::new(), self.fmt(ixfe, &general));
            cell.formula = f;
            b.put(row, col, cell)?;
        }
        Ok(b.finish())
    }

    /// Keeps a shared formula (`SHRFMLA`) or array formula (`ARRAY`) for the cells that
    /// point to it: by its top-left cell, with its token bytes.
    fn note_shared(&self, typ: u16, d: &[u8], shared: &mut Shared, arrays: &mut Shared) {
        // RefU: first row, last row (u16), first column, last column (u8)
        if d.len() < 6 {
            return;
        }
        let (r0, c0) = (u16le(d, 0), d[4] as u16);
        // the tokens, then the data some tokens keep after them (constant arrays)
        let (map, at) = if typ == SHRFMLA {
            // RefU, reserved, count, cce, rgce
            (shared, 8)
        } else {
            // RefU, flags, unused, cce, rgce
            (arrays, 12)
        };
        let cce = u16le(d, at) as usize;
        if let Some(t) = d.get(at + 2..at + 2 + cce) {
            let extra = d.get(at + 2 + cce..).unwrap_or(&[]);
            map.insert((r0, c0), (t.to_vec(), extra.to_vec()));
        }
    }

    /// The text of a `FORMULA` record's formula, if its tokens can be read back.
    fn formula_text(
        &self,
        d: &[u8],
        row: usize,
        col: usize,
        ctx: &formula::Ctx<'_>,
        shared: &Shared,
        arrays: &Shared,
        work: &mut usize,
    ) -> Option<String> {
        let cce = u16le(d, 20) as usize;
        let rgce = d.get(22..22 + cce)?;
        let extra = d.get(22 + cce..).unwrap_or(&[]);
        // a formula that is one ptgExp points to a shared or array formula
        if rgce.len() == 5 && rgce[0] == 0x01 {
            let key = (u16le(rgce, 1), u16le(rgce, 3));
            if let Some((t, extra)) = shared.get(&key) {
                *work += t.len() + extra.len();
                return formula::decompile(t, row, col, true, ctx, extra);
            }
            if let Some((t, extra)) = arrays.get(&key) {
                // like an .xlsx, only the array's top-left cell keeps the formula
                if (row, col) != (key.0 as usize, key.1 as usize) {
                    return None;
                }
                *work += t.len() + extra.len();
                return formula::decompile(t, row, col, false, ctx, extra);
            }
            return None;
        }
        *work += d.len();
        formula::decompile(rgce, row, col, false, ctx, extra)
    }
}
