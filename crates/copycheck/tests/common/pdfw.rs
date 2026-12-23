//! Small PDF files written by hand: one content stream per page, a Korean font that is not
//! embedded (`F1`, `/UniKS-UCS2-H`: the codes are Unicode), one that does not say what its
//! codes are (`F2`) and a grey picture (`Im1`).

fn hex(text: &str) -> String {
    text.encode_utf16().map(|u| format!("{u:04X}")).collect()
}

/// Text at (x, y) in points from the bottom left corner. `mode` 3 is not drawn (the text
/// layer a scanner program puts under its picture).
pub fn show_mode(x: f64, y: f64, size: f64, mode: u8, text: &str) -> String {
    format!("BT {mode} Tr /F1 {size} Tf {x} {y} Td <{}> Tj ET\n", hex(text))
}

/// As many letters as in `text`, of a font that does not say which they are.
pub fn nameless(x: f64, y: f64, size: f64, text: &str) -> String {
    format!("BT /F2 {size} Tf {x} {y} Td <{}> Tj ET\n", hex(text))
}

pub fn show(x: f64, y: f64, size: f64, text: &str) -> String {
    show_mode(x, y, size, 0, text)
}

/// The picture over a box.
pub fn picture(x: f64, y: f64, w: f64, h: f64) -> String {
    format!("q {w} 0 0 {h} {x} {y} cm /Im1 Do Q\n")
}

/// Lines of `per_line` characters from the top of a column down; the text's own line ends
/// start a new line.
pub fn column(x: f64, top: f64, size: f64, per_line: usize, text: &str) -> String {
    let mut out = String::new();
    let mut y = top;
    for para in text.lines() {
        let cs: Vec<char> = para.chars().collect();
        for l in cs.chunks(per_line) {
            out += &show(x, y, size, &l.iter().collect::<String>());
            y -= size * 1.6;
        }
    }
    out
}

/// A file of A4 pages.
pub fn pdf(pages: &[String]) -> Vec<u8> {
    pdf_sized(595.0, 842.0, pages)
}

pub fn pdf_sized(w: f64, h: f64, pages: &[String]) -> Vec<u8> {
    write(w, h, &pages.iter().map(|p| ("", p.as_str())).collect::<Vec<_>>())
}

/// A4 pages, each with entries for its content stream's dictionary (a `/Filter`).
pub fn pdf_coded(pages: &[(&str, &str)]) -> Vec<u8> {
    write(595.0, 842.0, pages)
}

/// A4 pages with one resource dictionary for them all, as FPDF and TCPDF write it: object 5,
/// with `F1` and a form `X0`, `X1`, … for each of `forms`. `entries` go into every form's own
/// dictionary (its `/Resources`).
pub fn pdf_shared(pages: &[String], forms: &[String], entries: &str) -> Vec<u8> {
    let (first_form, first_page) = (6, 6 + forms.len());
    let mut objs = head(&(0..pages.len()).map(|i| first_page + 2 * i).collect::<Vec<_>>());
    let xs: String = (0..forms.len()).map(|i| format!("/X{i} {} 0 R ", first_form + i)).collect();
    objs.push(format!("<< /Font << /F1 3 0 R >> /XObject << {xs}>> >>").into_bytes());
    for f in forms {
        objs.push(deflated(&format!("/Type /XObject /Subtype /Form /BBox [0 0 595 842] {entries}"), f));
    }
    for (i, p) in pages.iter().enumerate() {
        objs.push(
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Contents {} 0 R /Resources 5 0 R >>",
                first_page + 2 * i + 1
            )
            .into_bytes(),
        );
        objs.push(deflated("", p));
    }
    file(&objs)
}

/// A stream under `/FlateDecode`.
fn deflated(entries: &str, content: &str) -> Vec<u8> {
    let (a, b) = content.bytes().fold((1u32, 0u32), |(a, b), c| {
        let a = (a + u32::from(c)) % 65521;
        (a, (b + a) % 65521)
    });
    let mut data = vec![0x78, 0x9C];
    data.extend(zipkit::deflate::deflate(content.as_bytes(), 6));
    data.extend((b << 16 | a).to_be_bytes());
    let mut out = format!("<< {entries} /Filter /FlateDecode /Length {} >>\nstream\n", data.len()).into_bytes();
    out.extend(data);
    out.extend(b"\nendstream");
    out
}

/// The catalog, the page tree, `F1` and its descendant: objects 1 to 4.
fn head(pages: &[usize]) -> Vec<Vec<u8>> {
    let kids: Vec<String> = pages.iter().map(|n| format!("{n} 0 R")).collect();
    vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        format!("<< /Type /Pages /Kids [{}] /Count {} >>", kids.join(" "), kids.len()).into_bytes(),
        b"<< /Type /Font /Subtype /Type0 /BaseFont /Batang /Encoding /UniKS-UCS2-H /DescendantFonts [4 0 R] >>"
            .to_vec(),
        b"<< /Type /Font /Subtype /CIDFontType0 /BaseFont /Batang /DW 1000 /W [1 95 500] /CIDSystemInfo << /Registry (Adobe) /Ordering (Korea1) /Supplement 1 >> >>"
            .to_vec(),
    ]
}

fn write(w: f64, h: f64, pages: &[(&str, &str)]) -> Vec<u8> {
    let mut objs = head(&(0..pages.len()).map(|i| 8 + 2 * i).collect::<Vec<_>>());
    let mut im = b"<< /Type /XObject /Subtype /Image /Width 8 /Height 8 /BitsPerComponent 8 /ColorSpace /DeviceGray /Length 64 >>\nstream\n".to_vec();
    im.extend([0x80u8; 64]);
    im.extend(b"\nendstream");
    objs.push(im);
    objs.push(
        b"<< /Type /Font /Subtype /Type0 /BaseFont /Nameless /Encoding /Identity-H /DescendantFonts [7 0 R] >>"
            .to_vec(),
    );
    objs.push(
        b"<< /Type /Font /Subtype /CIDFontType0 /BaseFont /Nameless /DW 1000 /CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> >>"
            .to_vec(),
    );
    for (i, (coding, content)) in pages.iter().enumerate() {
        objs.push(
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {w} {h}] /Contents {} 0 R /Resources << /Font << /F1 3 0 R /F2 6 0 R >> /XObject << /Im1 5 0 R >> >> >>",
                9 + 2 * i
            )
            .into_bytes(),
        );
        objs.push(format!("<< /Length {} {coding} >>\nstream\n{content}\nendstream", content.len()).into_bytes());
    }
    file(&objs)
}

fn file(objs: &[Vec<u8>]) -> Vec<u8> {
    let mut out = b"%PDF-1.5\n".to_vec();
    let mut at = Vec::new();
    for (i, o) in objs.iter().enumerate() {
        at.push(out.len());
        out.extend(format!("{} 0 obj\n", i + 1).bytes());
        out.extend(o);
        out.extend(b"\nendobj\n");
    }
    let xref = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).bytes());
    for a in at {
        out.extend(format!("{a:010} 00000 n \n").bytes());
    }
    out.extend(format!("trailer << /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objs.len() + 1).bytes());
    out
}
