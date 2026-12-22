//! The rows of a sheet that Excel does not show: a filter left them out, or someone hid them.
//! The readers (`xlsxread`, `xlslegacy`) give those rows like any other, so this goes over
//! the file once more to say which they are. All rows are counted from 0, in order.

use xlslegacy::{Kind, MAX_ROWS, cfb};

/// The hidden rows of a sheet part of an `.xlsx` (`xl/worksheets/sheet1.xml`).
pub fn xlsx(part: &[u8]) -> Vec<usize> {
    use xlsxread::xml::{Ev, Parser, decode};
    let text = decode(part);
    let mut out = Vec::new();
    if !text.contains("hidden=") {
        return out;
    }
    let mut p = Parser::new(&text);
    let mut next = 0;
    while let Ok(Some(ev)) = p.next() {
        match ev {
            Ev::Start { name: "row", .. } => {
                let at = number(p.attr("r")).map_or(next, |n| n - 1);
                if matches!(p.attr("hidden"), Some("1" | "true")) {
                    out.push(at);
                }
                next = at + 1;
            }
            Ev::End { name: "sheetData" } => break,
            _ => {}
        }
    }
    out.sort_unstable();
    out
}

/// The hidden rows of sheet `index` of an old workbook: Excel 97-2003 or Excel 2003 XML
/// (none are known for an HTML table).
pub fn xls(bytes: &[u8], index: usize) -> Vec<usize> {
    let mut out = match xlslegacy::detect(bytes) {
        Kind::Biff => biff(bytes, index).unwrap_or_default(),
        Kind::Cfb => {
            let streams = cfb::read_streams(bytes).unwrap_or_default();
            let find = |name: &str| streams.iter().find(|(n, _)| n.eq_ignore_ascii_case(name));
            let book = find("Workbook").or_else(|| find("Book"));
            book.and_then(|(_, s)| biff(s, index)).unwrap_or_default()
        }
        Kind::Xml2003 => xml2003(bytes, index),
        _ => Vec::new(),
    };
    out.sort_unstable();
    out
}

/// A count or a position from 1 in an attribute.
fn number(attr: Option<&str>) -> Option<usize> {
    attr.and_then(|n| n.trim().parse().ok()).filter(|&n| n >= 1)
}

fn xml2003(bytes: &[u8], index: usize) -> Vec<usize> {
    use xlslegacy::xml::{Ev, Parser, decode};
    let text = decode(bytes);
    let mut p = Parser::new(&text);
    let (mut sheets, mut next) = (0, 0);
    let mut hidden = Vec::new();
    while let Ok(Some(ev)) = p.next() {
        match ev {
            Ev::Start { name: "Worksheet", .. } => sheets += 1,
            Ev::Start { name: "Row", .. } if sheets == index + 1 => {
                let at = number(p.attr("Index")).map_or(next, |n| n - 1).min(MAX_ROWS);
                // the same row this many times more
                let span = number(p.attr("Span")).unwrap_or(0).min(MAX_ROWS);
                next = (at + span + 1).min(MAX_ROWS);
                if p.attr("Hidden") == Some("1") {
                    hidden.push((at, next));
                }
            }
            _ => {}
        }
    }
    // each row once, however many `Row`s stand for it
    hidden.sort_unstable();
    let (mut out, mut end) = (Vec::new(), 0);
    for (from, to) in hidden {
        out.extend(from.max(end)..to);
        end = end.max(to);
    }
    out
}

