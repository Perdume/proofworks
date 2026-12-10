//! Damaged and hostile input: no panic, bounded memory, linear time. And the CP949
//! table inside the engine against the workspace's `hanenc`.
//!
//! - 32,000 mutations of the fixture files: BIFF streams (byte flips, cuts, repeated
//!   and deleted runs, record lengths and types changed, records dropped and repeated),
//!   compound file containers, HTML and Excel 2003 XML (inserted tags, entities, spans,
//!   indexes, byte order marks, euc-kr lead bytes), each opened and every sheet read;
//! - the size limits;
//! - time stays linear: 4x the rows takes about 4x the time, for ordinary sheets and for
//!   hostile ones (formula chains of 13,000 operators and parentheses, shared formulas
//!   of 64 KiB, deep table nesting, rowspans over every column);
//! - `hundred_mb` (ignored; `make verify-full`): 25 MB and 100 MB of BIFF, HTML and
//!   Excel 2003 XML.

use std::path::{Path, PathBuf};
use std::time::Instant;
use xlslegacy::{Error, Limits, Workbook, biff8, cfb, html, text, xml2003};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        if n == 0 { 0 } else { (self.next() % n as u64) as usize }
    }
}

fn data() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data")
}

const FUZZ_LIMITS: Limits = Limits { max_cells: 200_000, max_text: 1 << 16 };

fn read_all(wb: &Workbook, limits: &Limits) -> usize {
    (0..wb.sheets().len())
        .filter_map(|i| wb.read_with(i, limits).ok())
        .map(|t| t.rows.iter().map(Vec::len).sum::<usize>())
        .sum()
}

fn workbook_stream(file: &[u8]) -> Option<Vec<u8>> {
    let streams = cfb::read_streams(file).ok()?;
    streams
        .into_iter()
        .find(|(n, _)| n.eq_ignore_ascii_case("Workbook") || n.eq_ignore_ascii_case("Book"))
        .map(|(_, s)| s)
}

/// (compound files, BIFF streams, HTML and XML files)
fn seeds() -> (Vec<Vec<u8>>, Vec<Vec<u8>>, Vec<Vec<u8>>) {
    let mut files: Vec<PathBuf> = std::fs::read_dir(data().join("hand")).unwrap().map(|e| e.unwrap().path()).collect();
    for i in 0..10 {
        files.push(data().join(format!("oracle/w{i:04}.xls")));
    }
    for i in 0..6 {
        files.push(data().join(format!("oracle/f{i:04}.xls")));
    }
    files.sort();
    let (mut cfbs, mut streams, mut texts) = (Vec::new(), Vec::new(), Vec::new());
    for f in files.iter().filter(|p| !p.to_str().unwrap().ends_with(".json")) {
        let b = std::fs::read(f).unwrap();
        match xlslegacy::detect(&b) {
            xlslegacy::Kind::Cfb => {
                if let Some(s) = workbook_stream(&b) {
                    streams.push(s);
                }
                cfbs.push(b);
            }
            xlslegacy::Kind::Biff => streams.push(b),
            _ => texts.push(b),
        }
    }
    (cfbs, streams, texts)
}

fn mutate_bytes(r: &mut Rng, src: &[u8], snippets: &[&[u8]]) -> Vec<u8> {
    let mut d = src.to_vec();
    for _ in 0..1 + r.below(3) {
        let n = d.len();
        match r.below(6) {
            0 if n > 0 => {
                for _ in 0..1 + r.below(4) {
                    let i = r.below(n);
                    d[i] = r.next() as u8;
                }
            }
            1 => d.truncate(r.below(n + 1)),
            2 if n > 0 => {
                let i = r.below(n);
                let len = r.below(64).min(n - i);
                d.drain(i..i + len);
            }
            3 if n > 0 => {
                let i = r.below(n);
                let len = r.below(256).min(n - i);
                let run = d[i..i + len].to_vec();
                let at = r.below(n + 1);
                let times = 1 + r.below(4);
                for _ in 0..times {
                    d.splice(at..at, run.iter().copied());
                }
            }
            4 => {
                let s = snippets[r.below(snippets.len())];
                let at = r.below(n + 1);
                d.splice(at..at, s.iter().copied());
            }
            5 if n > 1 => {
                let i = r.below(n - 1);
                let v: u16 = [0, 1, 0xFF, 0xFFFF, 0x7FFF, 0x2020, 0x8000][r.below(7)];
                d[i..i + 2].copy_from_slice(&v.to_le_bytes());
            }
            _ => {}
        }
    }
    d
}

