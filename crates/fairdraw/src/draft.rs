//! The organizer's keep file (보관 파일): the announcement, the lists and the secret, saved
//! when the commitment card is made and loaded back on the day of the draw (in another
//! browser or on another computer). It is the record without the reveal:
//!
//! ```text
//! fairdraw keep 1
//! # 이 파일에는 추첨 비밀이 들어 있어요. 추첨 결과를 공개하기 전에는 아무에게도 보내지 마세요.
//! == announcement ==
//! <announcement text (drawproof SPEC.md 3.1)>
//! == roster ==
//! <roster-count entries>
//! == slots ==            (kind assign only)
//! <slots-count entries>
//! == fingerprint ==
//! <the announcement's SHA-256, the 약속 번호 published before the draw>
//! == secret ==
//! <secret>
//! ```
//!
//! Lines starting with `#` before the first section are comments. Loading checks that the
//! announcement is canonical and still has the published fingerprint, that the lists are the
//! announced ones and that the secret matches the commitment.

use drawproof::{Announcement, Roster, commitment, sha256};

/// A loaded keep file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Keep {
    pub announcement: Announcement,
    pub roster: Roster,
    pub slots: Option<Roster>,
    pub secret: String,
}

const HEADER: &str = "fairdraw keep 1";
const WARNING: &str = "# 이 파일에는 추첨 비밀이 들어 있어요. 추첨 결과를 공개하기 전에는 아무에게도 보내지 마세요.";

impl Keep {
    /// The file text.
    pub fn text(&self) -> String {
        let mut s = String::new();
        s.push_str(HEADER);
        s.push('\n');
        s.push_str(WARNING);
        s.push('\n');
        s.push_str("# 추첨 날 공정한 추첨기의 '추첨하기'에 이 파일을 넣으세요.\n");
        s.push_str("== announcement ==\n");
        s.push_str(&self.announcement.text());
        s.push_str("== roster ==\n");
        s.push_str(&self.roster.canonical());
        if let Some(sl) = &self.slots {
            s.push_str("== slots ==\n");
            s.push_str(&sl.canonical());
        }
        s.push_str("== fingerprint ==\n");
        s.push_str(&drawproof::hex(&self.announcement.sha256()));
        s.push('\n');
        s.push_str("== secret ==\n");
        s.push_str(&self.secret);
        s.push('\n');
        s
    }

    /// Read a keep file (line ends and a byte order mark repaired).
    pub fn parse(text: &str) -> Result<Keep, String> {
        let (t, _) = drawproof::repair(text);
        let lines: Vec<&str> = t.lines().collect();
        if lines.first() != Some(&HEADER) {
            return Err(if t.starts_with("drawproof record 1") {
                String::from("이 파일은 추첨이 끝난 검증 기록이에요. '결과 확인'에 넣어 주세요")
            } else {
                String::from("보관 파일이 아니에요 (첫 줄이 'fairdraw keep 1'이어야 해요)")
            });
        }
        let mut at = 1;
        while at < lines.len() && lines[at].starts_with('#') {
            at += 1;
        }
        let want = |at: &mut usize, l: &str| -> Result<(), String> {
            if lines.get(*at) == Some(&l) {
                *at += 1;
                Ok(())
            } else {
                Err(format!("보관 파일 {}번째 줄: '{l}'이 있어야 해요", *at + 1))
            }
        };
        want(&mut at, "== announcement ==")?;
        let start = at;
        while at < lines.len() && lines[at] != "== roster ==" {
            at += 1;
        }
        let mut ann_text = lines[start..at].join("\n");
        ann_text.push('\n');
        let announcement = Announcement::parse(&ann_text).map_err(|e| format!("보관 파일의 약속 내용: {}", crate::korean_error(&e)))?;
        want(&mut at, "== roster ==")?;
        let take = |at: &mut usize, n: u32, what: &'static str| -> Result<Roster, String> {
            let n = n as usize;
            if lines.len() < *at + n {
                return Err(String::from("보관 파일이 중간에 끊겼어요"));
            }
            let r = Roster::from_clean(what, lines[*at..*at + n].iter().map(|s| s.to_string()).collect())
                .map_err(|e| format!("보관 파일의 명단: {}", crate::korean_error(&e)))?;
            *at += n;
            Ok(r)
        };
        let roster = take(&mut at, announcement.roster_count, "roster")?;
        if roster.sha256() != announcement.roster_sha256 {
            return Err(String::from("보관 파일의 명단이 약속한 명단과 달라요 (파일이 고쳐졌어요)"));
        }
        let slots = match announcement.slots {
            Some((n, h)) => {
                want(&mut at, "== slots ==")?;
                let s = take(&mut at, n, "slots")?;
                if s.sha256() != h {
                    return Err(String::from("보관 파일의 자리 목록이 약속한 목록과 달라요 (파일이 고쳐졌어요)"));
                }
                Some(s)
            }
            None => None,
        };
        want(&mut at, "== fingerprint ==")?;
        let fp = lines.get(at).copied().unwrap_or("");
        at += 1;
        if drawproof::parse_hex32(fp) != Some(announcement.sha256()) {
            return Err(String::from("보관 파일의 약속 내용이 고쳐졌어요 (공지한 약속 번호와 달라요)"));
        }
        want(&mut at, "== secret ==")?;
        let secret = lines.get(at).copied().unwrap_or("").to_string();
        if at + 1 != lines.len() {
            return Err(String::from("보관 파일 끝에 알 수 없는 줄이 있어요"));
        }
        let c = commitment(&secret).map_err(|e| format!("보관 파일의 비밀: {}", crate::korean_error(&e)))?;
        if c != announcement.commitment || sha256(secret.as_bytes()) != c {
            return Err(String::from("보관 파일의 비밀이 약속 번호와 맞지 않아요 (다른 추첨의 파일이거나 고쳐졌어요)"));
        }
        Ok(Keep { announcement, roster, slots, secret })
    }
}
