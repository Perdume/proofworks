//! robots_check behaviour the oracles do not reach: the traps it exists for,
//! finding the project's robots.txt, the root, notes about the question,
//! limits and the summary.

mod common;
use common::*;

fn check(args: Vec<(&str, Json)>) -> Json {
    ok("robots_check", obj(args))
}

fn results(v: &Json) -> &[Json] {
    arr_of(v, "results")
}

fn answer<'a>(result: &'a Json, dialect: &str) -> &'a Json {
    arr_of(result, "answers").iter().find(|a| str_of(a, "dialect") == dialect).unwrap_or_else(|| panic!("{dialect}"))
}

fn allowed(result: &Json, dialect: &str) -> Option<bool> {
    match get(answer(result, dialect), "allowed") {
        Some(Json::Bool(x)) => Some(*x),
        _ => None,
    }
}

fn note_ids(v: &Json) -> Vec<String> {
    arr_of(v, "notes").iter().map(|n| str_of(n, "id").to_string()).collect()
}

// ---------------------------------------------------------------------------
// the traps
// ---------------------------------------------------------------------------

#[test]
fn a_named_group_replaces_the_star_group() {
    let robots = "User-agent: *\nDisallow: /private/\n\nUser-agent: GPTBot\nDisallow: /blog/\n";
    let v = check(vec![
        ("robots", s(robots)),
        ("urls", strings(&["/private/x", "/blog/a"])),
        ("user_agents", strings(&["GPTBot", "Googlebot"])),
    ]);
    let r = results(&v);
    assert_eq!(r.len(), 4);
    // URL-major order
    assert_eq!((str_of(&r[0], "url"), str_of(&r[0], "user_agent")), ("/private/x", "GPTBot"));
    assert_eq!((str_of(&r[1], "url"), str_of(&r[1], "user_agent")), ("/private/x", "Googlebot"));
    // GPTBot has its own group: the * rules do not apply to it
    assert_eq!(str_of(&r[0], "verdict"), "allowed");
    let g = answer(&r[0], "google");
    assert_eq!(str_of(g, "why"), "named_group_without_match");
    assert_eq!(arr_of(g, "group_lines"), &[n(4)]);
    assert!(str_of(g, "explanation").contains("so `*` groups do not apply to it"), "{}", str_of(g, "explanation"));
    assert_eq!(str_of(&r[1], "verdict"), "disallowed");
    assert_eq!(str_of(&r[2], "verdict"), "disallowed");
    assert_eq!(num_of(answer(&r[2], "google"), "line"), 5);
    assert_eq!(str_of(&r[3], "verdict"), "allowed");
}

#[test]
fn a_rule_is_a_prefix() {
    let v = check(vec![
        ("robots", s("User-agent: *\nDisallow: /private\n")),
        ("urls", strings(&["/private-notes.html", "/Private"])),
    ]);
    let r = results(&v);
    assert_eq!(str_of(&r[0], "verdict"), "disallowed");
    assert_eq!(str_of(answer(&r[0], "google"), "rule"), "Disallow: /private");
    // paths are case-sensitive
    assert_eq!(str_of(&r[1], "verdict"), "allowed");
}

#[test]
fn longest_match_against_first_match() {
    let robots = "User-agent: *\nDisallow: /\nAllow: /public\n";
    let v = check(vec![("robots", s(robots)), ("urls", strings(&["/public/a"]))]);
    let r = &results(&v)[0];
    assert_eq!(str_of(r, "verdict"), "readers_disagree");
    assert!(!bool_of(r, "agree"));
    assert_eq!(allowed(r, "google"), Some(true));
    assert_eq!(allowed(r, "python3.12"), Some(false));
    assert_eq!(allowed(r, "python3.13.15"), Some(true));
    let e = str_of(r, "explanation");
    assert!(e.starts_with("The readers disagree on /public/a for Googlebot: "), "{e}");
    assert!(e.contains("python3.12, python3.13.8, python3.14.1 disallow it (line 2 `Disallow: /`)"), "{e}");
    // Allow wins a tie for Google
    let v = check(vec![
        ("robots", s("User-agent: *\nDisallow: /a\nAllow: /a\n")),
        ("urls", strings(&["/a"])),
        ("dialects", strings(&["google"])),
    ]);
    let g = answer(&results(&v)[0], "google");
    assert_eq!((get(g, "allowed"), num_of(g, "line")), (Some(&Json::Bool(true)), 3));
    assert_eq!(get(g, "rule_allows"), Some(&Json::Bool(true)));
}