const TYPES: &[u16] = &[
    0x0809,
    0x000A,
    0x0085,
    0x00FC,
    0x003C,
    0x00FD,
    0x0204,
    0x0203,
    0x027E,
    0x00BD,
    0x0205,
    0x0006,
    0x0207,
    0x04BC,
    0x0221,
    0x00E5,
    0x00E0,
    0x041E,
    0x0022,
    0x002F,
    0x0042,
    0x0018,
    0x0017,
    0x01AE,
    0x0023,
    0x0031,
    0x00D6,
    0x00BE,
    0x0201,
    0x0008,
    0x0009,
    0x0209,
    0x0409,
    0x0809 & 0xFF,
];

/// (offset, length) of each record.
fn records(s: &[u8]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut o = 0;
    while o + 4 <= s.len() {
        let len = u16::from_le_bytes([s[o + 2], s[o + 3]]) as usize;
        if o + 4 + len > s.len() {
            break;
        }
        out.push((o, len));
        o += 4 + len;
    }
    out
}

fn mutate_records(r: &mut Rng, s: &[u8]) -> Vec<u8> {
    let recs = records(s);
    if recs.is_empty() {
        return s.to_vec();
    }
    let mut d = s.to_vec();
    let (o, len) = recs[r.below(recs.len())];
    match r.below(5) {
        0 => {
            let v = [0usize, 1, 2, len.saturating_sub(1), len + 1, 0xFFFF, 8224][r.below(7)] as u16;
            d[o + 2..o + 4].copy_from_slice(&v.to_le_bytes());
        }
        1 => d[o..o + 2].copy_from_slice(&TYPES[r.below(TYPES.len())].to_le_bytes()),
        2 if len > 0 => {
            for _ in 0..1 + r.below(4) {
                let i = o + 4 + r.below(len);
                d[i] = [0u8, 0xFF, 0x01, 0x80, r.next() as u8][r.below(5)];
            }
        }
        3 => {
            d.drain(o..o + 4 + len);
        }
        _ => {
            let rec = d[o..o + 4 + len].to_vec();
            d.splice(o..o, rec);
        }
    }
    d
}

const TEXT_SNIPPETS: &[&[u8]] = &[
    b"<td rowspan=65534 colspan=1000>",
    b"<td colspan=999999>",
    b"<tr>",
    b"</tr>",
    b"<table>",
    b"</table>",
    b"<td>",
    b"<th>",
    b"&#x110000;",
    b"&#0;",
    b"&amp",
    b"&",
    b"&#",
    b"<br>",
    b"<!--",
    b"-->",
    b"<![CDATA[",
    b"]]>",
    b"<script>",
    b"</script>",
    b"<style>.c{mso-number-format:\"0\\.00%\";}",
    b"<x:Name>",
    b"style=\"mso-number-format:'\\@'\"",
    b"x:num=\"1e308\"",
    b"x:num",
    b"x:fmla=\"=A1\"",
    b"<Row ss:Index=\"1048576\">",
    b"<Row ss:Span=\"1048576\"/>",
    b"<Cell ss:Index=\"16384\">",
    b" ss:MergeAcross=\"99999\"",
    b" ss:MergeDown=\"1048576\"",
    b"<Data ss:Type=\"Number\">",
    b"<Data ss:Type=\"DateTime\">9999-12-31T23:59:59.999</Data>",
    b" ss:Formula=\"=R[-99999]C[-99999]&amp;R1C1:R2C2\"",
    b"<Worksheet ss:Name=\"\">",
    b"</Worksheet>",
    b"<Table>",
    b"<Style ss:ID=\"s1\" ss:Parent=\"s1\"><NumberFormat ss:Format=\"Percent\"/></Style>",
    b"\xEF\xBB\xBF",
    b"\xFF\xFE",
    b"\x80",
    b"\xA1",
    b"\xC8",
    b"<meta charset=euc-kr>",
    b"<?xml version=\"1.0\" encoding=\"ks_c_5601-1987\"?>",
];

