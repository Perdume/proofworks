//! `blockplan`: read a course-registration spreadsheet, make the elective block plan, check
//! a plan, write the workbook. Follows the workspace's command-line conventions (CLI.md).

use std::process::ExitCode;

#[rustfmt::skip]
#[path = "../cli_std.rs"]
mod cli;

use blockmodel::json::{self, Value};
use blockplan::ops::{
    bound_op, check_op, compare_op, exam_bound_op, exam_check_op, exam_draft_op, exam_merge_op, exam_proctor_op,
    exam_rooms_check_op, exam_rooms_op, exam_roster_op, exam_seatmap_op, exam_slips_op, exam_solve_op, exam_xlsx_op,
    import_op, solve_op, wcnf_op, whatif_op, xlsx_op,
};

const USAGE: &str = "\
blockplan: high-school elective blocks (고교학점제 선택과목 블록·분반 편성), made on this computer

usage:
  blockplan import REGISTRATION [--blocks N | --by-groups] [--rooms N] [--max N]
                   [--min N] [--title TEXT] [-o PROJECT.json] [--json]
      Read the course registration (.xlsx, .xls, CSV or text in any Korean
      encoding: a column per course with marks, course names in the cells, or a
      row per choice) and draft a project: N blocks (default: the most courses one
      student chose), N rooms per block (default: no limit), sections of --min to
      --max students (default 1 to 30; --max 0 for no limit). --by-groups  blocks
      after the 선택군 of the file (1군(택1), 2군(택2), ...): as many per group as a
      student picks of it, its courses only there; blocks added for courses in no
      group.
  blockplan bound PROJECT.json [--json]
      Counts per course and the reasons some choices must be left out, before
      solving, each checkable by hand.
  blockplan solve PROJECT.json [--seconds S] [--polls N]
                  [--start PLAN.json | --keep EARLIER.json] [-o PLAN.json] [--json]
      Make the plan: sections in blocks, students in sections, as few choices left
      out as it can find, each one explained. --seconds  time limit (default 30);
      --polls N  deterministic budget instead; --start  begin from this plan (for
      example after fixing a course to its block), so the answer leaves out no
      more; -o  write the plan for check and xlsx. --keep  after 수강 정정, the
      plan before it (or its 편성 파일): as few left out, then as many students
      kept in their block and section as it can find, and what moved; a course
      with no number of sections set may keep the sections it had. Of the plan
      that keeps the earlier places and the one that leaves out the fewest, the
      second when it moves at most 5 more choices for each fewer left out; the
      other is told (--json: other).
  blockplan check PROJECT.json PLAN.json [--keep EARLIER.json] [--json]
      Check a plan (for example one edited by hand) against every rule; --keep
      also says what moved since the earlier plan.
  blockplan whatif PROJECT.json PLAN.json [--seconds S] [--polls N] [--json]
      What one change would buy (바꿔 보기): for the courses and blocks behind the
      choices left out, one more section, one more student per section, one
      more classroom, or (teachers listed) one more section for a teacher or one
      more teacher, each solved from the plan, against searching as long with
      no change. --seconds  for all the searches (default 30); --polls N  each
      search's deterministic budget instead. --json has each change's edit of
      the project and its plan.
  blockplan xlsx PROJECT.json PLAN.json [-o OUT.xlsx] [--title TEXT]
                 [--keep EARLIER.json]
      Write the workbook: block table, rolls, every student by block, the choices to
      talk over with reasons, counts per course, the check; --keep adds the sheet of
      the choices that moved since the earlier plan (바뀐 학생).
  blockplan wcnf PROJECT.json [-o OUT.wcnf]
      Write the project as weighted MaxSAT (DIMACS WCNF) for any MaxSAT solver.

exam timetable (고사 시간표):
  blockplan exam-draft PROJECT.json [PLAN.json] [--days N|NAME,NAME,...]
                       [--periods N] [--skip COURSE,...] [--common EXAM,...]
                       [--title TEXT] [-o EXAM.json] [--json]
      The exam week: every course gets an exam (--skip: courses without one),
      each student sits the courses of their sections in PLAN.json (else their
      choices) and the --common exams (everyone's, such as 문학); --days  how
      many days or their names (default: enough for two exams a day each),
      --periods  exam periods a day (default 3).
  blockplan exam-roster ROSTER.xlsx --common EXAM,... [--days N|NAME,NAME,...]
                        [--periods N] [--title TEXT] [-o EXAM.json] [--json]
      The exam week of a grade whose students all sit the same exams (1학년's
      공통과목): the students of a list (.xlsx, .xls, CSV or text with 학번 and
      이름, or 학년·반·번호), each sitting every --common exam; --days and
      --periods as exam-draft's. Merge it with the other grades' weeks.
  blockplan exam-merge EXAM.json EXAM.json... [--shared NAMES] [--title TEXT]
                       [-o EXAM.json] [--json]
      One exam week of several (each grade's, drafted on its own), sat in the
      same days and periods: every student with their exams. Exams of one name
      in two grades are two, named after the grade (확률과 통계(2학년)), unless
      --shared lists the name (one paper, for a course taught to both); titled
      after the grades (1·2·3학년 고사) unless --title.
  blockplan exam-bound EXAM.json [--json]
      Exams with their takers, and the reasons before solving.
  blockplan exam-solve EXAM.json [--seconds S] [--polls N] [--start TT.json]
                       [-o TT.json] [--json]
      The timetable: no student with two exams at once or more than the day's
      limit, as few exams as it can beyond the easy number a day.
  blockplan exam-check EXAM.json TT.json [--json]
      Check a timetable (for example one edited by hand).
  blockplan exam-xlsx EXAM.json TT.json [--seating SEATING.json] [-o OUT.xlsx]
                       [--title TEXT]
      Write the workbook: the timetable, each exam's takers by homeroom, every
      student's timetable, the roll of each period, heavy days, the check.
      --seating  a seating from exam-rooms: the rolls and envelopes go by exam
      room and seat, with each room's periods and proctors.
  blockplan exam-proctor EXAM.json TT.json [--seating SEATING.json]
                         [-o OUT.xlsx] [--title TEXT] [--first-day YYYY-MM-DD]
      Write the workbook the proctor app (시험 감독 배정) reads: the timetable by
      grade (the electives of one period in one cell), the homerooms as exam
      rooms, a teacher list to fill. --first-day  the date of the first exam day:
      the school days from it fill the date column (else the days' names do).
      --seating  a seating from exam-rooms: its rooms period by period instead
      of the homerooms, with their proctors, exams and the classes sitting there.

exam rooms (고사실 배정):
  blockplan exam-rooms EXAM.json TT.json [--rooms FILE] [--seats N]
                       [--mode fixed|move] [--own-room] [--no-study]
                       [--exam-staff N] [--study-staff N] [--seconds S]
                       [--polls N] [-o SEATING.json] [--json]
      Seat every student for each exam out of their own classroom (--own-room:
      allowed), one room and seat for the week (--mode fixed, the default) or
      for each period (--mode move), with as few proctors as it can: 2 to a room
      where an exam is sat, 1 to a room whose students study then (--exam-staff,
      --study-staff; --no-study: students without an exam that period are
      elsewhere). --rooms  a file of lines \"2-1 28\" (name, seats; default: the
      classrooms of the students' 학번s); --seats  seats of a room given none
      (default: as many as its class); --seconds  time limit (default 10).
  blockplan exam-rooms-check EXAM.json TT.json SEATING.json [--json]
      Check a seating (for example one edited by hand).
  blockplan exam-seatmap EXAM.json TT.json --seating SEATING.json
                         [--columns N] [-o OUT.html] [--title TEXT]
      Write the seat charts (좌석 배치도) of a seating as one HTML page to print,
      A4 landscape, a page a chart: each room's desks seen from the back, the
      front (교탁) at the top, seat 1 at the front of the first of --columns
      columns (분단, default 6, at most 12), with 학번 and name. One room for the
      week: a chart a room, with the exams of each period and their seats. A
      room for each period: a chart a room and period, in period order.
  blockplan exam-slips EXAM.json TT.json [--seating SEATING.json] [-o OUT.html]
                       [--title TEXT]
      Write every student's exam week on a slip (개인별 시험 안내) as one HTML
      page to print, A4 portrait, cut along the dashed lines: class, 학번, name,
      then the days down and the periods across with the exam of each; with
      --seating also where (the room and seat of each period, or the room for
      the week). Slips in 학번 order, each class from a new page.

PROJECT.json is a blockmodel model (crates/blockmodel/README.md) with an optional
\"title\" and student \"name\" fields, as import writes it and the web page saves it;
- reads standard input.

--json prints one JSON line: input, ok, findings (one per choice left out or rule
broken), then the full report the web page uses.

options:
  -h, --help     print this help
  -V, --version  print the version

exit status: 0 nothing left out and every rule kept (import: the file was read;
bound: nothing must be left out; exam commands: a timetable or seating keeps
every rule), 1 choices left out, a rule broken, no plan, timetable or seating
exists, or a file cannot be read as a registration, project, plan, exam week,
timetable or seating; 2 usage or I/O error; 3 (solve, exam-solve, exam-rooms)
nothing found in the time";

/// Why a command did not finish: bad input (exit 1, an `error` field with `--json`) or a
/// usage problem (exit 2).
enum Fail {
    Input(Vec<String>, String),
    Usage(String),
}

impl From<String> for Fail {
    fn from(e: String) -> Self {
        Fail::Usage(e)
    }
}

impl From<&str> for Fail {
    fn from(e: &str) -> Self {
        Fail::Usage(e.to_string())
    }
}

fn read_bytes(path: &str) -> Vec<u8> {
    if path == "-" {
        return cli::read_stdin(USAGE);
    }
    std::fs::read(path).unwrap_or_else(|e| cli::fatal(format_args!("{path}: {e}")))
}

fn read(path: &str) -> String {
    if path == "-" {
        return cli::read_stdin_text(USAGE);
    }
    std::fs::read_to_string(path).unwrap_or_else(|e| cli::fatal(format_args!("{path}: {e}")))
}

fn write(path: &str, data: &[u8]) {
    std::fs::write(path, data).unwrap_or_else(|e| cli::fatal(format_args!("{path}: {e}")));
}

fn get<'a>(v: &'a Value, path: &[&str]) -> Option<&'a Value> {
    path.iter().try_fold(v, |v, k| v.get(k))
}

fn str_of<'a>(v: &'a Value, path: &[&str]) -> &'a str {
    match get(v, path) {
        Some(Value::Str(s)) => s,
        _ => "",
    }
}