#[test]
fn every_reader_agrees_and_says_why() {
    let v = check(vec![("robots", s("")), ("urls", strings(&["/x"]))]);
    let r = &results(&v)[0];
    assert_eq!(str_of(r, "verdict"), "allowed");
    assert_eq!(str_of(r, "explanation"), "Every reader allows /x for Googlebot: no group applies to Googlebot.");
    // the same verdict for different reasons lists each reason
    let v = check(vec![
        ("robots", s("User-agent: *\nDisallow: /x\nDisallow: /x/\n")),
        ("urls", strings(&["/x/y"])),
        ("dialects", strings(&["google", "python-legacy"])),
    ]);
    let e = str_of(&results(&v)[0], "explanation");
    assert_eq!(e, "Every reader disallows /x/y for Googlebot (google: line 3 `Disallow: /x/`; python3.12: line 2 `Disallow: /x`).");
    // /robots.txt itself
    let v = check(vec![
        ("robots", s("User-agent: *\nDisallow: /\n")),
        ("urls", strings(&["/robots.txt"])),
        ("dialects", strings(&["python3.14.5"])),
    ]);
    assert_eq!(str_of(answer(&results(&v)[0], "python3.14.5"), "why"), "robots_txt");
}

#[test]
fn readers_that_raise() {
    let dir = tmpdir("robots-raise");
    write(&dir, "robots.txt", b"User-agent: *\nDisallow: /\xff\n");
    let v = check(vec![("root", s(dir.to_string_lossy())), ("urls", strings(&["/a"])), ("dialects", strings(&["python3.12"]))]);
    let r = &results(&v)[0];
    assert_eq!(str_of(r, "verdict"), "error");
    let a = answer(r, "python3.12");
    assert_eq!(get(a, "allowed"), Some(&Json::Null));
    assert_eq!(str_of(a, "why"), "error");
    assert!(str_of(a, "error").contains("UnicodeDecodeError"), "{}", str_of(a, "error"));
    assert!(str_of(r, "explanation").starts_with("python3.12 cannot answer for /a: read() raises UnicodeDecodeError"));
    let v = check(vec![("root", s(dir.to_string_lossy())), ("urls", strings(&["/a"])), ("lint", b(false))]);
    assert_eq!(str_of(&results(&v)[0], "verdict"), "readers_disagree");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_index_htm_rule_names_the_directory() {
    let v = check(vec![
        ("robots", s("User-agent: *\nDisallow: /dir/\nAllow: /dir/index.htm\n")),
        ("urls", strings(&["/dir/"])),
        ("dialects", strings(&["google"])),
    ]);
    let g = answer(&results(&v)[0], "google");
    assert_eq!(get(g, "allowed"), Some(&Json::Bool(true)));
    assert_eq!(str_of(g, "pattern"), "/dir/$");
    assert!(str_of(g, "explanation").contains("read as `/dir/$`"), "{}", str_of(g, "explanation"));
}

// ---------------------------------------------------------------------------
// the robots.txt to read
// ---------------------------------------------------------------------------

#[test]
fn finds_the_projects_robots_txt() {
    let dir = tmpdir("robots-find");
    let root = s(dir.to_string_lossy());
    let e = err("robots_check", obj(vec![("root", root.clone()), ("urls", strings(&["/"]))]));
    assert!(e.starts_with("no robots.txt found under") && e.contains("public/robots.txt"), "{e}");
    write(&dir, "app/robots.ts", b"export default function robots() {}\n");
    let e = err("robots_check", obj(vec![("root", root.clone()), ("urls", strings(&["/"]))]));
    assert!(e.contains("app/robots.ts generates it") && e.contains("pass the text"), "{e}");
    write(&dir, "public/robots.txt", b"User-agent: *\nDisallow: /admin/\n");
    let r = call("robots_check", obj(vec![("root", root.clone()), ("urls", strings(&["/admin/x"]))]));
    assert!(!r.is_error);
    assert_eq!(
        r.summary,
        "public/robots.txt: Every reader disallows /admin/x for Googlebot: line 2 `Disallow: /admin/`."
    );
    let v = r.structured.unwrap();
    assert_eq!(str_of(get(&v, "source").unwrap(), "path"), "public/robots.txt");
    assert_eq!(num_of(get(&v, "source").unwrap(), "bytes"), 32);
    write(&dir, "static/robots.txt", b"User-agent: *\n");
    let e = err("robots_check", obj(vec![("root", root.clone()), ("urls", strings(&["/"]))]));
    assert_eq!(e, "found 2 robots.txt files (public/robots.txt, static/robots.txt); pass path to choose the one the site serves");
    let v = check(vec![("root", root.clone()), ("path", s("static/robots.txt")), ("urls", strings(&["/admin/x"]))]);
    assert_eq!(str_of(&results(&v)[0], "verdict"), "allowed");
    // absolute paths inside the root are fine
    let abs = dir.join("public/robots.txt");
    let v = check(vec![("root", root.clone()), ("path", s(abs.to_string_lossy())), ("urls", strings(&["/admin/x"]))]);
    assert_eq!(str_of(get(&v, "source").unwrap(), "path"), "public/robots.txt");
    // text given: no file is read and the path is null
    let v = check(vec![("root", root.clone()), ("robots", s("")), ("urls", strings(&["/"]))]);
    assert_eq!(get(get(&v, "source").unwrap(), "path"), Some(&Json::Null));
    let e = err("robots_check", obj(vec![("robots", s("")), ("path", s("robots.txt")), ("urls", strings(&["/"]))]));
    assert!(e.contains("not both"), "{e}");
    let e = err("robots_check", obj(vec![("root", root.clone()), ("path", s("missing.txt")), ("urls", strings(&["/"]))]));
    assert!(e.starts_with("missing.txt: no such file"), "{e}");
    let e = err("robots_check", obj(vec![("root", root.clone()), ("path", s("public/")), ("urls", strings(&["/"]))]));
    assert!(e.contains("not a directory"), "{e}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn paths_cannot_leave_the_root() {
    let root = tmpdir("robots-escape");
    let outside = tmpdir("robots-escape-outside");
    write(&outside, "robots.txt", b"User-agent: *\nDisallow: /\n");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, root.join("link")).unwrap();
    let r = s(root.to_string_lossy());
    let outside_abs = outside.join("robots.txt").to_string_lossy().into_owned();
    for bad in ["../robots.txt", "a/../../robots.txt", outside_abs.as_str(), "link/robots.txt"] {
        if bad.starts_with("link") && cfg!(not(unix)) {
            continue;
        }
        let e = err("robots_check", obj(vec![("root", r.clone()), ("path", s(bad)), ("urls", strings(&["/"]))]));
        assert!(e.contains("root") || e.contains(".."), "{bad}: {e}");
    }
    // a robots.txt that is a link out of the root is not found by the search either
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(outside.join("robots.txt"), root.join("robots.txt")).unwrap();
        let e = err("robots_check", obj(vec![("root", r.clone()), ("urls", strings(&["/"]))]));
        assert!(e.starts_with("no robots.txt found"), "{e}");
    }
    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&outside);
}