#[test]
fn mutations_do_not_panic() {
    let (cfbs, streams, texts) = seeds();
    assert!(
        cfbs.len() >= 20 && streams.len() >= 20 && texts.len() >= 5,
        "{} {} {}",
        cfbs.len(),
        streams.len(),
        texts.len()
    );
    let mut r = Rng(0x9E37_79B9_7F4A_7C15);
    let t = Instant::now();
    let mut opened = 0usize;
    let mut cells = 0usize;
    let mut n = 0usize;
    for k in 0..24_000 {
        let s = &streams[k % streams.len()];
        let m = if k % 3 == 0 {
            mutate_records(&mut r, s)
        } else {
            mutate_bytes(&mut r, s, &[b"\x3c\x00\x00\x00", b"\xff\xff"])
        };
        if let Ok(wb) = biff8::open(&m) {
            opened += 1;
            cells += read_all(&wb, &FUZZ_LIMITS);
        }
        n += 1;
    }
    for k in 0..2_000 {
        let m = mutate_bytes(
            &mut r,
            &cfbs[k % cfbs.len()],
            &[b"\xfe\xff\xff\xff", b"\xff\xff\xff\xff", b"\x00\x00\x00\x00"],
        );
        if let Ok(wb) = xlslegacy::open(&m) {
            opened += 1;
            cells += read_all(&wb, &FUZZ_LIMITS);
        }
        n += 1;
    }
    for k in 0..6_000 {
        let m = mutate_bytes(&mut r, &texts[k % texts.len()], TEXT_SNIPPETS);
        for wb in [html::open(&m), xml2003::open(&m), xlslegacy::open(&m)].into_iter().flatten() {
            opened += 1;
            cells += read_all(&wb, &FUZZ_LIMITS);
        }
        n += 1;
    }
    println!(
        "robust: {n} mutated files without a panic ({opened} opened, {cells} cells read, {:.1} s)",
        t.elapsed().as_secs_f64()
    );
}

#[test]
fn cp949_equals_hanenc() {
    let mut pairs = 0;
    for lead in 0..=255u8 {
        for trail in 0..=255u8 {
            let want = if lead >= 0x81 { hanenc::cp949::decode_pair(lead, trail) } else { None };
            assert_eq!(text::cp949_pair(lead, trail), want, "{lead:02X} {trail:02X}");
            pairs += usize::from(want.is_some());
        }
    }
    assert_eq!(pairs, 17_048, "CP949 two-byte codes with a character");
    let mut r = Rng(7);
    for _ in 0..20_000 {
        let len = r.below(40);
        let b: Vec<u8> = (0..len)
            .map(|_| match r.below(4) {
                0 => r.below(0x80) as u8,
                1 => 0x81 + r.below(0x46) as u8,
                2 => 0xA1 + r.below(0x5E) as u8,
                _ => r.next() as u8,
            })
            .collect();
        assert_eq!(text::decode_cp949(&b), hanenc::cp949::decode(&b).text, "{b:02X?}");
    }
    println!("robust: CP949 {pairs} two-byte codes and 20,000 random byte strings equal hanenc's");
}

