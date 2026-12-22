//! Reviewed expectations for the passwords Korean users make: each case
//! gives the score range and the findings (rule, span, words in the message)
//! that must be there. The spans count characters, end exclusive.
use pwko::{Dict, Match, Pattern, Pwko, Severity, Typed, beolsik};

struct Case {
    password: &'static str,
    scores: (u8, u8),
    /// (rule, start, end, text the message must contain)
    findings: &'static [(&'static str, usize, usize, &'static str)],
}

const CASES: &[Case] = &[
    // Hangul typed with the keyboard in English mode
    Case {
        password: "dkssud1234",
        scores: (0, 1),
        findings: &[
            ("pwko/korean-keyboard", 0, 6, "한글 '안녕'을 영문 자판으로 친 것이에요"),
            ("pwko/sequence", 6, 10, ""),
        ],
    },
    Case {
        password: "tkfkdgo",
        scores: (0, 0),
        findings: &[("pwko/korean-keyboard", 0, 7, "한글 '사랑해'를 영문 자판으로 친 것이에요")],
    },
    Case { password: "qlalfqjsgh", scores: (0, 0), findings: &[("pwko/korean-keyboard", 0, 10, "'비밀번호'")] },
    Case { password: "gkswlsdk", scores: (0, 1), findings: &[("pwko/name", 0, 8, "")] },
    Case {
        password: "rlaalstn950315",
        scores: (0, 1),
        findings: &[("pwko/name", 0, 8, "'김민수'"), ("pwko/birthday", 8, 14, "")],
    },
    // ... with capitals, which are Shift for ㅃ ㅉ ㄸ ㄲ ㅆ ㅒ ㅖ or plain capitals
    Case {
        password: "Tkfkdgo1!",
        scores: (0, 1),
        findings: &[("pwko/korean-keyboard", 0, 7, "한글 '사랑해'를 영문 자판으로 친 것이에요")],
    },
    Case { password: "Qlalfqjsgh1!", scores: (0, 1), findings: &[("pwko/korean-keyboard", 0, 10, "'비밀번호'")] },
    Case { password: "TKFKDGO1!", scores: (0, 1), findings: &[("pwko/korean-keyboard", 0, 7, "'사랑해'")] },
    Case { password: "Ekfrl12", scores: (0, 1), findings: &[("pwko/korean-keyboard", 0, 5, "'딸기'")] },
    Case {
        password: "Rlaalstn950315",
        scores: (0, 1),
        findings: &[("pwko/name", 0, 8, "'김민수'"), ("pwko/birthday", 8, 14, "")],
    },
    Case { password: "RlaalsgP1!", scores: (0, 1), findings: &[("pwko/name", 0, 8, "'김민혜'")] },
    // ... and with letters after it that would join its last syllable (비밀번홈, 안녀아)
    Case { password: "qlalfqjsghA1!", scores: (0, 1), findings: &[("pwko/korean-keyboard", 0, 10, "'비밀번호'")] },
    Case { password: "dkssudkim1!", scores: (0, 2), findings: &[("pwko/korean-keyboard", 0, 6, "'안녕'")] },
    // English letters typed in Hangul mode
    Case {
        password: "ㅂㅈㄷㄱ1234",
        scores: (0, 1),
        findings: &[("pwko/korean-keyboard", 0, 8, "'qwer1234'를 한글 자판으로 친 것이에요")],
    },
    Case { password: "ㅁㄴㅇㄹ", scores: (0, 1), findings: &[("pwko/korean-keyboard", 0, 4, "")] },
    // Korean words and names, in Hangul and romanized
    Case {
        password: "사랑해1004",
        scores: (0, 1),
        findings: &[("pwko/korean-word", 0, 3, "'사랑해'"), ("pwko/birthday", 3, 7, "")],
    },
    Case { password: "saranghae", scores: (0, 0), findings: &[("pwko/korean-word", 0, 9, "'사랑해'")] },
    Case {
        password: "대한민국만세",
        scores: (0, 1),
        findings: &[("pwko/korean-word", 0, 4, "'대한민국'"), ("pwko/korean-word", 4, 6, "'만세'")],
    },
    Case {
        password: "kimminsu0315",
        scores: (0, 1),
        findings: &[("pwko/name", 0, 8, "'김민수'"), ("pwko/birthday", 8, 12, "")],
    },
    Case { password: "minsukim", scores: (0, 0), findings: &[("pwko/name", 0, 8, "'김민수'")] },
    Case { password: "leeminho", scores: (0, 0), findings: &[("pwko/name", 0, 8, "'이민호'")] },
    Case { password: "parkjisung7", scores: (0, 1), findings: &[("pwko/name", 0, 10, "'박지성'")] },
    // Birthdays and dates as Koreans write them
    Case { password: "881225", scores: (0, 1), findings: &[("pwko/birthday", 0, 6, "")] },
    Case { password: "19881225", scores: (0, 1), findings: &[("pwko/birthday", 0, 8, "")] },
    Case { password: "1988.12.25", scores: (0, 1), findings: &[("pwko/birthday", 0, 10, "")] },
    Case { password: "88년12월25일", scores: (0, 1), findings: &[("pwko/birthday", 0, 9, "")] },
    Case {
        password: "생일0315",
        scores: (0, 1),
        findings: &[("pwko/korean-word", 0, 2, "'생일'"), ("pwko/birthday", 2, 6, "")],
    },
    // Phone and resident registration numbers
    Case { password: "01012345678", scores: (0, 1), findings: &[("pwko/phone", 0, 11, "전화번호")] },
    Case { password: "010-1234-5678", scores: (0, 1), findings: &[("pwko/phone", 0, 13, "")] },
    Case { password: "02-123-4567", scores: (0, 1), findings: &[("pwko/phone", 0, 11, "")] },
    Case { password: "9503151234567", scores: (0, 1), findings: &[("pwko/rrn", 0, 13, "주민등록번호")] },
    // Keyboard walks Korean users type
    Case { password: "1q2w3e4r", scores: (0, 1), findings: &[("pwko/keyboard", 0, 8, "")] },
    Case { password: "qwer1234", scores: (0, 1), findings: &[("pwko/keyboard", 0, 8, "")] },
    Case { password: "1qaz2wsx", scores: (0, 1), findings: &[("pwko/keyboard", 0, 8, "")] },
    Case { password: "qwerasdfzxcv", scores: (0, 1), findings: &[("pwko/keyboard", 0, 12, "")] },
    Case { password: "!@#$qwer", scores: (0, 1), findings: &[("pwko/keyboard", 0, 8, "")] },
    // Hangul orders and repeats
    Case { password: "가나다라마바사", scores: (0, 0), findings: &[("pwko/sequence", 0, 7, "")] },
    Case { password: "ㅋㅋㅋㅋ", scores: (0, 0), findings: &[("pwko/repeat", 0, 4, "")] },
    Case { password: "gkgkgk", scores: (0, 0), findings: &[("pwko/repeat", 0, 6, "'gk'를 3번")] },
    // Words people pick as a password, with the usual endings
    Case { password: "iloveyou1", scores: (0, 1), findings: &[("pwko/word", 0, 8, "'iloveyou'")] },
    Case { password: "letmein1", scores: (0, 1), findings: &[("pwko/word", 0, 7, "'letmein'")] },
    Case { password: "Password123!", scores: (0, 2), findings: &[("pwko/word", 0, 8, "'password'")] },
    Case { password: "admin123!", scores: (0, 2), findings: &[("pwko/word", 0, 5, "'admin'")] },
    Case { password: "비번1234!", scores: (0, 2), findings: &[("pwko/korean-word", 0, 2, "'비번'")] },
    Case { password: "qlqjs1234!", scores: (0, 2), findings: &[("pwko/korean-keyboard", 0, 5, "'비번'")] },
    Case { password: "dkagh1234!", scores: (0, 2), findings: &[("pwko/korean-keyboard", 0, 5, "'암호'")] },
    // zxcvbn's own patterns
    Case { password: "P@ssw0rd", scores: (0, 1), findings: &[("pwko/word", 0, 8, "'password'")] },
    Case {
        password: "abcd1234",
        scores: (0, 1),
        findings: &[("pwko/sequence", 0, 4, ""), ("pwko/sequence", 4, 8, "")],
    },
    Case { password: "hong1988", scores: (0, 1), findings: &[("pwko/year", 4, 8, "")] },
    // ... and the years after 2019, where zxcvbn's recent years end
    Case { password: "samsung2024", scores: (0, 1), findings: &[("pwko/year", 7, 11, "")] },
    // Strong: a long Hangul sentence, a passphrase, a mix that is long enough
    Case {
        password: "검은 고양이가 2시에 우산을 샀다",
        scores: (4, 4),
        findings: &[("pwko/korean-word", 3, 6, "'고양이'")],
    },
    Case { password: "correct horse battery staple", scores: (4, 4), findings: &[] },
    Case { password: "Wkdakcl#2024gksmf", scores: (3, 4), findings: &[("pwko/korean-keyboard", 12, 17, "'하늘'")] },
];