// ---------------------------------------------------------------------------
// arguments, notes and limits
// ---------------------------------------------------------------------------

#[test]
fn dialects_and_aliases() {
    let v = check(vec![
        ("robots", s("")),
        ("urls", strings(&["/"])),
        ("dialects", strings(&["python", "python-legacy", "python3.12", "google"])),
    ]);
    let names: Vec<&str> = arr_of(&v, "dialects").iter().map(|d| str_of(d, "name")).collect();
    assert_eq!(names, ["google", "python3.12", "python3.13.15"]);
    let answers: Vec<&str> = arr_of(&results(&v)[0], "answers").iter().map(|a| str_of(a, "dialect")).collect();
    assert_eq!(answers, names);
    let v = check(vec![("robots", s("")), ("urls", strings(&["/"]))]);
    assert_eq!(arr_of(&v, "dialects").len(), 6);
    let e = err("robots_check", obj(vec![("robots", s("")), ("urls", strings(&["/"])), ("dialects", strings(&["bing"]))]));
    assert!(e.contains("bing") || e.contains("enum"), "{e}");
}

#[test]
fn arguments_outside_the_schema_are_tool_errors() {
    let e = err("robots_check", obj(vec![("robots", s(""))]));
    assert!(e.contains("urls"), "{e}");
    let e = err("robots_check", obj(vec![("robots", s("")), ("urls", strings(&[]))]));
    assert!(!e.is_empty());
    let e = err("robots_check", obj(vec![("robots", s("")), ("urls", strings(&["/"])), ("agent", s("x"))]));
    assert!(e.contains("agent"), "{e}");
    let urls: Vec<Json> = (0..600).map(|i| s(format!("/p{i}"))).collect();
    let e = err("robots_check", obj(vec![("robots", s("")), ("urls", arr(urls)), ("user_agents", strings(&["a", "b"]))]));
    assert_eq!(e, "600 URLs × 2 crawlers is 1200 checks; at most 1000 per call");
}

