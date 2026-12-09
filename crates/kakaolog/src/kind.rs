//! Message kinds and the placeholder / system-phrase tables.

use alloc::vec::Vec;

/// What a message is. Media are exported as placeholder text (`사진`,
/// `이모티콘`, `파일: 보고서.pdf`); the kind is read from that text, so a person
/// who typed exactly `사진` is read as a photo too (the format cannot tell).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[non_exhaustive]
pub enum Kind {
    Text,
    Photo,
    Video,
    Voice,
    File,
    Emoticon,
    Deleted,
    /// Joins, leaves, invitations, hidden messages: lines without a sender.
    System,
}

impl Kind {
    pub const ALL: [Kind; 8] = [
        Kind::Text,
        Kind::Photo,
        Kind::Video,
        Kind::Voice,
        Kind::File,
        Kind::Emoticon,
        Kind::Deleted,
        Kind::System,
    ];

    /// Stable id used by the CLI and JSON.
    pub fn id(self) -> &'static str {
        match self {
            Kind::Text => "text",
            Kind::Photo => "photo",
            Kind::Video => "video",
            Kind::Voice => "voice",
            Kind::File => "file",
            Kind::Emoticon => "emoticon",
            Kind::Deleted => "deleted",
            Kind::System => "system",
        }
    }

    pub fn from_id(id: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.id() == id)
    }

    /// Plain Korean name for a user interface.
    pub fn label_ko(self) -> &'static str {
        match self {
            Kind::Text => "글",
            Kind::Photo => "사진",
            Kind::Video => "동영상",
            Kind::Voice => "음성",
            Kind::File => "파일",
            Kind::Emoticon => "이모티콘",
            Kind::Deleted => "삭제됨",
            Kind::System => "알림",
        }
    }
}

/// Whole-text placeholders (SPEC.md §4).
const EXACT: &[(&str, Kind)] = &[
    ("사진", Kind::Photo),
    ("<사진 읽지 않음>", Kind::Photo),
    ("Photo", Kind::Photo),
    ("Photos", Kind::Photo),
    ("동영상", Kind::Video),
    ("<동영상 읽지 않음>", Kind::Video),
    ("Video", Kind::Video),
    ("음성메시지", Kind::Voice),
    ("음성 메시지", Kind::Voice),
    ("Voice Message", Kind::Voice),
    ("이모티콘", Kind::Emoticon),
    ("(이모티콘)", Kind::Emoticon),
    ("Emoticon", Kind::Emoticon),
    ("Emoticons", Kind::Emoticon),
    ("삭제된 메시지입니다.", Kind::Deleted),
    ("메시지가 삭제되었습니다.", Kind::Deleted),
    ("This message was deleted.", Kind::Deleted),
    ("The message has been deleted.", Kind::Deleted),
];

/// Kind of a message from its (complete) text.
pub(crate) fn classify(text: &str) -> Kind {
    if text.contains('\n') {
        return Kind::Text;
    }
    if let Some(&(_, k)) = EXACT.iter().find(|(p, _)| *p == text) {
        return k;
    }
    if (text.starts_with("파일: ") || text.starts_with("File: ")) && text.len() > "File: ".len() {
        return Kind::File;
    }
    // 사진 3장 / 3 photos
    if let Some(n) = text
        .strip_prefix("사진 ")
        .and_then(|r| r.strip_suffix('장'))
    {
        if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) {
            return Kind::Photo;
        }
    }
    if let Some(n) = text.strip_suffix(" photos") {
        if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) {
            return Kind::Photo;
        }
    }
    Kind::Text
}

/// Endings of untimed system lines in PC exports (SPEC.md §5).
const SYSTEM_SUFFIX: &[&str] = &[
    "님이 들어왔습니다.",
    "님이 나갔습니다.",
    "님을 내보냈습니다.",
    "님을 초대했습니다.",
    "님이 퇴장하셨습니다.",
    "메시지를 가렸습니다.",
    " joined this chatroom.",
    " left this chatroom.",
];

/// A whole line that PC exports write without a time stamp: joins, leaves,
/// invitations, hidden messages.
pub(crate) fn untimed_system(line: &str) -> bool {
    SYSTEM_SUFFIX
        .iter()
        .any(|s| line.len() > s.len() && line.ends_with(s))
}

/// Names a system text mentions (`A님이 B님, C님을 초대했습니다.` gives A, B, C).
pub(crate) fn system_names(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    for suf in [" joined this chatroom.", " left this chatroom."] {
        if let Some(n) = text.strip_suffix(suf) {
            out.push(n);
            return out;
        }
    }
    // Korean: every "<name>님" followed by 이 / 을 / 과 / , / 에.
    let mut start = 0;
    let mut rest = text;
    while let Some(p) = rest.find("님") {
        let after = &rest[p + "님".len()..];
        let delim = ["이 ", "을 ", "과 ", ", ", "에게", "이", "을"]
            .iter()
            .find(|d| after.starts_with(**d));
        let abs = text.len() - rest.len() + p;
        if let Some(d) = delim {
            let name = text[start..abs].trim();
            if !name.is_empty() {
                out.push(name);
            }
            start = abs + "님".len() + d.len();
            rest = &text[start..];
        } else {
            // keep `start`: the name may contain 님 (e.g. "선생님")
            rest = after;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placeholders() {
        assert_eq!(classify("사진"), Kind::Photo);
        assert_eq!(classify("사진 12장"), Kind::Photo);
        assert_eq!(classify("사진 장"), Kind::Text);
        assert_eq!(classify("파일: 보고서.pdf"), Kind::File);
        assert_eq!(classify("이모티콘"), Kind::Emoticon);
        assert_eq!(classify("삭제된 메시지입니다."), Kind::Deleted);
        assert_eq!(classify("사진\n보내줘"), Kind::Text);
    }

    #[test]
    fn system_lines_and_names() {
        assert!(untimed_system("김모임님이 최한라님을 초대했습니다."));
        assert!(!untimed_system("님이 들어왔습니다."));
        assert_eq!(
            system_names("김모임님이 최한라님, 이 서연님을 초대했습니다."),
            ["김모임", "최한라", "이 서연"]
        );
        assert_eq!(system_names("홍길동님이 들어왔습니다."), ["홍길동"]);
        assert_eq!(system_names("담임선생님이 나갔습니다."), ["담임선생"]);
        assert_eq!(system_names("Jay joined this chatroom."), ["Jay"]);
    }
}
