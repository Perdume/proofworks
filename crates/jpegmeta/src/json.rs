//! `Info` as JSON, by hand (no serde): the WASM glue hands this to the page.
use crate::{Id, Info, Warning};
use alloc::string::String;
use core::fmt::Write;

fn id(s: &mut String, id: &Id) {
    match id {
        Id::Marker(m) => {
            let _ = write!(s, "\"{}\"", marker_name(*m));
        }
        Id::Chunk(c) => {
            s.push('"');
            for &b in c {
                if (0x20..0x7F).contains(&b) && b != b'"' && b != b'\\' {
                    s.push(b as char);
                } else {
                    let _ = write!(s, "\\u{:04x}", b);
                }
            }
            s.push('"');
        }
        Id::Trailer => s.push_str("\"trailer\""),
    }
}

/// Conventional marker names (`APP1`, `SOF2`, `SOS`, ...); others as `FFxx`.
pub(crate) fn marker_name(m: u8) -> String {
    let mut s = String::new();
    let _ = match m {
        0xD8 => write!(s, "SOI"),
        0xD9 => write!(s, "EOI"),
        0xDA => write!(s, "SOS"),
        0xDB => write!(s, "DQT"),
        0xC4 => write!(s, "DHT"),
        0xCC => write!(s, "DAC"),
        0xDD => write!(s, "DRI"),
        0xDC => write!(s, "DNL"),
        0xFE => write!(s, "COM"),
        0xC0..=0xCF => write!(s, "SOF{}", m - 0xC0),
        0xD0..=0xD7 => write!(s, "RST{}", m - 0xD0),
        0xE0..=0xEF => write!(s, "APP{}", m - 0xE0),
        _ => write!(s, "FF{m:02X}"),
    };
    s
}

/// A JSON string literal.
fn string(s: &mut String, t: &str) {
    s.push('"');
    for c in t.chars() {
        match c {
            '"' => s.push_str("\\\""),
            '\\' => s.push_str("\\\\"),
            c if (c as u32) < 0x20 || c == '\u{2028}' || c == '\u{2029}' => {
                let _ = write!(s, "\\u{:04x}", c as u32);
            }
            c => s.push(c),
        }
    }
    s.push('"');
}

fn opt_string(s: &mut String, key: &str, v: Option<&str>) {
    let _ = write!(s, "\"{key}\":");
    match v {
        Some(t) => string(s, t),
        None => s.push_str("null"),
    }
    s.push(',');
}

fn num(s: &mut String, x: f64) {
    if x.is_finite() {
        let _ = write!(s, "{x}");
    } else {
        s.push_str("null");
    }
}

pub(crate) fn info(i: &Info) -> String {
    let mut s = String::with_capacity(256 + 64 * i.segments.len());
    let _ = write!(
        s,
        "{{\"format\":\"{}\",\"width\":{},\"height\":{},\"components\":{},\"progressive\":{},\"animated\":{},",
        i.format.name(),
        i.width,
        i.height,
        i.components,
        i.progressive,
        i.animated
    );
    match i.orientation {
        Some(o) => {
            let _ = write!(s, "\"orientation\":{o},");
        }
        None => s.push_str("\"orientation\":null,"),
    }
    match &i.dpi {
        Some(d) => {
            s.push_str("\"dpi\":{\"x\":");
            num(&mut s, d.x);
            s.push_str(",\"y\":");
            num(&mut s, d.y);
            let src = match d.source {
                crate::DpiSource::Jfif => "jfif",
                crate::DpiSource::Exif => "exif",
                crate::DpiSource::Phys => "phys",
            };
            let _ = write!(s, ",\"source\":\"{src}\"}},");
        }
        None => s.push_str("\"dpi\":null,"),
    }
    let _ = write!(s, "\"has_gps\":{},", i.has_gps);
    match &i.gps {
        Some(g) => {
            s.push_str("\"gps\":{\"lat\":");
            num(&mut s, g.lat);
            s.push_str(",\"lon\":");
            num(&mut s, g.lon);
            s.push_str("},");
        }
        None => s.push_str("\"gps\":null,"),
    }
    let _ = write!(s, "\"has_thumbnail\":{},", i.has_thumbnail);
    match &i.taken {
        Some(t) => {
            let _ = write!(s, "\"taken\":\"{}\",\"taken_tag\":\"{}\",", t.iso(), t.tag.name());
            match t.subsec_ms {
                Some(ms) => {
                    let _ = write!(s, "\"taken_subsec_ms\":{ms},");
                }
                None => s.push_str("\"taken_subsec_ms\":null,"),
            }
        }
        None => s.push_str("\"taken\":null,\"taken_tag\":null,\"taken_subsec_ms\":null,"),
    }
    opt_string(&mut s, "make", i.make.as_deref());
    opt_string(&mut s, "model", i.model.as_deref());
    s.push_str("\"segments\":[");
    for (k, g) in i.segments.iter().enumerate() {
        if k > 0 {
            s.push(',');
        }
        let _ = write!(s, "{{\"kind\":\"{}\",\"id\":", g.kind.name());
        id(&mut s, &g.id);
        let _ = write!(s, ",\"offset\":{},\"len\":{}}}", g.offset, g.len);
    }
    s.push_str("],\"warnings\":[");
    for (k, w) in i.warnings.iter().enumerate() {
        if k > 0 {
            s.push(',');
        }
        let _ = match w {
            Warning::Truncated => write!(s, "{{\"kind\":\"truncated\"}}"),
            Warning::Junk { offset, len } => write!(s, "{{\"kind\":\"junk\",\"offset\":{offset},\"len\":{len}}}"),
            Warning::BadCrc { offset } => write!(s, "{{\"kind\":\"bad_crc\",\"offset\":{offset}}}"),
            Warning::BadExif { offset } => write!(s, "{{\"kind\":\"bad_exif\",\"offset\":{offset}}}"),
        };
    }
    s.push_str("]}");
    s
}