#[test]
fn limits() {
    let page = b"<table><tr><td>a</td><td>b</td></tr><tr><td>c</td><td>d</td></tr></table>";
    let wb = html::open(page).unwrap();
    assert!(wb.read(0).is_ok());
    assert_eq!(wb.read_with(0, &Limits { max_cells: 2, max_text: 100 }).unwrap_err(), Error::Limit("cells"));
    let long = format!("<table><tr><td>{}</td></tr></table>", "x".repeat(300));
    let wb = html::open(long.as_bytes()).unwrap();
    assert_eq!(wb.read_with(0, &Limits { max_cells: 100, max_text: 200 }).unwrap_err(), Error::Limit("text length"));
    let bank = std::fs::read(data().join("oracle/bank.xls")).unwrap();
    let wb = xlslegacy::open(&bank).unwrap();
    assert_eq!(wb.read_with(0, &Limits { max_cells: 1_000, max_text: 1 << 20 }).unwrap_err(), Error::Limit("cells"));
    // a row far down in a small file: the gap would be a million empty rows
    let far = b"<?xml version=\"1.0\"?><Workbook xmlns=\"urn:schemas-microsoft-com:office:spreadsheet\" \
xmlns:ss=\"urn:schemas-microsoft-com:office:spreadsheet\"><Worksheet ss:Name=\"a\"><Table>\
<Row ss:Index=\"1048576\"><Cell ss:Index=\"16384\"><Data ss:Type=\"String\">x</Data></Cell></Row></Table></Worksheet></Workbook>";
    let wb = xml2003::open(far).unwrap();
    assert_eq!(wb.read_with(0, &Limits { max_cells: 10_000, max_text: 100 }).unwrap_err(), Error::Limit("cells"));
    // rowspans over every column, then many rows: the covered cells count
    let mut covered = String::from("<table><tr>");
    for _ in 0..16 {
        covered.push_str("<td rowspan=65534 colspan=1000>x</td>");
    }
    covered.push_str("</tr>");
    for _ in 0..60_000 {
        covered.push_str("<tr><td>y</td></tr>");
    }
    let wb = html::open(covered.as_bytes()).unwrap();
    let t = Instant::now();
    assert_eq!(wb.read(0).unwrap_err(), Error::Limit("cells"));
    assert!(t.elapsed().as_secs_f64() < 5.0);
    // 2,000 cells of 27 bytes that each point to a 64 KiB shared formula: the text shown
    // (each formula is 130 KB) or the tokens decompiled stop it
    let wb = biff8::open(&biff_shared(2_000)).unwrap();
    let t = Instant::now();
    let e = wb.read(0).unwrap_err();
    assert!(e == Error::Limit("text shown") || e == Error::Limit("formula tokens"), "{e}");
    assert!(t.elapsed().as_secs_f64() < 5.0);
}

// ---- generators -------------------------------------------------------------------

fn rec(out: &mut Vec<u8>, typ: u16, data: &[u8]) {
    out.extend(typ.to_le_bytes());
    out.extend((data.len() as u16).to_le_bytes());
    out.extend(data);
}

fn bof(out: &mut Vec<u8>, dt: u16) {
    let mut d = vec![0x00, 0x06];
    d.extend(dt.to_le_bytes());
    d.extend([0u8; 12]);
    rec(out, 0x0809, &d);
}

fn xl_str(s: &str, cch8: bool) -> Vec<u8> {
    let wide = !s.is_ascii();
    let units: Vec<u16> = s.encode_utf16().collect();
    let mut d = if cch8 { vec![units.len() as u8] } else { (units.len() as u16).to_le_bytes().to_vec() };
    d.push(u8::from(wide));
    if wide {
        for u in units {
            d.extend(u.to_le_bytes());
        }
    } else {
        d.extend(s.bytes());
    }
    d
}