#[test]
fn reviewed_korean_cases() {
    let pw = Pwko::new();
    let mut n = 0;
    for c in CASES {
        let r = pw.check(c.password);
        assert!(
            (c.scores.0..=c.scores.1).contains(&r.score),
            "{}: score {} not in {:?}\n{}",
            c.password,
            r.score,
            c.scores,
            r.json()
        );
        let fs = r.findings(3);
        for &(rule, a, b, text) in c.findings {
            assert!(
                fs.iter().any(|f| f.rule == rule && f.span == Some((a, b)) && f.message.contains(text)),
                "{}: no {rule} at {a}..{b} saying {text:?}; got {:?}",
                c.password,
                fs.iter().map(|f| (f.rule, f.span, f.message.as_str())).collect::<Vec<_>>()
            );
        }
        // Below the bar, the first finding says so; phone and resident numbers are always high.
        assert_eq!(fs.first().map(|f| f.rule) == Some("pwko/weak"), r.score < 3, "{}", c.password);
        for f in &fs {
            if f.rule == "pwko/phone" || f.rule == "pwko/rrn" {
                assert_eq!(f.severity, Severity::High);
            }
        }
        n += 1;
    }
    println!("fixtures: {n} reviewed Korean passwords give their score range and findings");
}

#[test]
fn korean_patterns_are_not_searched_in_the_zxcvbn_profile() {
    let pw = Pwko::zxcvbn();
    for p in ["dkssud1234", "ㅂㅈㄷㄱ1234", "01012345678", "rlaalstn950315"] {
        let r = pw.check(p);
        assert!(r.sequence.iter().all(|m| m.typed == pwko::Typed::AsIs), "{p}");
        assert!(
            r.findings(0).iter().all(|f| !matches!(
                f.rule,
                "pwko/korean-keyboard" | "pwko/phone" | "pwko/rrn" | "pwko/name" | "pwko/korean-word"
            )),
            "{p}"
        );
    }
    // ... and on ASCII, where both profiles count unmatched characters the
    // same, the Korean patterns make none of these dearer. Not a rule: zxcvbn's
    // search drops a cover when one of fewer matches ends at the same character
    // for less, though the dropped one can be the cheaper way to go on.
    let k = Pwko::new();
    for p in CASES.iter().map(|c| c.password).filter(|p| p.is_ascii()) {
        assert!(k.check(p).guesses <= pw.check(p).guesses * (1.0 + 1e-9), "{p}");
    }
}

