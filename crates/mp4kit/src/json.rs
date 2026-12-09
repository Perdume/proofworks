//! Small JSON writer for the CLI and WASM glue (no parser needed).

use crate::{Movie, TrackInfo};
use alloc::format;
use alloc::string::String;

/// `s` as a JSON string literal.
pub fn string(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for ch in s.chars() {
        match ch {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            '\u{2028}' => o.push_str("\\u2028"),
            '\u{2029}' => o.push_str("\\u2029"),
            c if (c as u32) < 0x20 || c == '\u{7f}' => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn fourcc(f: &[u8; 4]) -> String {
    string(&crate::codec::fourcc_str(f))
}

/// Lower-case hex.
pub fn hex(b: &[u8]) -> String {
    let mut s = String::with_capacity(b.len() * 2);
    for x in b {
        s.push_str(&format!("{x:02x}"));
    }
    s
}

/// One track as a JSON object.
pub fn track(t: &TrackInfo) -> String {
    let edits: alloc::vec::Vec<String> = t
        .edits
        .iter()
        .map(|e| format!("{{\"duration\":{},\"media_time\":{},\"rate\":{}}}", e.duration, e.media_time, e.rate))
        .collect();
    let matrix: alloc::vec::Vec<String> = t.matrix.iter().map(|m| format!("{m}")).collect();
    format!(
        concat!(
            "{{\"id\":{},\"kind\":\"{}\",\"handler\":{},\"fourcc\":{},\"codec\":{},\"codec_config\":\"{}\",",
            "\"timescale\":{},\"duration\":{},\"width\":{},\"height\":{},\"display_width\":{},\"display_height\":{},",
            "\"rotation\":{},\"matrix\":[{}],\"language\":{},\"sample_rate\":{},\"channels\":{},\"sample_count\":{},",
            "\"edits\":[{}],\"edit_timescale\":{},\"descriptions\":{},\"samples_past_end\":{}}}"
        ),
        t.id,
        t.kind.name(),
        fourcc(&t.handler),
        fourcc(&t.fourcc),
        string(&t.codec),
        hex(&t.codec_config),
        t.timescale,
        t.duration,
        t.width,
        t.height,
        t.display_width,
        t.display_height,
        t.rotation,
        matrix.join(","),
        string(core::str::from_utf8(&t.language).unwrap_or("und")),
        t.sample_rate,
        t.channels,
        t.sample_count,
        edits.join(","),
        t.edit_timescale,
        t.descriptions,
        t.samples_past_end,
    )
}

/// The whole movie as a JSON object.
pub fn movie(m: &Movie) -> String {
    let brands: alloc::vec::Vec<String> = m.compatible_brands.iter().map(fourcc).collect();
    let tracks: alloc::vec::Vec<String> = m.tracks.iter().map(|t| track(&t.info)).collect();
    format!(
        "{{\"major_brand\":{},\"compatible_brands\":[{}],\"timescale\":{},\"duration\":{},\"fragmented\":{},\"moov_first\":{},\"file_size\":{},\"tracks\":[{}]}}",
        fourcc(&m.major_brand),
        brands.join(","),
        m.timescale,
        m.duration,
        m.fragmented,
        m.moov_first,
        m.file_size,
        tracks.join(",")
    )
}