#[test]
fn notes_about_the_question() {
    let v = check(vec![
        ("robots", s("User-agent: Googlebot\nDisallow: /\n")),
        ("urls", strings(&["/a"])),
        ("user_agents", strings(&["Googlebot/2.1", "Mozilla/5.0 (compatible; Googlebot/2.1)", ""])),
    ]);
    assert_eq!(note_ids(&v), ["agent-not-token", "agent-not-token", "agent-not-token"]);
    let msgs: Vec<&str> = arr_of(&v, "notes").iter().map(|n| str_of(n, "message")).collect();
    assert!(msgs[0].starts_with("Googlebot/2.1 is not a product token") && msgs[0].ends_with("such as Googlebot."), "{}", msgs[0]);
    assert!(msgs[2].starts_with("The empty user-agent"), "{}", msgs[2]);
    // Google matches no named group for them; Python strips the version
    let r = results(&v);
    assert_eq!(allowed(&r[0], "google"), Some(true));
    assert_eq!(allowed(&r[0], "python3.13.15"), Some(false));
    // only Google cares about product tokens
    let v = check(vec![
        ("robots", s("")),
        ("urls", strings(&["/a"])),
        ("user_agents", strings(&["Googlebot/2.1"])),
        ("dialects", strings(&["python"])),
    ]);
    assert!(note_ids(&v).is_empty());

    let v = check(vec![
        ("robots", s("User-agent: *\nDisallow: /한\n")),
        ("urls", strings(&["/한", "/%ED%95%9C", "https://a.example/x", "https://A.example:443/y", "http://b.example/"])),
        ("dialects", strings(&["google"])),
    ]);
    assert_eq!(note_ids(&v), ["url-not-encoded", "hosts-differ"]);
    let msgs: Vec<&str> = arr_of(&v, "notes").iter().map(|n| str_of(n, "message")).collect();
    assert!(msgs[0].contains("/%ED%95%9C"), "{}", msgs[0]);
    assert!(msgs[1].contains("3 different hosts (https://a.example, https://a.example:443, http://b.example)"), "{}", msgs[1]);
    // Google escapes the pattern, so only the encoded URL matches it
    let r = results(&v);
    assert_eq!(allowed(&r[0], "google"), Some(true));
    assert_eq!(allowed(&r[1], "google"), Some(false));
    assert_eq!(str_of(answer(&r[1], "google"), "pattern"), "/%ED%95%9C");
}