fn int_of(v: &Value, path: &[&str]) -> i64 {
    match get(v, path) {
        Some(Value::Int(n)) => *n,
        _ => 0,
    }
}

fn list<'a>(v: &'a Value, path: &[&str]) -> &'a [Value] {
    match get(v, path) {
        Some(Value::Arr(a)) => a,
        _ => &[],
    }
}

/// Findings of a result: one per choice left out (medium), one per hard violation (high).
fn findings(result: &Value) -> Vec<String> {
    let mut out = Vec::new();
    for v in list(result, &["report", "violations"]) {
        if matches!(v.get("hard"), Some(Value::Bool(true))) {
            let kind = str_of(v, &["kind"]).replace('_', "-");
            out.push(cli::finding_json(&format!("blockplan/{kind}"), "high", str_of(v, &["message"])));
        }
    }
    for d in list(result, &["dropped"]) {
        let msg = format!(
            "{} {}: {}. {}",
            str_of(d, &["student"]),
            str_of(d, &["course"]),
            str_of(d, &["reason"]),
            str_of(d, &["advice"])
        );
        let extra = format!(
            "\"student\":{},\"course\":{}",
            cli::json_str(str_of(d, &["student"])),
            cli::json_str(str_of(d, &["course"]))
        );
        out.push(cli::finding_with("blockplan/left-out", "medium", &msg, &extra));
    }
    out
}

fn result_ok(result: &Value) -> bool {
    matches!(get(result, &["report", "feasible"]), Some(Value::Bool(true))) && int_of(result, &["report", "cost"]) == 0
}

/// The plan part of a result, as the JSON check and xlsx read.
fn plan_text(result: &Value) -> String {
    get(result, &["plan"]).map(json::to_string).unwrap_or_else(|| String::from("{\"sections\":[]}"))
}

fn print_result(result: &Value) {
    let labels = list(result, &["labels"]);
    let sections = list(result, &["plan", "sections"]);
    let mut blocks: Vec<&str> = Vec::new();
    for s in sections {
        let b = str_of(s, &["block"]);
        if !blocks.contains(&b) {
            blocks.push(b);
        }
    }
    for b in &blocks {
        let mut cells = Vec::new();
        for (i, s) in sections.iter().enumerate() {
            if str_of(s, &["block"]) == *b {
                let label = labels.get(i).and_then(|l| if let Value::Str(x) = l { Some(x.as_str()) } else { None });
                let teacher = str_of(s, &["teacher"]);
                let who = if teacher.is_empty() { String::new() } else { format!(", {teacher}") };
                cells.push(format!("{} {}명{who}", label.unwrap_or(""), int_of(s, &["size"])));
            }
        }
        println!("{b} 블록: {}", cells.join(" / "));
    }
    let dropped = list(result, &["dropped"]);
    if dropped.is_empty() {
        println!("조정이 필요한 선택이 없어요.");
    } else {
        println!("조정 필요 {}개:", dropped.len());
        for d in dropped {
            let name = str_of(d, &["name"]);
            let who = if name.is_empty() {
                str_of(d, &["student"]).to_string()
            } else {
                format!("{} {name}", str_of(d, &["student"]))
            };
            println!("  {who} {}: {}. {}", str_of(d, &["course"]), str_of(d, &["reason"]), str_of(d, &["advice"]));
        }
    }
    for v in list(result, &["report", "violations"]) {
        if matches!(v.get("hard"), Some(Value::Bool(true))) {
            println!("[지키지 못한 조건] {}", str_of(v, &["message"]));
        }
    }
}

/// The earlier plan of `--keep` (a plan, or a 편성 파일 holding one), as JSON text.
fn earlier_json(path: &str) -> Result<String, Fail> {
    let v = json::parse(&read(path))
        .map_err(|_| Fail::Input(vec![path.to_string()], String::from("앞 편성 파일이 JSON이 아니에요")))?;
    let plan = match (v.get("sections"), v.get("plan")) {
        (None, Some(p)) => p,
        _ => &v,
    };
    match plan.get("sections") {
        Some(Value::Arr(_)) => Ok(json::to_string(&v)),
        _ => Err(Fail::Input(vec![path.to_string()], String::from("앞 편성 파일에 편성(sections)이 없어요"))),
    }
}