#[test]
fn years_since_2020_are_found_in_the_korean_profile_only() {
    let (pw, zx) = (Pwko::new(), Pwko::zxcvbn());
    let years = |p: &Pwko, s: &str| -> Vec<(usize, i32)> {
        p.matches(s).iter().filter(|m| m.pattern == Pattern::Regex).map(|m| (m.i, m.year)).collect()
    };
    for y in 1890..2040 {
        let s = format!("samsung{y}");
        let found = |last: i32| if (1900..=last).contains(&y) { vec![(7, y)] } else { vec![] };
        assert_eq!(years(&zx, &s), found(2019), "{s}");
        assert_eq!(years(&pw, &s), found(2029), "{s}");
    }
    assert_eq!(pw.check("samsung2024").guesses, pw.check("samsung2019").guesses);
    // a year since 2020 hides none of zxcvbn's that overlaps it
    assert_eq!(years(&pw, "2021987"), [(0, 2021), (3, 1987)]);
}

/// Non-comment lines of a list in data/, up to the first tab.
fn words(file: &str) -> Vec<String> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("data").join(file);
    let text = std::fs::read_to_string(path).unwrap();
    let first = |l: &str| l.split('\t').next().unwrap().to_string();
    text.lines().filter(|l| !l.is_empty() && !l.starts_with('#')).map(first).collect()
}

