//! What a file is, from its first bytes: the package formats this crate reads
//! (inside a ZIP), and the old or foreign formats it refuses with a reason.

/// The format of a whole file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sniff {
    /// A ZIP archive: `.docx`, `.hwpx`, `.odt` (unpack it, then [`crate::detect`]).
    Zip,
    /// Old binary Hangul (HWP 5, `.hwp`, a compound file).
    Hwp5,
    /// Hangul 97 and earlier (HWP 3).
    Hwp3,
    /// Old binary Word (`.doc`).
    Doc,
    /// A password-protected Office file (an encrypted package in a compound file).
    Encrypted,
    /// Another compound-file format (`.xls`, `.ppt`, ...).
    Cfb,
    /// Rich Text Format.
    Rtf,
    /// PDF.
    Pdf,
    /// Some XML document (flat ODT, HWPML, Word 2003 XML).
    Xml,
    /// Text: UTF-8 without NUL bytes (an empty file too).
    Text,
    /// Anything else.
    Unknown,
}

impl Sniff {
    /// Whether this crate can read the format (after unpacking a ZIP).
    pub fn readable(self) -> bool {
        matches!(self, Sniff::Zip | Sniff::Text)
    }

    /// A short message for people, in Korean: what the file is and what to do.
    pub fn message(self) -> &'static str {
        match self {
            Sniff::Zip | Sniff::Text => "읽을 수 있는 파일이에요.",
            Sniff::Hwp5 => {
                "옛 한글 파일(.hwp)이에요. 한글에서 [파일 → 다른 이름으로 저장]으로 파일 형식을 HWPX(*.hwpx)로 골라 저장한 뒤 다시 넣어 주세요."
            }
            Sniff::Hwp3 => {
                "한글 97 이전에 만든 한글 파일(.hwp)이에요. 한글에서 HWPX(*.hwpx)로 저장한 뒤 다시 넣어 주세요."
            }
            Sniff::Doc => {
                "옛 워드 파일(.doc)이에요. 워드에서 [다른 이름으로 저장]으로 파일 형식을 Word 문서(*.docx)로 골라 저장한 뒤 다시 넣어 주세요."
            }
            Sniff::Encrypted => {
                "암호가 걸린 문서예요. 문서를 연 프로그램에서 암호를 해제하고 저장한 뒤 다시 넣어 주세요."
            }
            Sniff::Cfb => {
                "읽을 수 없는 옛 오피스 형식이에요. 워드(DOCX), 한글(HWPX), ODT로 저장한 뒤 다시 넣어 주세요."
            }
            Sniff::Rtf => "RTF 문서예요. 워드나 한글에서 DOCX 또는 HWPX로 저장한 뒤 다시 넣어 주세요.",
            Sniff::Pdf => "PDF 파일은 이 도구가 읽지 못해요. 원본 문서(DOCX, HWPX, ODT)를 넣어 주세요.",
            Sniff::Xml => "XML 한 파일로 된 문서예요. 워드(DOCX), 한글(HWPX), ODT로 저장한 뒤 다시 넣어 주세요.",
            Sniff::Unknown => {
                "알 수 없는 파일 형식이에요. 워드(DOCX), 한글(HWPX), ODT, 텍스트(TXT) 파일을 넣어 주세요."
            }
        }
    }
}

fn has_utf16(hay: &[u8], name: &str) -> bool {
    let pat: alloc::vec::Vec<u8> = name.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
    hay.windows(pat.len()).any(|w| w == pat.as_slice())
}

/// The format of a whole file from its bytes.
pub fn sniff(b: &[u8]) -> Sniff {
    if b.starts_with(b"PK\x03\x04") || b.starts_with(b"PK\x05\x06") {
        return Sniff::Zip;
    }
    if b.starts_with(&[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1]) {
        // Directory entries hold UTF-16LE stream names; look at the whole file
        // (directory sectors can sit anywhere).
        if has_utf16(b, "EncryptedPackage") {
            return Sniff::Encrypted;
        }
        if has_utf16(b, "HwpSummaryInformation") || has_utf16(b, "FileHeader") && has_utf16(b, "BodyText") {
            return Sniff::Hwp5;
        }
        if has_utf16(b, "WordDocument") {
            return Sniff::Doc;
        }
        return Sniff::Cfb;
    }
    if b.starts_with(b"HWP Document File") {
        return Sniff::Hwp3;
    }
    if b.starts_with(b"{\\rtf") {
        return Sniff::Rtf;
    }
    if b.starts_with(b"%PDF-") {
        return Sniff::Pdf;
    }
    let body = b.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(b);
    if b.starts_with(b"\xFF\xFE<\0") || b.starts_with(b"\xFE\xFF\0<") {
        return Sniff::Xml;
    }
    if b.contains(&0) {
        return Sniff::Unknown;
    }
    if core::str::from_utf8(body).is_err() {
        // Legacy encodings (CP949) are text too; the caller decodes them.
        return if body.iter().any(|&c| c < 0x09) { Sniff::Unknown } else { Sniff::Text };
    }
    let t = body.iter().position(|c| !c.is_ascii_whitespace()).map_or(&body[..0], |i| &body[i..]);
    if t.starts_with(b"<?xml") || t.starts_with(b"<office:document") {
        return Sniff::Xml;
    }
    Sniff::Text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sniffs() {
        assert_eq!(sniff(b"PK\x03\x04rest"), Sniff::Zip);
        let mut cfb = alloc::vec![0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
        cfb.extend("FileHeader\0BodyText".encode_utf16().flat_map(|u| u.to_le_bytes()));
        assert_eq!(sniff(&cfb), Sniff::Hwp5);
        assert_eq!(sniff(b"HWP Document File V3.00 \x1a"), Sniff::Hwp3);
        assert_eq!(sniff("가나다\n".as_bytes()), Sniff::Text);
        assert_eq!(sniff(b"<?xml version='1.0'?><a/>"), Sniff::Xml);
        assert_eq!(sniff(b"%PDF-1.7"), Sniff::Pdf);
    }
}
