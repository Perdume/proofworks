//! Parse events and their yaml-test-suite text form.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;

use crate::error::Mark;
pub use crate::scanner::ScalarStyle;

/// One parse event. Tags are fully resolved (`!!str` is
/// `tag:yaml.org,2002:str`, a `%TAG` handle is replaced by its prefix, the
/// non-specific tag `!` stays `!`).
#[derive(Clone, Debug, PartialEq)]
pub enum EventKind {
    StreamStart,
    StreamEnd,
    DocumentStart {
        /// Written with `---`.
        explicit: bool,
        /// `%YAML` directive, if any.
        version: Option<(u32, u32)>,
        /// `%TAG` directives of this document, in order (handle, prefix).
        tags: Vec<(String, String)>,
    },
    DocumentEnd {
        /// Written with `...`.
        explicit: bool,
    },
    Alias {
        anchor: String,
    },
    Scalar {
        anchor: Option<String>,
        tag: Option<String>,
        value: String,
        style: ScalarStyle,
    },
    SequenceStart {
        anchor: Option<String>,
        tag: Option<String>,
        flow: bool,
    },
    SequenceEnd,
    MappingStart {
        anchor: Option<String>,
        tag: Option<String>,
        flow: bool,
    },
    MappingEnd,
}

/// An event with the span of input it came from.
#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    pub kind: EventKind,
    pub start: Mark,
    pub end: Mark,
}

fn props(out: &mut String, anchor: &Option<String>, tag: &Option<String>) {
    if let Some(a) = anchor {
        out.push_str(" &");
        out.push_str(a);
    }
    if let Some(t) = tag {
        out.push_str(" <");
        out.push_str(t);
        out.push('>');
    }
}

impl EventKind {
    /// The event as one line of the yaml-test-suite `test.event` format, e.g.
    /// `+MAP {} &a <tag:yaml.org,2002:map>` or `=VAL "foo\nbar`.
    pub fn to_test_line(&self) -> String {
        let mut s = String::new();
        match self {
            EventKind::StreamStart => s.push_str("+STR"),
            EventKind::StreamEnd => s.push_str("-STR"),
            EventKind::DocumentStart { explicit, .. } => {
                s.push_str(if *explicit { "+DOC ---" } else { "+DOC" });
            }
            EventKind::DocumentEnd { explicit } => s.push_str(if *explicit { "-DOC ..." } else { "-DOC" }),
            EventKind::Alias { anchor } => {
                s.push_str("=ALI *");
                s.push_str(anchor);
            }
            EventKind::Scalar { anchor, tag, value, style } => {
                s.push_str("=VAL");
                props(&mut s, anchor, tag);
                s.push(' ');
                s.push(match style {
                    ScalarStyle::Plain => ':',
                    ScalarStyle::SingleQuoted => '\'',
                    ScalarStyle::DoubleQuoted => '"',
                    ScalarStyle::Literal => '|',
                    ScalarStyle::Folded => '>',
                });
                // the escapes of the reference parser's test receiver
                for c in value.chars() {
                    match c {
                        '\\' => s.push_str("\\\\"),
                        '\0' => s.push_str("\\0"),
                        '\x07' => s.push_str("\\a"),
                        '\x08' => s.push_str("\\b"),
                        '\t' => s.push_str("\\t"),
                        '\n' => s.push_str("\\n"),
                        '\x0B' => s.push_str("\\v"),
                        '\x0C' => s.push_str("\\f"),
                        '\r' => s.push_str("\\r"),
                        '\x1B' => s.push_str("\\e"),
                        '\u{85}' => s.push_str("\\N"),
                        '\u{A0}' => s.push_str("\\_"),
                        '\u{2028}' => s.push_str("\\L"),
                        '\u{2029}' => s.push_str("\\P"),
                        c => s.push(c),
                    }
                }
            }
            EventKind::SequenceStart { anchor, tag, flow } => {
                s.push_str(if *flow { "+SEQ []" } else { "+SEQ" });
                props(&mut s, anchor, tag);
            }
            EventKind::SequenceEnd => s.push_str("-SEQ"),
            EventKind::MappingStart { anchor, tag, flow } => {
                s.push_str(if *flow { "+MAP {}" } else { "+MAP" });
                props(&mut s, anchor, tag);
            }
            EventKind::MappingEnd => s.push_str("-MAP"),
        }
        s
    }
}

/// Events as yaml-test-suite `test.event` text (one line each, trailing
/// newline).
pub fn to_test_events(events: &[Event]) -> String {
    let mut out = String::new();
    for e in events {
        let _ = writeln!(out, "{}", e.kind.to_test_line());
    }
    out
}