/// Korean words and names of two syllables or more: (the keys that type them, word).
fn typed_words_and_names() -> Vec<(String, String)> {
    let mut v: Vec<String> = words("korean_words.txt").into_iter().filter(|w| w.chars().count() >= 2).collect();
    let given = words("korean_given.txt");
    for (k, s) in words("korean_surnames.txt").iter().enumerate() {
        for (a, g) in given.iter().enumerate().filter(|(a, _)| a % 4 == k % 4) {
            v.push(format!("{s}{g}{}", given[(a * 7 + k * 13 + 1) % given.len()]));
        }
    }
    v.into_iter().map(|w| (beolsik::encode(&w), w)).collect()
}

/// `word` typed in English mode as `keys`, with two more characters after it:
/// it must be found over exactly those keys, and the password must take no
/// more guesses than the word and any two characters.
fn found(pw: &Pwko, word: &str, keys: &str, rest: &str) -> Match {
    let password = format!("{keys}{rest}");
    let hit = |m: &Match| (m.typed, m.i, m.j + 1) == (Typed::HangulOnQwerty, 0, keys.len()) && m.word == word;
    let m = pw.matches(&password).into_iter().find(hit).unwrap_or_else(|| panic!("{password} hides {word}"));
    let r = pw.check(&password);
    let cover = 2.0 * m.guesses * 100.0 + 10000.0;
    assert!(r.guesses <= cover * (1.0 + 1e-9), "{password}: 10^{:.2}, {word} and {rest} {cover}", r.guesses_log10);
    m
}

#[test]
fn capitals_do_not_hide_hangul_typed_in_english_mode() {
    let pw = Pwko::new();
    let all = typed_words_and_names();
    for (keys, word) in &all {
        let plain = found(&pw, word, keys, "1!");
        assert_eq!(plain.uppercase_variations, 1.0, "{word}: {keys}");
        let mut first = keys.clone();
        first[..1].make_ascii_uppercase();
        for typed in [first, keys.to_ascii_uppercase()] {
            // the word's own Shift is no variation, any other capital is
            let m = found(&pw, word, &typed, "1!");
            assert_eq!(m.uppercase_variations, if typed == *keys { 1.0 } else { 2.0 }, "{word}: {typed}");
        }
    }
    println!(
        "fixtures: {} Korean words and names typed in English mode are found with a capital first letter and in capitals",
        all.len()
    );
}

#[test]
fn letters_after_it_do_not_hide_hangul_typed_in_english_mode() {
    let pw = Pwko::new();
    let all = typed_words_and_names();
    for (keys, word) in &all {
        let alone = found(&pw, word, keys, "7!").guesses;
        // a vowel that takes the final consonant along, one that joins the
        // vowel, a consonant that becomes the final one, and capitals
        for next in ["k!", "l!", "a!", "t!", "R!", "Q!", "O!"] {
            assert_eq!(found(&pw, word, keys, next).guesses, alone, "{word}: {keys}{next}");
        }
    }
    println!("fixtures: a letter after them hides none of the {}", all.len());
}