/// A BIFF8 workbook stream: one sheet of `cells` (row, col, record type, payload after
/// row/col/ixfe), strings in an SST (no string cut by CONTINUE).
fn biff_book(strings: &[String], cells: impl Fn(&mut Vec<u8>)) -> Vec<u8> {
    let mut g = Vec::new();
    bof(&mut g, 0x0005);
    rec(&mut g, 0x0042, &1200u16.to_le_bytes());
    let mut fmt = 164u16.to_le_bytes().to_vec();
    fmt.extend(xl_str("#,##0\"원\"", false));
    rec(&mut g, 0x041E, &fmt);
    for i in 0..18u16 {
        let ifmt: u16 = match i {
            16 => 164,
            17 => 14,
            _ => 0,
        };
        let mut xf = vec![0u8; 20];
        xf[2..4].copy_from_slice(&ifmt.to_le_bytes());
        rec(&mut g, 0x00E0, &xf);
    }
    let bs_at = g.len();
    let mut bs = vec![0u8; 6];
    bs.extend(xl_str("시트", true));
    rec(&mut g, 0x0085, &bs);
    // SST, a new CONTINUE when the next string would not fit
    let mut sst = Vec::new();
    sst.extend((strings.len() as u32).to_le_bytes());
    sst.extend((strings.len() as u32).to_le_bytes());
    let mut first = true;
    for s in strings {
        let b = xl_str(s, false);
        if sst.len() + b.len() > 8224 {
            rec(&mut g, if first { 0x00FC } else { 0x003C }, &sst);
            first = false;
            sst.clear();
        }
        sst.extend(b);
    }
    rec(&mut g, if first { 0x00FC } else { 0x003C }, &sst);
    rec(&mut g, 0x000A, &[]);
    let pos = g.len() as u32;
    g[bs_at + 4..bs_at + 8].copy_from_slice(&pos.to_le_bytes());
    bof(&mut g, 0x0010);
    cells(&mut g);
    rec(&mut g, 0x000A, &[]);
    g
}

fn cell_head(r: usize, c: u16, xf: u16) -> Vec<u8> {
    let mut d = (r as u16).to_le_bytes().to_vec();
    d.extend(c.to_le_bytes());
    d.extend(xf.to_le_bytes());
    d
}

fn formula_rec(out: &mut Vec<u8>, r: usize, c: u16, cached: f64, rgce: &[u8]) {
    let mut d = cell_head(r, c, 15);
    d.extend(cached.to_le_bytes());
    d.extend(0u16.to_le_bytes());
    d.extend(0u32.to_le_bytes());
    d.extend((rgce.len() as u16).to_le_bytes());
    d.extend(rgce);
    rec(out, 0x0006, &d);
}

/// An ordinary sheet: per row a date, a text, an amount, a formula and a boolean.
fn biff_rows(rows: usize) -> Vec<u8> {
    let strings: Vec<String> =
        (0..rows).map(|i| if i % 2 == 0 { format!("입금자{i} 홍길동") } else { format!("memo {i}") }).collect();
    biff_book(&strings, |g| {
        for i in 0..rows {
            // BIFF8 rows stop at 65,536: wrap around (later cells replace earlier ones)
            let r = i % 65_536;
            let mut d = cell_head(r, 0, 17);
            d.extend(((45_000 + i % 3000) as u32 * 4 + 2).to_le_bytes());
            rec(g, 0x027E, &d);
            let mut d = cell_head(r, 1, 15);
            d.extend((i as u32).to_le_bytes());
            rec(g, 0x00FD, &d);
            let mut d = cell_head(r, 2, 16);
            d.extend((i as f64 * 1000.5).to_le_bytes());
            rec(g, 0x0203, &d);
            // C{r}*2+1
            let mut f = vec![0x24];
            f.extend((r as u16).to_le_bytes());
            f.extend((2u16 | 0xC000).to_le_bytes());
            f.extend([0x1E, 2, 0, 0x05, 0x1E, 1, 0, 0x03]);
            formula_rec(g, r, 3, i as f64 * 2001.0 + 1.0, &f);
            let mut d = cell_head(r, 4, 15);
            d.extend([(i % 2) as u8, 0]);
            rec(g, 0x0205, &d);
        }
    })
}