/// The records of a `Workbook` stream (MS-XLS): a `BOUNDSHEET` for each sheet says where it
/// starts, and in the sheet a `ROW` whose options have bit 5 (`fDyZero`) is hidden.
fn biff(stream: &[u8], index: usize) -> Option<Vec<usize>> {
    const BOF: usize = 0x0809;
    const EOF: usize = 0x000A;
    const BOUNDSHEET: usize = 0x0085;
    const ROW: usize = 0x0208;
    let u16_at = |b: &[u8], o: usize| Some(usize::from(*b.get(o)?) | usize::from(*b.get(o + 1)?) << 8);
    // the substream at `at`, up to its own EOF (an embedded chart has one, too)
    let walk = |at: usize, each: &mut dyn FnMut(usize, &[u8])| -> Option<()> {
        let (mut rest, mut depth) = (stream.get(at..)?, 0);
        loop {
            let data = rest.get(4..4 + u16_at(rest, 2)?)?;
            match u16_at(rest, 0)? {
                BOF => depth += 1,
                _ if depth == 0 => return None,
                EOF if depth == 1 => return Some(()),
                EOF => depth -= 1,
                typ if depth == 1 => each(typ, data),
                _ => {}
            }
            rest = &rest[4 + data.len()..];
        }
    };
    // a stream that does not start with the workbook's own records is one sheet
    let mut starts = Vec::new();
    if u16_at(stream, 6)? == 0x0005 {
        walk(0, &mut |typ, data| {
            if typ == BOUNDSHEET {
                starts.push(u16_at(data, 0).zip(u16_at(data, 2)).map_or(usize::MAX, |(lo, hi)| lo | hi << 16));
            }
        })?;
    } else {
        starts.push(0);
    }
    let mut out = Vec::new();
    walk(*starts.get(index)?, &mut |typ, data| {
        if typ == ROW && u16_at(data, 12).is_some_and(|options| options & 0x20 != 0) {
            out.extend(u16_at(data, 0));
        }
    })?;
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(typ: u16, data: &[u8]) -> Vec<u8> {
        [&typ.to_le_bytes(), &(data.len() as u16).to_le_bytes(), data].concat()
    }

    fn bof(kind: u16) -> Vec<u8> {
        let mut d = vec![0u8; 16];
        d[..2].copy_from_slice(&0x0600u16.to_le_bytes());
        d[2..4].copy_from_slice(&kind.to_le_bytes());
        record(0x0809, &d)
    }

    /// A sheet with a one-letter cell in each of `rows` rows.
    fn sheet(rows: u16, hidden: &[u16]) -> Vec<u8> {
        let mut s = bof(0x0010);
        for r in 0..rows {
            let options = if hidden.contains(&r) { 0x20 } else { 0 };
            s.extend(record(
                0x0208,
                &[&r.to_le_bytes()[..], &[0, 0, 1, 0, 0, 1, 0, 0, 0, 0, options, 1, 15, 0]].concat(),
            ));
        }
        // an embedded chart with a row record of its own
        s.extend(bof(0x0020));
        s.extend(record(0x0208, &[0, 0, 0, 0, 1, 0, 0, 1, 0, 0, 0, 0, 0x20, 1, 15, 0]));
        s.extend(record(0x000A, &[]));
        for r in 0..rows {
            s.extend(record(0x0204, &[&r.to_le_bytes()[..], &[0, 0, 0, 0, 1, 0, 0, b'a']].concat()));
        }
        s.extend(record(0x000A, &[]));
        s
    }

    #[test]
    fn rows_of_an_old_workbook() {
        let sheets = [sheet(3, &[]), sheet(5, &[1, 4])];
        let globals = |starts: [usize; 2]| {
            let mut g = bof(0x0005);
            for (at, name) in starts.into_iter().zip([b'x', b'y']) {
                g.extend(record(0x0085, &[&(at as u32).to_le_bytes()[..], &[0, 0, 1, 0, name]].concat()));
            }
            g.extend(record(0x000A, &[]));
            g
        };
        let first = globals([0, 0]).len();
        let book = [globals([first, first + sheets[0].len()]), sheets.concat()].concat();
        assert_eq!(xlslegacy::open(&book).unwrap().read(1).unwrap().rows.len(), 5, "the reader reads it too");
        assert_eq!(xls(&book, 0), []);
        assert_eq!(xls(&book, 1), [1, 4]);
        assert_eq!(xls(&book, 2), []);
        assert_eq!(xls(&sheet(4, &[2]), 0), [2], "one sheet without a workbook around it");
        for cut in 0..book.len() {
            xls(&book[..cut], 1);
        }
    }

    #[test]
    fn rows_of_an_xml_workbook() {
        let xml = "<?xml version=\"1.0\"?><Workbook xmlns=\"urn:schemas-microsoft-com:office:spreadsheet\" \
                   xmlns:ss=\"urn:schemas-microsoft-com:office:spreadsheet\">\
                   <Worksheet ss:Name=\"a\"><Table><Row ss:Hidden=\"1\"/></Table></Worksheet>\
                   <Worksheet ss:Name=\"b\"><Table><Row/><Row ss:Hidden=\"1\"/><Row ss:Index=\"5\" ss:Span=\"1\" ss:Hidden=\"1\"/>\
                   <Row/><Row ss:Hidden=\"1\"/></Table></Worksheet></Workbook>";
        assert_eq!(xls(xml.as_bytes(), 0), [0]);
        assert_eq!(xls(xml.as_bytes(), 1), [1, 4, 5, 7]);
        // 40,000 of these stand for 40 billion rows
        for row in [
            "<Row ss:Span=\"1048575\" ss:Hidden=\"1\"/>",
            "<Row ss:Index=\"1\" ss:Span=\"4294967295\" ss:Hidden=\"1\"/>",
        ] {
            let many = xml.replace(
                "<Row ss:Hidden=\"1\"/></Table></Worksheet><",
                &format!("{}</Table></Worksheet><", row.repeat(40_000)),
            );
            assert!(xls(many.as_bytes(), 0).into_iter().eq(0..MAX_ROWS));
        }
    }

    #[test]
    fn rows_of_a_sheet_part() {
        let part =
            b"<worksheet><cols><col hidden=\"1\"/></cols><sheetData><row r=\"1\"/><row r=\"3\" hidden=\"true\"/>\
                     <row hidden=\"1\"/><row r=\"9\" hidden=\"0\"/><row r=\"2\" hidden=\"1\"/></sheetData></worksheet>";
        assert_eq!(xlsx(part), [1, 2, 3]);
        assert_eq!(xlsx(b"<worksheet><sheetData><row r=\"1\"/></sheetData></worksheet>"), []);
    }
}