/// The words people pick as a password, English and Korean, also typed in the
/// other mode: score 0 alone, below the default bar with the usual endings.
#[test]
fn words_for_a_password_do_not_pass() {
    let pw = Pwko::new();
    let mut all = words("password_words.txt");
    for w in ["비밀번호", "비번", "암호", "패스워드", "로그인", "관리자", "테스트", "임시"] {
        all.extend([w.to_string(), beolsik::encode(w)]);
    }
    for w in &all {
        let mut first = w.clone();
        if w.is_ascii() {
            first[..1].make_ascii_uppercase();
        }
        for p in [w.clone(), first, w.to_ascii_uppercase()] {
            assert_eq!(pw.check(&p).score, 0, "{p}");
            for end in ["1", "!", "1!", "123", "123!", "1234", "1234!", "2024", "2024!", "@123"] {
                let r = pw.check(&format!("{p}{end}"));
                assert!(r.score <= 2, "{p}{end}: {}", r.json());
            }
        }
    }
    // The list is pwko's own: the zxcvbn profile does without it.
    let zx = Pwko::zxcvbn();
    assert!(zx.lists().iter().all(|(d, _)| *d != Dict::PasswordWords && !d.is_korean()));
    assert!(zx.matches("iloveyou1").iter().all(|m| m.dict != Some(Dict::PasswordWords)));
    println!("fixtures: {} words for a password stay below 3 with the usual endings", all.len());
}

#[test]
fn feedback_is_korean_and_points_at_the_pattern() {
    let pw = Pwko::new();
    let r = pw.check("tkfkdgo");
    assert_eq!(r.warning, "한글 '사랑해'를 영문 자판으로 친 것이에요. 한/영 전환만으로는 어려워지지 않아요.");
    assert!(!r.suggestions.is_empty());
    // a capital that is not the word's own Shift gets the tip about capitals
    let tip = "첫 글자만 대문자로 써도 별로 어려워지지 않아요.";
    assert!(pw.check("Tkfkdgo").suggestions.iter().any(|s| s == tip));
    assert!(!pw.check("Ekfrl").suggestions.iter().any(|s| s == tip), "딸기 is typed with Shift");
    // a word people pick as a password, alone and changed a little
    assert_eq!(pw.check("iloveyou").warning, "아주 흔한 비밀번호예요.");
    for p in ["iloveyou1", "P@ssw0rd", "drowssap", "Password123!"] {
        assert_eq!(pw.check(p).warning, "흔히 쓰는 비밀번호와 비슷해요.", "{p}");
    }
    let r = pw.check("검은 고양이가 2시에 우산을 샀다");
    assert!(r.warning.is_empty() && r.suggestions.is_empty());
    assert_eq!(pwko::crack_time_text(0.5), "1초 미만");
    assert_eq!(pwko::crack_time_text(3.0 * 3600.0), "3시간");
    assert_eq!(pwko::crack_time_text(1e12), "100년 이상");
}

/// 이에요/예요 and 을/를 follow the sound the word ends in; no particle hangs
/// on an English word, whose spelling does not say how it is read.
#[test]
fn particles_follow_the_word() {
    let pw = Pwko::new();
    for (password, text) in [
        ("사랑", "흔한 한국어 낱말 '사랑'이에요"),
        ("사랑해", "흔한 한국어 낱말 '사랑해'예요"),
        ("김민준", "한국 이름 '김민준'이에요"),
        ("김민수", "한국 이름 '김민수'예요"),
        ("kimminjun", "한국 이름 '김민준'을 로마자로 쓴 것이에요"),
        ("ghkdlxld", "한글 '화이팅'을 영문 자판으로 친 것이에요"),
        ("ㅋㅋㅋㅋ", "'ㅋ'을 4번 되풀이했어요"),
        ("ㅠㅠㅠㅠ", "'ㅠ'를 4번 되풀이했어요"),
        ("lnlnln", "'ln'을 3번 되풀이했어요"),
        ("gkgkgk", "'gk'를 3번 되풀이했어요"),
        ("ㅋㅌㅊㅍㅠㅜㅡ", "자판 무늬 'zxcvbnm'을 한글 자판으로 친 것이에요"),
        ("ㅂㅈㄷㄱ", "자판 무늬 'qwer'을 한글 자판으로 친 것이에요"),
        ("ㅁㄴㅇㄹ", "자판 무늬 'asdf'를 한글 자판으로 친 것이에요"),
        ("ㅂㅈㄷ123", "자판 따라 치기 'qwe123'을 한글 자판으로 친 것이에요"),
        ("ㅂㅈㄷㄱ1234", "자판 따라 치기 'qwer1234'를 한글 자판으로 친 것이에요"),
        ("ㅔㅁㄴㄴ잭ㅇ", "영문 단어를 한글 자판으로 친 것이에요: 'password'"),
        ("dragon", "흔한 영어 단어예요: 'dragon'"),
        ("m0nkey", "흔한 영어 단어예요: 'monkey' (o→0 바꿔 씀)"),
        ("michael", "흔한 영어 이름이에요: 'michael'"),
    ] {
        let said: Vec<String> = pw.check(password).findings(0).into_iter().map(|f| f.message).collect();
        assert_eq!(said, [text], "{password}");
    }
}