/// Formulas of 64 KiB: a chain of `A1+` (left-deep), `A1+(A1+(...))` written without
/// parentheses (right-deep) and `((((A1))))`.
fn biff_chains(formulas: usize) -> Vec<u8> {
    biff_book(&[], |g| {
        let refs = 6_000;
        let a1 = [0x24u8, 0, 0, 0, 0xC0];
        for i in 0..formulas {
            let mut f = Vec::with_capacity(65_000);
            match i % 3 {
                0 => {
                    f.extend(a1);
                    for _ in 1..refs {
                        f.extend(a1);
                        f.push(0x03);
                    }
                }
                1 => {
                    for _ in 0..refs {
                        f.extend(a1);
                    }
                    f.extend(std::iter::repeat_n(0x03u8, refs - 1));
                }
                _ => {
                    f.extend(a1);
                    f.extend(std::iter::repeat_n(0x15u8, 60_000));
                }
            }
            formula_rec(g, i % 65_536, 0, 1.0, &f);
        }
    })
}

/// One shared formula of 64 KiB (parentheses around a relative reference) used by every
/// cell.
fn biff_shared(cells: usize) -> Vec<u8> {
    biff_book(&[], |g| {
        let mut toks = vec![0x2Cu8, 0, 0, 0xFF, 0xFF];
        toks.extend(std::iter::repeat_n(0x15u8, 65_000));
        let last = (cells.min(65_536) - 1) as u16;
        let exp = [0x01u8, 0, 0, 1, 0];
        formula_rec(g, 0, 1, 1.0, &exp);
        let mut sh = Vec::new();
        sh.extend(0u16.to_le_bytes());
        sh.extend(last.to_le_bytes());
        sh.extend([1u8, 1, 0, 0]);
        sh.extend((toks.len() as u16).to_le_bytes());
        sh.extend(&toks);
        // longer than Excel's 8,224-byte records: a hostile file may say 65,015
        rec(g, 0x04BC, &sh);
        for i in 1..cells {
            formula_rec(g, i % 65_536, 1, 1.0, &exp);
        }
    })
}

fn html_rows(rows: usize) -> Vec<u8> {
    let mut s = String::from(
        "<html><head><meta http-equiv=Content-Type content=\"text/html; charset=utf-8\"><style>.amt{mso-number-format:\"\\#\\,\\#\\#0\";}</style></head><body>\
<table border=1><tr><th>일자</th><th>적요</th><th>금액</th><th>메모</th></tr>",
    );
    for i in 0..rows {
        if i % 10 == 0 {
            s.push_str(&format!("<tr><td rowspan=2>2026-03-{:02}</td>", i % 28 + 1));
        } else if i % 10 == 1 {
            s.push_str("<tr>");
        } else {
            s.push_str(&format!("<tr><td>2026/03/{:02}</td>", i % 28 + 1));
        }
        s.push_str(&format!(
            "<td>입금 &amp; 이체 {i}&nbsp;건</td><td class=amt>{},{:03}</td><td style=\"mso-number-format:'\\@'\">00{i}<br>줄</td></tr>\n",
            i / 1000 + 1,
            i % 1000
        ));
    }
    s.push_str("</table></body></html>");
    s.into_bytes()
}

fn html_hostile(units: usize) -> Vec<u8> {
    let mut s = String::new();
    for i in 0..units {
        match i % 4 {
            0 => s.push_str("<table><tr><td>"),
            1 => s.push_str("<td colspan=3 rowspan=2 a=1 b=2 c=3 d=4 e=5 f=6 g=7 h=8>&amp&lt&#&#x&q;"),
            2 => s.push_str("<!-- <td> --><script>x<td</script><x:Name>n</x:Name>"),
            _ => s.push_str("1,234<br><br>&#12345;</td>"),
        }
    }
    s.into_bytes()
}