#[test]
fn googlebot_reads_500_kib() {
    let mut robots = String::from("User-agent: *\n");
    while robots.len() <= 512_000 {
        robots.push_str("Allow: /padding/padding/padding/padding/padding\n");
    }
    robots.push_str("Disallow: /late\n");
    let v = check(vec![("robots", s(&robots)), ("urls", strings(&["/late"])), ("lint", b(false))]);
    assert_eq!(get(get(&v, "source").unwrap(), "googlebot_truncated"), Some(&Json::Bool(true)));
    assert_eq!(note_ids(&v), ["googlebot-500kib"]);
    let r = &results(&v)[0];
    assert_eq!(allowed(r, "google"), Some(true));
    assert_eq!(allowed(r, "python3.13.15"), Some(false));
    let v = check(vec![
        ("robots", s(&robots)),
        ("urls", strings(&["/late"])),
        ("googlebot_size_limit", b(false)),
        ("lint", b(false)),
    ]);
    assert_eq!(get(get(&v, "source").unwrap(), "googlebot_truncated"), Some(&Json::Bool(false)));
    assert!(note_ids(&v).is_empty());
    assert_eq!(str_of(&results(&v)[0], "verdict"), "disallowed");
}

#[test]
fn lint_lists_are_limited_but_counts_are_not() {
    let mut robots = String::from("User-agent: *\n");
    for i in 0..150 {
        robots.push_str(&format!("Dissallow: /p{i}\n"));
    }
    let v = check(vec![("robots", s(&robots)), ("urls", strings(&["/p1"]))]);
    let lint = get(&v, "lint").unwrap();
    assert_eq!(num_of(lint, "warnings"), 150);
    assert_eq!(arr_of(lint, "findings").len(), devfacts::tools::robots::MAX_LINT);
    assert_eq!(str_of(&arr_of(lint, "findings")[0], "id"), "typo-key");
    assert_eq!(num_of(&arr_of(lint, "findings")[0], "line"), 2);
    let v = check(vec![("robots", s(&robots)), ("urls", strings(&["/p1"])), ("lint", b(false))]);
    assert_eq!(get(&v, "lint"), Some(&Json::Null));
}

#[test]
fn summaries() {
    let robots = "User-agent: *\nDisallow: /private/\nAllow: /*.html\n\nUser-agent: GPTBot\nDisallow: /\n";
    let r = call(
        "robots_check",
        obj(vec![
            ("robots", s(robots)),
            ("urls", strings(&["/a", "/private/a.html", "/private/x"])),
            ("user_agents", strings(&["Googlebot", "GPTBot"])),
        ]),
    );
    assert_eq!(
        r.summary,
        "6 checks (3 URLs × 2 crawlers): 1 allowed by every reader, 4 disallowed by every reader \
         (/a for GPTBot, /private/a.html for GPTBot, /private/x for Googlebot, /private/x for GPTBot), \
         1 where the readers disagree (/private/a.html for Googlebot). \
         Lint: 0 warnings and 2 notes about lines the readers read differently."
    );
    let r = call(
        "robots_check",
        obj(vec![("robots", s(robots)), ("urls", strings(&["/a"])), ("dialects", strings(&["google"]))]),
    );
    assert_eq!(
        r.summary,
        "google allows /a for Googlebot: no rule of the group at line 1 matches. \
         Lint: 0 warnings and 2 notes about lines the readers read differently."
    );
}