/// What moved since the earlier plan, from the `keep`, `raised` and `stay` of a solve or
/// a check with --keep.
fn print_kept(j: &Value) {
    let Some(k) = get(j, &["keep"]) else { return };
    let n = |key: &str| int_of(k, &[key]);
    println!(
        "앞 편성의 선택 {}개: 그대로 {}개, 같은 블록 다른 반 {}개, 블록이 바뀜 {}개, 빠짐 {}개. 새로 넣은 선택 {}개.",
        n("earlier"),
        n("same"),
        n("section"),
        n("block"),
        n("left"),
        n("placed")
    );
    let moved: Vec<&Value> = list(k, &["changes"]).iter().filter(|c| str_of(c, &["fate"]) != "placed").collect();
    if !moved.is_empty() {
        println!("옮긴 선택 {}개 (학생 {}명):", moved.len(), n("students"));
    }
    const SHOWN: usize = 40;
    for c in moved.iter().take(SHOWN) {
        let name = str_of(c, &["name"]);
        let who = if name.is_empty() {
            str_of(c, &["student"]).to_string()
        } else {
            format!("{} {name}", str_of(c, &["student"]))
        };
        let place = |a: &str, b: &str| match str_of(c, &[a]) {
            "" => String::from("조정"),
            x => format!("{x} ({} 블록)", str_of(c, &[b])),
        };
        println!(
            "  {who} {}: {} → {}, {}",
            str_of(c, &["course"]),
            place("from", "from_block"),
            place("to", "to_block"),
            str_of(c, &["words"])
        );
    }
    if moved.len() > SHOWN {
        println!("  외 {}개 (--json, 또는 xlsx --keep의 '바뀐 학생' 시트)", moved.len() - SHOWN);
    }
    for r in list(k, &["renamed"]) {
        println!(
            "반 이름만 바뀐 반: {} → {} ({} 블록, 학생 그대로)",
            str_of(r, &["from"]),
            str_of(r, &["to"]),
            str_of(r, &["block"])
        );
    }
    for r in list(j, &["raised"]) {
        let course = str_of(r, &["course"]);
        println!(
            "{course}{} 반 수를 정하지 않은 과목이라 앞 편성처럼 반을 {}개까지 두었어요(지금 신청 인원으로는 {}개). 이 편성을 check·xlsx 할 때도 --keep을 주세요.",
            blockplan::josa(course, "은", "는"),
            int_of(r, &["sections"]),
            int_of(r, &["needed"])
        );
    }
    if let Some(s @ Value::Obj(_)) = get(j, &["other"]) {
        let (cost, now, moved) = (int_of(s, &["cost"]), int_of(j, &["cost"]), int_of(s, &["keep", "moved"]));
        if cost < now {
            println!(
                "조정을 {cost}개로 줄이려면 앞 편성의 선택 {moved}개를 옮겨야 해요(이 편성은 {}개). 그 편성은 --json의 other에 있어요.",
                n("moved")
            );
        } else {
            println!(
                "조정을 {cost}개로 두면(지금보다 {}개 더) 옮길 선택이 {}개에서 {moved}개로 줄어요. 그 편성은 --json의 other에 있어요.",
                cost - now,
                n("moved")
            );
        }
    }
}

fn opts_json(pairs: &[(&str, Option<String>)]) -> String {
    let fields: Vec<String> =
        pairs.iter().filter_map(|(k, v)| v.as_ref().map(|v| format!("{}:{v}", cli::json_str(k)))).collect();
    format!("{{{}}}", fields.join(","))
}