fn xml_rows(rows: usize) -> Vec<u8> {
    let mut s = String::from(
        "<?xml version=\"1.0\"?>\n<Workbook xmlns=\"urn:schemas-microsoft-com:office:spreadsheet\" \
xmlns:ss=\"urn:schemas-microsoft-com:office:spreadsheet\"><Styles><Style ss:ID=\"d\"><NumberFormat ss:Format=\"Short Date\"/></Style>\
<Style ss:ID=\"a\"><NumberFormat ss:Format=\"#,##0\"/></Style></Styles><Worksheet ss:Name=\"내역\"><Table>\n",
    );
    for i in 0..rows {
        s.push_str(&format!(
            "<Row><Cell ss:StyleID=\"d\"><Data ss:Type=\"DateTime\">2026-03-{:02}T00:00:00.000</Data></Cell>\
<Cell><Data ss:Type=\"String\">입금 &amp; 이체 {i}</Data></Cell><Cell ss:StyleID=\"a\"><Data ss:Type=\"Number\">{}</Data></Cell>\
<Cell ss:Formula=\"=R[-1]C+RC[-1]\"><Data ss:Type=\"Number\">1</Data></Cell></Row>\n",
            i % 28 + 1,
            i * 1000
        ));
    }
    s.push_str("</Table></Worksheet></Workbook>");
    s.into_bytes()
}

/// A compound file of `dir` directory sectors (4 empty streams each) and a mini FAT of
/// `mini` sectors: a reader that sizes a fresh visited array by the mini FAT for every
/// stream takes time `dir * mini`.
fn cfb_many(dir: usize, mini: usize) -> Vec<u8> {
    const END: u32 = 0xFFFF_FFFE;
    let mut n_fat = 1;
    while n_fat * 128 < n_fat + dir + mini {
        n_fat += 1;
    }
    assert!(n_fat <= 109);
    let mut h = vec![0u8; 512];
    h[..8].copy_from_slice(&[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1]);
    let put = |h: &mut Vec<u8>, at: usize, v: u32| h[at..at + 4].copy_from_slice(&v.to_le_bytes());
    h[24..26].copy_from_slice(&0x3Eu16.to_le_bytes());
    h[26..28].copy_from_slice(&3u16.to_le_bytes());
    h[28..30].copy_from_slice(&0xFFFEu16.to_le_bytes());
    h[30..32].copy_from_slice(&9u16.to_le_bytes());
    h[32..34].copy_from_slice(&6u16.to_le_bytes());
    put(&mut h, 44, n_fat as u32);
    put(&mut h, 48, n_fat as u32);
    put(&mut h, 56, 4096);
    put(&mut h, 60, (n_fat + dir) as u32);
    put(&mut h, 64, mini as u32);
    put(&mut h, 68, END);
    for k in 0..109 {
        put(&mut h, 76 + 4 * k, if k < n_fat { k as u32 } else { 0xFFFF_FFFF });
    }
    let mut fat = vec![0xFFFF_FFFFu32; n_fat * 128];
    for e in fat.iter_mut().take(n_fat) {
        *e = 0xFFFF_FFFD;
    }
    for (start, len) in [(n_fat, dir), (n_fat + dir, mini)] {
        for k in 0..len {
            fat[start + k] = if k + 1 < len { (start + k + 1) as u32 } else { END };
        }
    }
    for v in fat {
        h.extend(v.to_le_bytes());
    }
    let n_ent = dir * 4;
    for i in 0..n_ent {
        let mut e = vec![0u8; 128];
        let name: &[u8] = if i == 0 { b"R\0o\0o\0t\0\0\0" } else { b"s\0\0\0" };
        e[..name.len()].copy_from_slice(name);
        e[64..66].copy_from_slice(&(name.len() as u16).to_le_bytes());
        e[66] = if i == 0 { 5 } else { 2 };
        e[68..72].copy_from_slice(&u32::MAX.to_le_bytes());
        let right = if i > 0 && i + 1 < n_ent { (i + 1) as u32 } else { u32::MAX };
        e[72..76].copy_from_slice(&right.to_le_bytes());
        let child = if i == 0 { 1 } else { u32::MAX };
        e[76..80].copy_from_slice(&child.to_le_bytes());
        e[116..120].copy_from_slice(&END.to_le_bytes());
        h.extend(e);
    }
    // a mini FAT of free entries
    h.extend(std::iter::repeat_n(0xFFu8, mini * 512));
    h
}