/// Both zxcvbn projects pwko takes from are named, each with the whole MIT text.
#[test]
fn zxcvbn_notices_are_complete() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("LICENSE-zxcvbn");
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut n = 0;
    for part in text.split("Copyright (c) ").skip(1) {
        let (holder, license) = part.split_once(" Permission is hereby granted, free of charge, ").unwrap();
        assert_eq!(holder, ["2016 Daniel Wolf", "2012-2016 Dan Wheeler and Dropbox, Inc."][n]);
        for s in [
            "to any person obtaining a copy of this software and associated documentation files",
            "The above copyright notice and this permission notice shall be included in all copies or substantial portions",
            "THE SOFTWARE IS PROVIDED \"AS IS\", WITHOUT WARRANTY OF ANY KIND",
            "OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.",
        ] {
            assert!(license.contains(s), "{holder}: no {s:?}");
        }
        n += 1;
    }
    assert_eq!(n, 2);
}

#[test]
fn word_lists_are_clean() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("data");
    let read = |f: &str| std::fs::read_to_string(dir.join(f)).unwrap();
    let words = |f: &str| -> Vec<String> {
        read(f).lines().filter(|l| !l.is_empty() && !l.starts_with('#')).map(String::from).collect()
    };
    for f in ["english_wikipedia.txt", "female_names.txt", "male_names.txt", "surnames.txt", "password_words.txt"] {
        let w = words(f);
        assert!(w.iter().all(|x| !x.is_empty() && x.chars().all(|c| !c.is_whitespace() && !c.is_uppercase())), "{f}");
        let mut u = w.clone();
        u.sort();
        u.dedup();
        assert_eq!(u.len(), w.len(), "{f}: duplicates");
    }
    let korean = words("korean_words.txt");
    assert!(
        korean.iter().all(|w| w.chars().all(pwko::beolsik::is_hangul) || w.chars().all(|c| c.is_ascii_digit())),
        "korean_words.txt"
    );
    let mut u = korean.clone();
    u.sort();
    u.dedup();
    assert_eq!(u.len(), korean.len(), "korean_words.txt: duplicates");
    for f in ["korean_surnames.txt", "korean_given.txt"] {
        let mut seen = std::collections::HashSet::new();
        for l in words(f) {
            let mut it = l.split_whitespace();
            let hangul = it.next().unwrap();
            assert!(hangul.chars().all(pwko::beolsik::is_hangul), "{f}: {l}");
            assert!(seen.insert(hangul.to_string()), "{f}: {hangul} twice");
            let latin: Vec<&str> = it.collect();
            assert!(!latin.is_empty() && latin.iter().all(|s| s.chars().all(|c| c.is_ascii_lowercase())), "{f}: {l}");
        }
    }
    let lists = Pwko::new().lists();
    let shown: Vec<String> = lists.iter().map(|(d, n)| format!("{} {n}", d.name())).collect();
    println!("fixtures: word lists {}; no leaked-password list", shown.join(", "));
}