fn run(args: &[String]) -> Result<ExitCode, Fail> {
    let cmd = args
        .first()
        .map(String::as_str)
        .ok_or("give a command: import, bound, solve, check, whatif, xlsx, wcnf or exam-...")?;
    let mut pos: Vec<&str> = Vec::new();
    let (mut as_json, mut out) = (false, None::<String>);
    let mut num: Vec<(&str, Option<String>)> = [
        "--blocks",
        "--rooms",
        "--max",
        "--min",
        "--seconds",
        "--polls",
        "--periods",
        "--seats",
        "--exam-staff",
        "--study-staff",
        "--columns",
    ]
    .iter()
    .map(|k| (*k, None))
    .collect();
    let mut title: Option<String> = None;
    let mut start: Option<String> = None;
    let mut keep: Option<String> = None;
    let mut days: Option<String> = None;
    let mut skip: Option<String> = None;
    let mut common: Option<String> = None;
    let mut first_day: Option<String> = None;
    let mut shared: Option<String> = None;
    let (mut room_file, mut mode, mut seating_file) = (None::<String>, None::<String>, None::<String>);
    let (mut own_room, mut no_study, mut by_groups) = (false, false, false);
    let mut it = args[1..].iter();
    let mut rest = false;
    while let Some(a) = it.next() {
        if rest {
            pos.push(a);
            continue;
        }
        let mut val = |n: &str| it.next().cloned().ok_or(format!("{n} needs a value"));
        match a.as_str() {
            "--" => rest = true,
            "--json" => as_json = true,
            "-o" | "--out" => out = Some(val("-o")?),
            "--title" => title = Some(val("--title")?),
            "--start" => start = Some(val("--start")?),
            "--keep" => keep = Some(val("--keep")?),
            "--days" => days = Some(val("--days")?),
            "--skip" => skip = Some(val("--skip")?),
            "--common" => common = Some(val("--common")?),
            "--first-day" => first_day = Some(val("--first-day")?),
            "--shared" => shared = Some(val("--shared")?),
            "--rooms" if cmd == "exam-rooms" => room_file = Some(val("--rooms")?),
            "--seating" => seating_file = Some(val("--seating")?),
            "--mode" => mode = Some(val("--mode")?),
            "--own-room" => own_room = true,
            "--no-study" => no_study = true,
            "--by-groups" => by_groups = true,
            k if num.iter().any(|(n, _)| *n == k) => {
                let v = val(k)?;
                let ok =
                    if k == "--seconds" { v.parse::<f64>().is_ok_and(|x| x > 0.0) } else { v.parse::<u64>().is_ok() };
                if !ok {
                    return Err(Fail::Usage(format!("{k} needs a number")));
                }
                if let Some(slot) = num.iter_mut().find(|(n, _)| *n == k) {
                    slot.1 = Some(v);
                }
            }
            "-" => pos.push(a),
            s if s.starts_with('-') => cli::usage_error(format_args!("unknown option '{s}'")),
            s => pos.push(s),
        }
    }
    let n = |k: &str| num.iter().find(|(x, _)| *x == k).and_then(|(_, v)| v.clone());
    let allowed: &[&str] = match cmd {
        "import" => &["--blocks", "--rooms", "--max", "--min"],
        "solve" | "exam-solve" | "whatif" => &["--seconds", "--polls"],
        "exam-draft" | "exam-roster" => &["--periods"],
        "exam-rooms" => &["--seconds", "--polls", "--seats", "--exam-staff", "--study-staff"],
        "exam-seatmap" => &["--columns"],
        _ => &[],
    };
    if let Some((k, _)) = num.iter().find(|(k, v)| v.is_some() && !allowed.contains(k)) {
        return Err(Fail::Usage(format!("{k} is not an option of {cmd}")));
    }
    if start.is_some() && !matches!(cmd, "solve" | "exam-solve") {
        return Err(Fail::Usage(format!("--start is not an option of {cmd}")));
    }
    if keep.is_some() && !matches!(cmd, "solve" | "check" | "xlsx") {
        return Err(Fail::Usage(format!("--keep is an option of solve, check and xlsx, not of {cmd}")));
    }
    if keep.is_some() && start.is_some() {
        return Err(Fail::Usage(String::from("--keep starts from the earlier plan: leave out --start")));
    }
    if skip.is_some() && cmd != "exam-draft" {
        return Err(Fail::Usage(format!("--skip is an option of exam-draft, not of {cmd}")));
    }
    if (days.is_some() || common.is_some()) && !matches!(cmd, "exam-draft" | "exam-roster") {
        return Err(Fail::Usage(format!(
            "--days and --common are options of exam-draft and exam-roster, not of {cmd}"
        )));
    }
    if cmd == "exam-roster" && common.as_deref().is_none_or(|c| c.split(',').all(|x| x.trim().is_empty())) {
        return Err(Fail::Usage(String::from("exam-roster needs --common: the exams every student on the list sits")));
    }
    if shared.is_some() && cmd != "exam-merge" {
        return Err(Fail::Usage(format!("--shared is an option of exam-merge, not of {cmd}")));
    }
    if first_day.is_some() && cmd != "exam-proctor" {
        return Err(Fail::Usage(format!("--first-day is an option of exam-proctor, not of {cmd}")));
    }
    if seating_file.is_some() && !matches!(cmd, "exam-xlsx" | "exam-proctor" | "exam-seatmap" | "exam-slips") {
        return Err(Fail::Usage(format!(
            "--seating is an option of exam-xlsx, exam-proctor, exam-seatmap and exam-slips, not of {cmd}"
        )));
    }
    if cmd == "exam-seatmap" && seating_file.is_none() {
        return Err(Fail::Usage(String::from("exam-seatmap needs --seating: a seating from exam-rooms")));
    }
    if let Some(c) = n("--columns") {
        if !c.parse::<u32>().is_ok_and(|c| (1..=blockplan::seatmap::MAX_COLUMNS).contains(&c)) {
            return Err(Fail::Usage(format!("--columns is 1 to {}", blockplan::seatmap::MAX_COLUMNS)));
        }
    }
    if by_groups && cmd != "import" {
        return Err(Fail::Usage(format!("--by-groups is an option of import, not of {cmd}")));
    }
    if by_groups && n("--blocks").is_some() {
        return Err(Fail::Usage(String::from("--by-groups gives the blocks: leave out --blocks")));
    }
    if (mode.is_some() || own_room || no_study) && cmd != "exam-rooms" {
        return Err(Fail::Usage(format!("--mode, --own-room and --no-study are options of exam-rooms, not of {cmd}")));
    }
    if let Some(x) = &mode {
        if !matches!(x.as_str(), "fixed" | "move") {
            return Err(Fail::Usage(format!("--mode is fixed or move, not {x}")));
        }
    }
    if title.is_some()
        && !matches!(
            cmd,
            "import"
                | "xlsx"
                | "exam-draft"
                | "exam-roster"
                | "exam-merge"
                | "exam-xlsx"
                | "exam-proctor"
                | "exam-seatmap"
                | "exam-slips"
        )
    {
        return Err(Fail::Usage(format!("--title is not an option of {cmd}")));
    }
    if out.is_some()
        && !matches!(
            cmd,
            "import"
                | "solve"
                | "xlsx"
                | "wcnf"
                | "exam-draft"
                | "exam-roster"
                | "exam-merge"
                | "exam-solve"
                | "exam-xlsx"
                | "exam-proctor"
                | "exam-rooms"
                | "exam-seatmap"
                | "exam-slips"
        )
    {
        return Err(Fail::Usage(format!("-o is not an option of {cmd}")));
    }
    if as_json && matches!(cmd, "xlsx" | "wcnf" | "exam-xlsx" | "exam-proctor" | "exam-seatmap" | "exam-slips") {
        return Err(Fail::Usage(format!("--json is not an option of {cmd}")));
    }
    match (cmd, pos.as_slice()) {
        ("import", [path]) => {
            let bytes = read_bytes(path);
            let opts = opts_json(&[
                ("blocks", n("--blocks")),
                ("rooms", n("--rooms")),
                ("max", n("--max")),
                ("min", n("--min")),
                ("title", title.as_deref().map(cli::json_str)),
                ("by_groups", by_groups.then(|| String::from("true"))),
            ]);
            let report = import_op(&bytes, &opts).map_err(|e| Fail::Input(vec![path.to_string()], e))?;
            let j = json::parse(&report).map_err(|_| "internal: report is not JSON")?;
            let project = get(&j, &["project"]).map(json::to_string).unwrap_or_default();
            if let Some(p) = &out {
                write(p, project.as_bytes());
            }
            if as_json {
                let warnings: Vec<String> = list(&j, &["table", "warnings"])
                    .iter()
                    .chain(list(&j, &["registration", "warnings"]))
                    .filter_map(|w| if let Value::Str(s) = w { Some(s.as_str()) } else { None })
                    .map(|w| cli::finding_json("blockplan/import-note", "low", w))
                    .collect();
                println!("{}", cli::json_line(path, true, &warnings, &report));
                return Ok(ExitCode::SUCCESS);
            }
            // the header's rows: the 선택군 labels' row over the course names, if any
            let row = |k: &str| int_of(&j, &["registration", k]);
            let first = if row("group_row") > 0 { row("header_row").min(row("group_row")) } else { row("header_row") };
            let last = row("header_row").max(row("course_row"));
            let head = if first == last { format!("{first}") } else { format!("{first}~{last}") };
            println!(
                "{} 형식, {} ({head}번째 줄이 머리글)",
                str_of(&j, &["table", "format"]),
                str_of(&j, &["registration", "layout_words"])
            );
            println!(
                "학생 {}명, 선택 {}개, 과목 {}개 (한 학생이 가장 많이 고른 수 {})",
                int_of(&j, &["registration", "students"]),
                int_of(&j, &["registration", "choices"]),
                list(&j, &["registration", "courses"]).len(),
                int_of(&j, &["registration", "most_choices"])
            );
            for c in list(&j, &["registration", "courses"]) {
                println!("  {} {}명", str_of(c, &["name"]), int_of(c, &["count"]));
            }
            let strs = |v: &Value, k: &str| -> Vec<String> {
                list(v, &[k])
                    .iter()
                    .filter_map(|c| if let Value::Str(s) = c { Some(s.clone()) } else { None })
                    .collect()
            };
            // with --by-groups, each 선택군's blocks too (and the blocks of the courses in none)
            let by = list(&j, &["group_blocks"]);
            for g in if by.is_empty() { list(&j, &["registration", "groups"]) } else { by } {
                let name = str_of(g, &["name"]);
                let what =
                    if name.is_empty() { String::from("선택군 밖 과목") } else { format!("선택군 {name}") };
                let blocks = strs(g, "blocks");
                let at = if blocks.is_empty() { String::new() } else { format!(" (블록 {})", blocks.join(", ")) };
                println!("{what}: {}{at}", strs(g, "courses").join(", "));
            }
            for w in list(&j, &["table", "warnings"]).iter().chain(list(&j, &["registration", "warnings"])) {
                if let Value::Str(s) = w {
                    println!("참고: {s}");
                }
            }
            if out.is_none() {
                println!("{project}");
            }
            Ok(ExitCode::SUCCESS)
        }
        ("bound", [path]) => {
            let report = bound_op(&read(path)).map_err(|e| Fail::Input(vec![path.to_string()], e))?;
            let j = json::parse(&report).map_err(|_| "internal: report is not JSON")?;
            let drops = int_of(&j, &["bound", "drops"]);
            let msgs: Vec<&str> = list(&j, &["bound", "messages"])
                .iter()
                .filter_map(|m| if let Value::Str(s) = m { Some(s.as_str()) } else { None })
                .collect();
            if as_json {
                let fs: Vec<String> =
                    msgs.iter().map(|m| cli::finding_json("blockplan/must-leave-out", "medium", m)).collect();
                println!("{}", cli::json_line(path, drops == 0, &fs, &report));
            } else {
                println!(
                    "학생 {}명, 선택 {}개, 블록 {}개",
                    int_of(&j, &["students"]),
                    int_of(&j, &["choices"]),
                    int_of(&j, &["blocks"])
                );
                if drops == 0 {
                    println!("미리 알 수 있는 조정은 없어요.");
                } else {
                    println!("적어도 {drops}개는 조정이 필요해요:");
                }
                for m in &msgs {
                    println!("  {m}");
                }
            }
            Ok(if drops == 0 { ExitCode::SUCCESS } else { ExitCode::from(1) })
        }
        ("solve", [path]) => {
            let src = read(path);
            let start = match &start {
                Some(p) => {
                    let text = read(p);
                    let v = json::parse(&text)
                        .map_err(|_| Fail::Input(vec![p.clone()], String::from("시작 편성 파일이 JSON이 아니에요")))?;
                    Some(json::to_string(&v))
                }
                None => None,
            };
            let had_start = start.is_some();
            let keep = keep.as_ref().map(|p| earlier_json(p)).transpose()?;
            let opts =
                opts_json(&[("seconds", n("--seconds")), ("polls", n("--polls")), ("start", start), ("keep", keep)]);
            let t0 = std::time::Instant::now();
            let mut now = || t0.elapsed().as_secs_f64() * 1000.0;
            let mut progress = |p: &str| {
                if !as_json {
                    if let Ok(v) = json::parse(p) {
                        eprintln!(
                            "  더 나은 편성: 조정 {}개 ({:.1}초)",
                            int_of(&v, &["cost"]),
                            t0.elapsed().as_secs_f64()
                        );
                    }
                }
            };
            let report =
                solve_op(&src, &opts, &mut now, &mut progress).map_err(|e| Fail::Input(vec![path.to_string()], e))?;
            let j = json::parse(&report).map_err(|_| "internal: report is not JSON")?;
            let status = str_of(&j, &["status"]).to_string();
            let result = get(&j, &["result"]);
            if let (Some(p), Some(r)) = (&out, result) {
                write(p, plan_text(r).as_bytes());
            }
            let ok = result.is_some_and(result_ok);
            let code = match (status.as_str(), ok) {
                ("notfound", _) => ExitCode::from(3),
                (_, true) => ExitCode::SUCCESS,
                _ => ExitCode::from(1),
            };
            if as_json {
                let fs = result.map(findings).unwrap_or_default();
                println!("{}", cli::json_line(path, ok, &fs, &report));
                return Ok(code);
            }
            if let Some(r) = result {
                print_result(r);
            }
            println!("{}", str_of(&j, &["words"]));
            match get(&j, &["started"]) {
                Some(Value::Int(c)) => println!("시작 편성(조정 {c}개)에서 출발했어요."),
                _ if had_start => println!("시작 편성이 지금 설정과 맞지 않아 처음부터 짰어요."),
                _ => {}
            }
            print_kept(&j);
            let lb = int_of(&j, &["lower_bound"]);
            if result.is_some() && status != "optimal" && lb > 0 {
                println!("어떤 편성이든 적어도 {lb}개는 조정이 필요해요.");
            }
            for m in list(&j, &["bound", "messages"]) {
                if let Value::Str(s) = m {
                    println!("  {s}");
                }
            }
            Ok(code)
        }
        ("check", [project_path, plan_path]) => {
            let (ps, ls) = (read(project_path), read(plan_path));
            let mut inputs = vec![project_path.to_string(), plan_path.to_string()];
            let report = match &keep {
                Some(k) => {
                    let earlier = earlier_json(k)?;
                    let plan = json::parse(&ls).map_err(|_| {
                        Fail::Input(vec![plan_path.to_string()], String::from("편성 파일이 JSON이 아니에요"))
                    })?;
                    inputs.push(k.clone());
                    let opts = opts_json(&[("plan", Some(json::to_string(&plan))), ("earlier", Some(earlier))]);
                    compare_op(&ps, &opts)
                }
                None => check_op(&ps, &ls),
            };
            let report = report.map_err(|e| Fail::Input(inputs.clone(), e))?;
            let j = json::parse(&report).map_err(|_| "internal: report is not JSON")?;
            let ok = result_ok(&j);
            if as_json {
                println!("{}", cli::json_line_all(&inputs, ok, &findings(&j), &report));
            } else {
                print_result(&j);
                if ok {
                    println!("모든 조건을 지켰어요.");
                }
                print_kept(&j);
            }
            Ok(if ok { ExitCode::SUCCESS } else { ExitCode::from(1) })
        }
        ("whatif", [project_path, plan_path]) => {
            let (ps, ls) = (read(project_path), read(plan_path));
            let inputs = vec![project_path.to_string(), plan_path.to_string()];
            let plan = json::parse(&ls)
                .map_err(|_| Fail::Input(vec![plan_path.to_string()], String::from("편성 파일이 JSON이 아니에요")))?;
            let opts = opts_json(&[
                ("plan", Some(json::to_string(&plan))),
                ("seconds", n("--seconds")),
                ("polls", n("--polls")),
            ]);
            let t0 = std::time::Instant::now();
            let mut now = || t0.elapsed().as_secs_f64() * 1000.0;
            let mut progress = |p: &str| {
                if !as_json {
                    if let Ok(v) = json::parse(p) {
                        let what = str_of(&v, &["trial", "words"]);
                        eprintln!(
                            "  {}/{} {} ({:.1}초)",
                            int_of(&v, &["done"]),
                            int_of(&v, &["of"]),
                            if what.is_empty() { "설정 그대로" } else { what },
                            t0.elapsed().as_secs_f64()
                        );
                    }
                }
            };
            let report = whatif_op(&ps, &opts, &mut now, &mut progress).map_err(|e| Fail::Input(inputs.clone(), e))?;
            let j = json::parse(&report).map_err(|_| "internal: report is not JSON")?;
            let (before, same) = (int_of(&j, &["before"]), int_of(&j, &["same", "cost"]));
            let ok = before == 0;
            let helps: Vec<&Value> = list(&j, &["trials"]).iter().filter(|t| int_of(t, &["gain"]) > 0).collect();
            if as_json {
                let fs: Vec<String> = helps
                    .iter()
                    .map(|t| {
                        let msg = format!(
                            "{}: 조정 {same}개 → {}개. {}",
                            str_of(t, &["words"]),
                            int_of(t, &["cost"]),
                            str_of(t, &["effect"])
                        );
                        cli::finding_json("blockplan/what-if", "low", &msg)
                    })
                    .collect();
                println!("{}", cli::json_line_all(&inputs, ok, &fs, &report));
            } else {
                println!("지금 편성: 조정 {before}개");
                if same < before {
                    println!("설정을 그대로 두고 더 찾으면: 조정 {same}개");
                }
                for t in list(&j, &["trials"]) {
                    let gain = int_of(t, &["gain"]);
                    if gain > 0 {
                        println!(
                            "  {}: 조정 {}개 ({gain}개 적게). {}",
                            str_of(t, &["words"]),
                            int_of(t, &["cost"]),
                            str_of(t, &["effect"])
                        );
                    } else {
                        println!("  {}: 줄지 않아요", str_of(t, &["words"]));
                    }
                }
                println!("{}", str_of(&j, &["words"]));
            }
            Ok(if ok { ExitCode::SUCCESS } else { ExitCode::from(1) })
        }
        ("xlsx", [project_path, plan_path]) => {
            let (ps, mut ls) = (read(project_path), read(plan_path));
            let mut extra = Vec::new();
            if let Some(t) = &title {
                extra.push(("title", json::s(t)));
            }
            if let Some(k) = &keep {
                let v = json::parse(&earlier_json(k)?).map_err(|_| "internal: earlier plan is not JSON")?;
                extra.push(("earlier", v));
            }
            if let Ok(Value::Obj(mut f)) = json::parse(&ls) {
                for (key, v) in extra {
                    f.retain(|(k, _)| k != key);
                    f.push((key.to_string(), v));
                }
                ls = json::to_string(&Value::Obj(f));
            }
            let (meta, bytes) =
                xlsx_op(&ps, &ls).map_err(|e| Fail::Input(vec![project_path.to_string(), plan_path.to_string()], e))?;
            let j = json::parse(&meta).map_err(|_| "internal: meta is not JSON")?;
            let path = out.unwrap_or_else(|| str_of(&j, &["filename"]).to_string());
            write(&path, &bytes);
            eprintln!("{path}: {} bytes", bytes.len());
            Ok(ExitCode::SUCCESS)
        }
        ("wcnf", [path]) => {
            let (meta, bytes) = wcnf_op(&read(path)).map_err(|e| Fail::Input(vec![path.to_string()], e))?;
            match out {
                Some(p) => {
                    write(&p, &bytes);
                    eprintln!("{p}: {meta}");
                }
                None => {
                    use std::io::Write as _;
                    // a closed pipe (`| head`) is not an error
                    let _ = std::io::stdout().write_all(&bytes);
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        ("exam-draft", [project_path, rest @ ..]) if rest.len() <= 1 => {
            let mut inputs = vec![project_path.to_string()];
            let plan =
                match rest.first() {
                    Some(p) => {
                        inputs.push(p.to_string());
                        let text = read(p);
                        Some(json::to_string(&json::parse(&text).map_err(|_| {
                            Fail::Input(vec![p.to_string()], String::from("편성 파일이 JSON이 아니에요"))
                        })?))
                    }
                    None => None,
                };
            let list = |v: &Option<String>| {
                v.as_ref().map(|x| {
                    let items: Vec<String> =
                        x.split(',').map(str::trim).filter(|s| !s.is_empty()).map(cli::json_str).collect();
                    format!("[{}]", items.join(","))
                })
            };
            let days_json = match &days {
                Some(d) if d.trim().parse::<u32>().is_ok() => Some(d.trim().to_string()),
                Some(_) => list(&days),
                None => None,
            };
            let opts = opts_json(&[
                ("plan", plan),
                ("days", days_json),
                ("periods", n("--periods")),
                ("skip", list(&skip)),
                ("common", list(&common)),
                ("title", title.as_deref().map(cli::json_str)),
            ]);
            let report = exam_draft_op(&read(project_path), &opts).map_err(|e| Fail::Input(inputs.clone(), e))?;
            let j = json::parse(&report).map_err(|_| "internal: report is not JSON")?;
            let exam = get(&j, &["exam"]).map(json::to_string).unwrap_or_default();
            if let Some(p) = &out {
                write(p, exam.as_bytes());
            }
            let msgs = strs(&j, &["bound", "messages"]);
            let none = matches!(get(&j, &["bound", "none"]), Some(Value::Bool(true)));
            if as_json {
                let sev = if none { "medium" } else { "low" };
                let fs: Vec<String> = msgs.iter().map(|m| cli::finding_json("blockplan/exam-reason", sev, m)).collect();
                println!("{}", cli::json_line_all(&inputs, !none, &fs, &report));
                return Ok(if none { ExitCode::from(1) } else { ExitCode::SUCCESS });
            }
            print_exam_overview(&j);
            if out.is_none() {
                println!("{exam}");
            }
            Ok(if none { ExitCode::from(1) } else { ExitCode::SUCCESS })
        }
        ("exam-roster", [path]) => {
            let list = |v: &Option<String>| {
                v.as_ref().map(|x| {
                    let items: Vec<String> =
                        x.split(',').map(str::trim).filter(|s| !s.is_empty()).map(cli::json_str).collect();
                    format!("[{}]", items.join(","))
                })
            };
            let days_json = match &days {
                Some(d) if d.trim().parse::<u32>().is_ok() => Some(d.trim().to_string()),
                Some(_) => list(&days),
                None => None,
            };
            let opts = opts_json(&[
                ("days", days_json),
                ("periods", n("--periods")),
                ("common", list(&common)),
                ("title", title.as_deref().map(cli::json_str)),
            ]);
            let report =
                exam_roster_op(&read_bytes(path), &opts).map_err(|e| Fail::Input(vec![path.to_string()], e))?;
            let j = json::parse(&report).map_err(|_| "internal: report is not JSON")?;
            let exam = get(&j, &["exam"]).map(json::to_string).unwrap_or_default();
            if let Some(p) = &out {
                write(p, exam.as_bytes());
            }
            let none = matches!(get(&j, &["bound", "none"]), Some(Value::Bool(true)));
            if as_json {
                let sev = if none { "medium" } else { "low" };
                let fs: Vec<String> = strs(&j, &["table", "warnings"])
                    .into_iter()
                    .chain(strs(&j, &["roster", "warnings"]))
                    .map(|w| cli::finding_json("blockplan/import-note", "low", w))
                    .chain(
                        strs(&j, &["bound", "messages"])
                            .iter()
                            .map(|m| cli::finding_json("blockplan/exam-reason", sev, m)),
                    )
                    .collect();
                println!("{}", cli::json_line(path, !none, &fs, &report));
                return Ok(if none { ExitCode::from(1) } else { ExitCode::SUCCESS });
            }
            let ids = strs(&j, &["roster", "id_columns"]);
            println!(
                "{} 형식, 학생 {}명 ({}번째 줄이 머리글, 학번 {}, 이름 {})",
                str_of(&j, &["table", "format"]),
                int_of(&j, &["roster", "students"]),
                int_of(&j, &["roster", "header_row"]),
                if ids.is_empty() { String::from("없음") } else { ids.join("·") + "열" },
                match get(&j, &["roster", "name_column"]) {
                    Some(Value::Str(c)) => format!("{c}열"),
                    _ => String::from("없음"),
                }
            );
            for w in strs(&j, &["table", "warnings"]).into_iter().chain(strs(&j, &["roster", "warnings"])) {
                println!("참고: {w}");
            }
            print_exam_overview(&j);
            if out.is_none() {
                println!("{exam}");
            }
            Ok(if none { ExitCode::from(1) } else { ExitCode::SUCCESS })
        }
        ("exam-merge", paths) if paths.len() >= 2 => {
            let inputs: Vec<String> = paths.iter().map(|p| p.to_string()).collect();
            let mut weeks = Vec::new();
            for p in paths {
                weeks.push(
                    json::parse(&read(p)).map_err(|_| {
                        Fail::Input(vec![p.to_string()], String::from("고사 주간 파일이 JSON이 아니에요"))
                    })?,
                );
            }
            let names = shared.as_ref().map(|x| {
                let items: Vec<String> =
                    x.split(',').map(str::trim).filter(|s| !s.is_empty()).map(cli::json_str).collect();
                format!("[{}]", items.join(","))
            });
            let opts = opts_json(&[("shared", names), ("title", title.as_deref().map(cli::json_str))]);
            let report = exam_merge_op(&json::to_string(&Value::Arr(weeks)), &opts)
                .map_err(|e| Fail::Input(inputs.clone(), e))?;
            let j = json::parse(&report).map_err(|_| "internal: report is not JSON")?;
            let exam = get(&j, &["exam"]).map(json::to_string).unwrap_or_default();
            if let Some(p) = &out {
                write(p, exam.as_bytes());
            }
            let none = matches!(get(&j, &["bound", "none"]), Some(Value::Bool(true)));
            if as_json {
                let sev = if none { "medium" } else { "low" };
                let fs: Vec<String> = strs(&j, &["bound", "messages"])
                    .iter()
                    .map(|m| cli::finding_json("blockplan/exam-reason", sev, m))
                    .collect();
                println!("{}", cli::json_line_all(&inputs, !none, &fs, &report));
                return Ok(if none { ExitCode::from(1) } else { ExitCode::SUCCESS });
            }
            print_exam_overview(&j);
            for r in list(&j, &["renamed"]) {
                println!(
                    "{}번째 주간의 {} → {} (학년마다 따로 보는 시험)",
                    int_of(r, &["week"]),
                    str_of(r, &["from"]),
                    str_of(r, &["to"])
                );
            }
            for note in strs(&j, &["notes"]) {
                println!("참고: {note}");
            }
            if out.is_none() {
                println!("{exam}");
            }
            Ok(if none { ExitCode::from(1) } else { ExitCode::SUCCESS })
        }
        ("exam-bound", [path]) => {
            let report = exam_bound_op(&read(path)).map_err(|e| Fail::Input(vec![path.to_string()], e))?;
            let j = json::parse(&report).map_err(|_| "internal: report is not JSON")?;
            let none = matches!(get(&j, &["bound", "none"]), Some(Value::Bool(true)));
            if as_json {
                let sev = if none { "medium" } else { "low" };
                let fs: Vec<String> = strs(&j, &["bound", "messages"])
                    .iter()
                    .map(|m| cli::finding_json("blockplan/exam-reason", sev, m))
                    .collect();
                println!("{}", cli::json_line(path, !none, &fs, &report));
            } else {
                print_exam_overview(&j);
            }
            Ok(if none { ExitCode::from(1) } else { ExitCode::SUCCESS })
        }
        ("exam-solve", [path]) => {
            let src = read(path);
            let start =
                match &start {
                    Some(p) => Some(json::to_string(&json::parse(&read(p)).map_err(|_| {
                        Fail::Input(vec![p.clone()], String::from("시작 시간표 파일이 JSON이 아니에요"))
                    })?)),
                    None => None,
                };
            let opts = opts_json(&[("seconds", n("--seconds")), ("polls", n("--polls")), ("start", start)]);
            let t0 = std::time::Instant::now();
            let mut now = || t0.elapsed().as_secs_f64() * 1000.0;
            let mut progress = |p: &str| {
                if !as_json {
                    if let Ok(v) = json::parse(p) {
                        eprintln!(
                            "  더 나은 시간표: 넘는 시험 {}개 ({:.1}초)",
                            int_of(&v, &["cost"]),
                            t0.elapsed().as_secs_f64()
                        );
                    }
                }
            };
            let report = exam_solve_op(&src, &opts, &mut now, &mut progress)
                .map_err(|e| Fail::Input(vec![path.to_string()], e))?;
            let j = json::parse(&report).map_err(|_| "internal: report is not JSON")?;
            let status = str_of(&j, &["status"]).to_string();
            let result = get(&j, &["result"]);
            if let (Some(p), Some(r)) = (&out, result) {
                let tt = get(r, &["timetable"]).map(json::to_string).unwrap_or_else(|| String::from("[]"));
                write(p, format!("{{\"exams\":{tt}}}").as_bytes());
            }
            let ok = result.is_some_and(|r| matches!(get(r, &["report", "feasible"]), Some(Value::Bool(true))));
            let code = match (status.as_str(), ok) {
                ("notfound", _) => ExitCode::from(3),
                (_, true) => ExitCode::SUCCESS,
                _ => ExitCode::from(1),
            };
            if as_json {
                let fs = result.map(exam_findings).unwrap_or_else(|| {
                    strs(&j, &["bound", "messages"])
                        .iter()
                        .map(|m| cli::finding_json("blockplan/exam-reason", "medium", m))
                        .collect()
                });
                println!("{}", cli::json_line(path, ok, &fs, &report));
                return Ok(code);
            }
            if let Some(r) = result {
                print_exam_result(r);
            }
            println!("{}", str_of(&j, &["words"]));
            for m in strs(&j, &["bound", "messages"]) {
                println!("  {m}");
            }
            Ok(code)
        }
        ("exam-check", [exam_path, tt_path]) => {
            let inputs = vec![exam_path.to_string(), tt_path.to_string()];
            let report = exam_check_op(&read(exam_path), &read(tt_path)).map_err(|e| Fail::Input(inputs.clone(), e))?;
            let j = json::parse(&report).map_err(|_| "internal: report is not JSON")?;
            let ok = matches!(get(&j, &["report", "feasible"]), Some(Value::Bool(true)));
            if as_json {
                println!("{}", cli::json_line_all(&inputs, ok, &exam_findings(&j), &report));
            } else {
                print_exam_result(&j);
                if ok {
                    println!("모든 조건을 지켰어요.");
                }
            }
            Ok(if ok { ExitCode::SUCCESS } else { ExitCode::from(1) })
        }
        ("exam-xlsx", [exam_path, tt_path]) => {
            let es = read(exam_path);
            let mut ts = with_fields(read(tt_path), &[("title", &title)]);
            if let Some(p) = &seating_file {
                ts = with_seating(ts, p)?;
            }
            let (meta, bytes) =
                exam_xlsx_op(&es, &ts).map_err(|e| Fail::Input(vec![exam_path.to_string(), tt_path.to_string()], e))?;
            let j = json::parse(&meta).map_err(|_| "internal: meta is not JSON")?;
            let path = out.unwrap_or_else(|| str_of(&j, &["filename"]).to_string());
            write(&path, &bytes);
            eprintln!("{path}: {} bytes", bytes.len());
            Ok(ExitCode::SUCCESS)
        }
        ("exam-proctor", [exam_path, tt_path]) => {
            let es = read(exam_path);
            let mut ts = with_fields(read(tt_path), &[("title", &title), ("first_day", &first_day)]);
            if let Some(p) = &seating_file {
                ts = with_seating(ts, p)?;
            }
            let (meta, bytes) = exam_proctor_op(&es, &ts)
                .map_err(|e| Fail::Input(vec![exam_path.to_string(), tt_path.to_string()], e))?;
            let j = json::parse(&meta).map_err(|_| "internal: meta is not JSON")?;
            let path = out.unwrap_or_else(|| str_of(&j, &["filename"]).to_string());
            write(&path, &bytes);
            let uses = int_of(&j, &["uses"]);
            eprintln!(
                "{path}: {} bytes (시험 {}교시, 고사실 {}곳{})",
                bytes.len(),
                int_of(&j, &["periods"]),
                list(&j, &["rooms"]).len(),
                if uses > 0 { format!(", 교시별 고사실 사용 {uses}줄") } else { String::new() }
            );
            for note in strs(&j, &["notes"]) {
                eprintln!("참고: {note}");
            }
            Ok(ExitCode::SUCCESS)
        }
        ("exam-seatmap", [exam_path, tt_path]) => {
            let es = read(exam_path);
            let mut ts = with_fields(read(tt_path), &[("title", &title), ("columns", &n("--columns"))]);
            if let Some(p) = &seating_file {
                ts = with_seating(ts, p)?;
            }
            let (meta, bytes) = exam_seatmap_op(&es, &ts)
                .map_err(|e| Fail::Input(vec![exam_path.to_string(), tt_path.to_string()], e))?;
            let j = json::parse(&meta).map_err(|_| "internal: meta is not JSON")?;
            let path = out.unwrap_or_else(|| str_of(&j, &["filename"]).to_string());
            write(&path, &bytes);
            eprintln!(
                "{path}: {} bytes (고사실 {}곳, 배치도 {}장, 학생 {}명, {}분단)",
                bytes.len(),
                int_of(&j, &["rooms"]),
                int_of(&j, &["charts"]),
                int_of(&j, &["students"]),
                int_of(&j, &["columns"])
            );
            for p in strs(&j, &["problems"]) {
                eprintln!("[지키지 못한 조건] {p}");
            }
            Ok(ExitCode::SUCCESS)
        }
        ("exam-slips", [exam_path, tt_path]) => {
            let es = read(exam_path);
            let mut ts = with_fields(read(tt_path), &[("title", &title)]);
            if let Some(p) = &seating_file {
                ts = with_seating(ts, p)?;
            }
            let (meta, bytes) = exam_slips_op(&es, &ts)
                .map_err(|e| Fail::Input(vec![exam_path.to_string(), tt_path.to_string()], e))?;
            let j = json::parse(&meta).map_err(|_| "internal: meta is not JSON")?;
            let path = out.unwrap_or_else(|| str_of(&j, &["filename"]).to_string());
            write(&path, &bytes);
            eprintln!(
                "{path}: {} bytes (학생 {}명, {}개 반, {}장, 한 장에 {}명)",
                bytes.len(),
                int_of(&j, &["students"]),
                int_of(&j, &["classes"]),
                int_of(&j, &["pages"]),
                int_of(&j, &["per_page"])
            );
            let left = int_of(&j, &["left"]);
            if left > 0 {
                eprintln!("이번 주에 시험이 없는 학생 {left}명은 뺐어요");
            }
            for p in strs(&j, &["problems"]) {
                eprintln!("[지키지 못한 조건] {p}");
            }
            Ok(ExitCode::SUCCESS)
        }
        ("exam-rooms", [exam_path, tt_path]) => {
            let inputs = vec![exam_path.to_string(), tt_path.to_string()];
            let tt = json::parse(&read(tt_path))
                .map_err(|_| Fail::Input(vec![tt_path.to_string()], String::from("시간표 파일이 JSON이 아니에요")))?;
            let opts = opts_json(&[
                ("timetable", Some(json::to_string(&tt))),
                ("rooms", room_file.as_deref().map(|p| cli::json_str(&read(p)))),
                ("seats", n("--seats")),
                ("mode", mode.as_deref().map(cli::json_str)),
                ("own_room", own_room.then(|| String::from("true"))),
                ("study", no_study.then(|| String::from("false"))),
                ("exam_staff", n("--exam-staff")),
                ("study_staff", n("--study-staff")),
                ("seconds", n("--seconds")),
                ("polls", n("--polls")),
            ]);
            let t0 = std::time::Instant::now();
            let mut now = || t0.elapsed().as_secs_f64() * 1000.0;
            let mut progress = |p: &str| {
                if !as_json {
                    if let Ok(v) = json::parse(p) {
                        eprintln!(
                            "  더 나은 배치: 감독 {}회 ({:.1}초)",
                            int_of(&v, &["cost"]),
                            t0.elapsed().as_secs_f64()
                        );
                    }
                }
            };
            let report = exam_rooms_op(&read(exam_path), &opts, &mut now, &mut progress)
                .map_err(|e| Fail::Input(inputs.clone(), e))?;
            let j = json::parse(&report).map_err(|_| "internal: report is not JSON")?;
            let result = get(&j, &["result"]);
            if let (Some(p), Some(x)) = (&out, result.and_then(|r| get(r, &["seating"]))) {
                write(p, json::to_string(x).as_bytes());
            }
            let ok = result.is_some_and(|r| matches!(get(r, &["report", "ok"]), Some(Value::Bool(true))));
            let code = match (str_of(&j, &["status"]), ok) {
                ("notfound", _) => ExitCode::from(3),
                (_, true) => ExitCode::SUCCESS,
                _ => ExitCode::from(1),
            };
            if as_json {
                let fs = result.map(seat_findings).unwrap_or_else(|| {
                    strs(&j, &["bound", "short"])
                        .iter()
                        .map(|m| cli::finding_json("blockplan/seat-reason", "high", m))
                        .collect()
                });
                println!("{}", cli::json_line_all(&inputs, ok, &fs, &report));
                return Ok(code);
            }
            if let Some(r) = result {
                print_seat_result(r);
            }
            println!("{}", str_of(&j, &["words"]));
            for m in strs(&j, &["bound", "short"]) {
                println!("  {m}");
            }
            Ok(code)
        }
        ("exam-rooms-check", [exam_path, tt_path, seat_path]) => {
            let inputs = vec![exam_path.to_string(), tt_path.to_string(), seat_path.to_string()];
            let tt = json::parse(&read(tt_path))
                .map_err(|_| Fail::Input(vec![tt_path.to_string()], String::from("시간표 파일이 JSON이 아니에요")))?;
            let seating = match json::parse(&read(seat_path)) {
                Ok(Value::Obj(mut f)) => {
                    f.retain(|(k, _)| k != "timetable");
                    f.push((String::from("timetable"), tt));
                    Value::Obj(f)
                }
                _ => {
                    return Err(Fail::Input(
                        vec![seat_path.to_string()],
                        String::from("고사실 배정 파일이 JSON 객체가 아니에요"),
                    ));
                }
            };
            let report = exam_rooms_check_op(&read(exam_path), &json::to_string(&seating))
                .map_err(|e| Fail::Input(inputs.clone(), e))?;
            let j = json::parse(&report).map_err(|_| "internal: report is not JSON")?;
            let result = get(&j, &["result"]).ok_or("internal: no result")?;
            let ok = matches!(get(result, &["report", "ok"]), Some(Value::Bool(true)));
            if as_json {
                println!("{}", cli::json_line_all(&inputs, ok, &seat_findings(result), &report));
            } else {
                print_seat_result(result);
                if ok {
                    println!(
                        "모든 조건을 지켰어요. 감독 {}회 (하한 {}회)",
                        int_of(result, &["report", "cost"]),
                        int_of(&j, &["bound", "cost"])
                    );
                }
            }
            Ok(if ok { ExitCode::SUCCESS } else { ExitCode::from(1) })
        }
        _ => Err(Fail::Usage(format!("unknown command or wrong number of files: {cmd}"))),
    }
}

/// One finding per broken rule of a seating.
fn seat_findings(result: &Value) -> Vec<String> {
    strs(result, &["report", "problems"]).iter().map(|m| cli::finding_json("blockplan/seat-rule", "high", m)).collect()
}

/// Each period's proctors against what any seating needs, then each room's.
fn print_seat_result(r: &Value) {
    for p in list(r, &["periods"]) {
        println!(
            "{} {}교시: 감독 {}회 (하한 {}), 고사실 {}곳 가운데 시험 {}곳, 시험 {}명, 자리에 {}명",
            str_of(p, &["day"]),
            int_of(p, &["period"]),
            int_of(p, &["staff"]),
            int_of(p, &["bound"]),
            int_of(p, &["rooms"]),
            int_of(p, &["exam_rooms"]),
            int_of(p, &["sitting"]),
            int_of(p, &["present"])
        );
    }
    for room in list(r, &["rooms"]) {
        println!(
            "{} (좌석 {}): 학생 {}명, 감독 {}회",
            str_of(room, &["name"]),
            int_of(room, &["seats"]),
            int_of(room, &["students"]),
            int_of(room, &["staff"])
        );
    }
    for m in strs(r, &["report", "problems"]) {
        println!("[지키지 못한 조건] {m}");
    }
}

/// `text` (a JSON object) with the given fields set, when they are given and it parses.
fn with_fields(text: String, fields: &[(&str, &Option<String>)]) -> String {
    if fields.iter().all(|(_, v)| v.is_none()) {
        return text;
    }
    let Ok(Value::Obj(mut f)) = json::parse(&text) else { return text };
    for (k, v) in fields {
        if let Some(v) = v {
            f.retain(|(x, _)| x != k);
            f.push((k.to_string(), json::s(v)));
        }
    }
    json::to_string(&Value::Obj(f))
}

/// The timetable's JSON with the seating file under `"seating"` (a timetable list becomes
/// `{"exams": [...]}`; text that is not JSON is left for the op to refuse).
fn with_seating(text: String, path: &str) -> Result<String, Fail> {
    let seating = json::parse(&read(path))
        .map_err(|_| Fail::Input(vec![path.to_string()], String::from("고사실 배정 파일이 JSON이 아니에요")))?;
    let mut f = match json::parse(&text) {
        Ok(Value::Obj(f)) => f,
        Ok(x @ Value::Arr(_)) => vec![(String::from("exams"), x)],
        _ => return Ok(text),
    };
    f.retain(|(k, _)| k != "seating");
    f.push((String::from("seating"), seating));
    Ok(json::to_string(&Value::Obj(f)))
}

fn strs<'a>(v: &'a Value, path: &[&str]) -> Vec<&'a str> {
    list(v, path).iter().filter_map(|m| if let Value::Str(s) = m { Some(s.as_str()) } else { None }).collect()
}

/// One finding per broken rule of a timetable.
fn exam_findings(result: &Value) -> Vec<String> {
    strs(result, &["report", "messages"]).iter().map(|m| cli::finding_json("blockplan/exam-rule", "high", m)).collect()
}

fn print_exam_overview(j: &Value) {
    println!(
        "학생 {}명, 시험 {}과목, 시험 시간 {}개 (한 학생이 가장 많이 보는 수 {})",
        int_of(j, &["students"]),
        list(j, &["exams"]).len(),
        int_of(j, &["slots"]),
        int_of(j, &["most_exams"])
    );
    for x in list(j, &["exams"]) {
        println!("  {} {}명", str_of(x, &["id"]), int_of(x, &["takers"]));
    }
    let clique = strs(j, &["bound", "clique"]);
    if !clique.is_empty() {
        println!("둘씩 모두 함께 보는 학생이 있는 과목 {}개: {}", clique.len(), clique.join(", "));
    }
    for m in strs(j, &["bound", "messages"]) {
        println!("  {m}");
    }
}

fn print_exam_result(r: &Value) {
    let mut day = "";
    let mut line = String::new();
    for g in list(r, &["grid"]) {
        let d = str_of(g, &["day"]);
        if d != day {
            if !line.is_empty() {
                println!("{line}");
            }
            day = d;
            line = format!("{d}:");
        }
        let exams: Vec<String> = list(g, &["exams"])
            .iter()
            .map(|x| format!("{} {}명", str_of(x, &["exam"]), int_of(x, &["takers"])))
            .collect();
        let cell = if exams.is_empty() { String::from("-") } else { exams.join(", ") };
        line.push_str(&format!(" [{}교시] {cell}", int_of(g, &["period"])));
    }
    if !line.is_empty() {
        println!("{line}");
    }
    let heavy = int_of(r, &["report", "heavy_days"]);
    if heavy > 0 {
        println!("하루 편한 수를 넘는 날 {heavy}개 (넘는 시험 {}개)", int_of(r, &["report", "cost"]));
    }
    for m in strs(r, &["report", "messages"]) {
        println!("[지키지 못한 조건] {m}");
    }
}

fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let args: Vec<String> = cli::args().skip(1).collect();
    if args.is_empty() {
        cli::stdin_or_usage(USAGE);
        cli::usage_error("give a command: import, bound, solve, check, whatif, xlsx, wcnf or exam-...");
    }
    if args[0] != "--" && args[0] != "-" {
        cli::reject_option(&args[0]);
    }
    let as_json = args.iter().take_while(|a| *a != "--").any(|a| a == "--json");
    match run(&args) {
        Ok(code) => code,
        Err(Fail::Input(input, e)) => {
            if as_json {
                let line = match input.as_slice() {
                    [one] => cli::json_line(one, false, &[], "{}"),
                    many => cli::json_line_all(many, false, &[], "{}"),
                };
                println!("{},\"error\":{}}}", &line[..line.len() - 1], cli::json_str(&e));
            } else {
                eprintln!("{}: {e}", cli::tool());
            }
            ExitCode::from(1)
        }
        Err(Fail::Usage(e)) => cli::usage_error(e),
    }
}