fn best_of_3(f: &dyn Fn()) -> f64 {
    (0..3)
        .map(|_| {
            let t = Instant::now();
            f();
            t.elapsed().as_secs_f64()
        })
        .fold(f64::MAX, f64::min)
}

fn read_biff(b: &[u8]) {
    let wb = biff8::open(b).unwrap();
    let t = wb.read(0).unwrap();
    assert!(!t.rows.is_empty());
}

fn read_html(b: &[u8]) {
    let wb = html::open(b).unwrap();
    for i in 0..wb.sheets().len() {
        let _ = wb.read(i);
    }
}

fn read_xml(b: &[u8]) {
    let wb = xml2003::open(b).unwrap();
    wb.read(0).unwrap();
}

fn linear(name: &str, n: usize, make: &dyn Fn(usize) -> Vec<u8>, run: &dyn Fn(&[u8]), max_ratio: f64) {
    let a = make(n);
    let b = make(4 * n);
    let ta = best_of_3(&|| run(&a));
    let tb = best_of_3(&|| run(&b));
    let ratio = tb / ta.max(1e-4);
    println!(
        "robust: {name}: {:.1} MB in {:.0} ms, 4x in {:.0} ms ({ratio:.1}x)",
        a.len() as f64 / 1e6,
        ta * 1e3,
        tb * 1e3
    );
    assert!(ratio < max_ratio, "{name}: 4x the input took {ratio:.1}x the time");
}

#[test]
fn linear_time() {
    linear("BIFF8 rows", 30_000, &biff_rows, &read_biff, 7.0);
    linear("BIFF8 formula chains", 24, &biff_chains, &read_biff, 7.0);
    linear(
        "BIFF8 64 KiB shared formula",
        50,
        &biff_shared,
        &|b| {
            let wb = biff8::open(b).unwrap();
            let _ = wb.read(0);
        },
        7.0,
    );
    linear("HTML rows", 15_000, &html_rows, &read_html, 7.0);
    linear("HTML hostile", 120_000, &html_hostile, &read_html, 7.0);
    linear("Excel 2003 XML rows", 10_000, &xml_rows, &read_xml, 7.0);
    linear(
        "compound file of many streams (x10)",
        1_500,
        &|n| cfb_many(n, n),
        &|b| {
            for _ in 0..10 {
                assert_eq!(xlslegacy::open(b).err(), Some(Error::Missing(String::from("Workbook stream"))));
            }
        },
        7.0,
    );
}

/// `make verify-full`: 25 MB against 100 MB of each kind.
#[test]
#[ignore]
fn hundred_mb() {
    let per_mb = |make: &dyn Fn(usize) -> Vec<u8>| make(1000).len() as f64 / 1000.0 / 1e6;
    for (name, make, run) in [
        ("BIFF8", &biff_rows as &dyn Fn(usize) -> Vec<u8>, &read_biff as &dyn Fn(&[u8])),
        ("HTML", &html_rows, &read_html),
        ("Excel 2003 XML", &xml_rows, &read_xml),
    ] {
        let rows = (25.0 / per_mb(make)) as usize;
        let a = make(rows);
        let b = make(4 * rows);
        let t = Instant::now();
        run(&a);
        let ta = t.elapsed().as_secs_f64();
        let t = Instant::now();
        run(&b);
        let tb = t.elapsed().as_secs_f64();
        println!(
            "hundred_mb: {name}: {:.0} MB in {:.2} s, {:.0} MB in {:.2} s ({:.1}x)",
            a.len() as f64 / 1e6,
            ta,
            b.len() as f64 / 1e6,
            tb,
            tb / ta
        );
        assert!(b.len() >= 100_000_000);
        assert!(tb / ta < 6.0, "{name}: 4x the input took {:.1}x the time", tb / ta);
    }
}
