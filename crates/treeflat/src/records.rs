//! Where the rows are, and what the answer says about itself: the record
//! list of the usual API shapes (공공데이터포털 data.go.kr, 서울 열린데이터광장,
//! odcloud), header fields and API errors explained in Korean.
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::cmp::Reverse;

use crate::data::{
    Outside, around_records, code_and_message, data_beside, data_values, holds_data, one_record, plain, record_name,
    value, well,
};
use crate::findings::{Check, Sink};
use crate::node::{Node, Path, Seg};
use crate::xml::is_ws;

/// The header fields of a data.go.kr-style answer, as written. Found
/// outside the record list: `response.header` and `response.body` in
/// data.go.kr answers, `list_total_count` and `RESULT.CODE`/`MESSAGE` in
/// Seoul ones, `totalCount`, `page` and `perPage` in odcloud ones. They may
/// have other names too (`total_count`, `currentPage`, `headerCd`, `err`);
/// in an answer without data the result code and its message may be a `code`
/// or `status` and a `message`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Header {
    pub result_code: Option<String>,
    pub result_msg: Option<String>,
    pub total_count: Option<String>,
    pub page_no: Option<String>,
    pub num_of_rows: Option<String>,
}

impl Header {
    /// `totalCount` as a number (digits only, white space around allowed).
    pub fn total(&self) -> Option<u64> {
        let t = trim_ws(self.total_count.as_deref()?);
        if t.is_empty() || !t.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        Some(t.parse().unwrap_or(u64::MAX))
    }

    pub fn is_empty(&self) -> bool {
        *self == Header::default()
    }
}

/// An API that answered with an error instead of data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApiError {
    /// The code as the API wrote it: `30`, `INFO-100`, or the error name
    /// when there is no code (`SERVICE_KEY_IS_NOT_REGISTERED_ERROR`).
    pub code: String,
    /// The API's own words (`returnAuthMsg`, `errMsg`, `resultMsg`).
    pub message: String,
    /// What it means and what to do, in Korean.
    pub explain: &'static str,
}

/// data.go.kr's common error codes (공공데이터포털 OpenAPI 에러 코드): the providers' table and
/// the gateway's (selectErrCodePopupView.do, 2026-12-18), which adds 23, 29, two more names
/// for 20 and SERVICETIMEOUT_ERROR for 05.
const DATA_GO_KR: &[(u32, &str, &str)] = &[
    (
        1,
        "APPLICATION_ERROR",
        "서버에서 예상하지 못한 오류가 났어요. 잠시 뒤 다시 요청하고, 계속되면 공공데이터 활용지원센터나 제공기관에 문의해 주세요",
    ),
    (2, "DB_ERROR", "제공기관 데이터베이스 오류예요. 잠시 뒤 다시 요청해 주세요"),
    (3, "NODATA_ERROR", "조건에 맞는 데이터가 없어요"),
    (
        4,
        "HTTP_ERROR",
        "받지 않는 방식의 요청이거나, 제공기관의 응답을 처리하지 못했어요(HTTP 오류). 요청 방식(GET·POST)과 요청 주소를 확인하고, 맞으면 잠시 뒤 다시 요청해 주세요",
    ),
    (5, "SERVICETIME_OUT", "제공기관 서버가 제때 응답하지 않았어요. 잠시 뒤 다시 요청해 주세요"),
    (5, "SERVICETIMEOUT_ERROR", "제공기관 서버가 제때 응답하지 않았어요. 잠시 뒤 다시 요청해 주세요"),
    (
        10,
        "INVALID_REQUEST_PARAMETER_ERROR",
        "요청 변수 값이 잘못됐어요. 날짜 형식(YYYYMMDD 등), 코드 값, numOfRows·pageNo 값을 활용 가이드와 맞춰 주세요",
    ),
    (
        11,
        "NO_MANDATORY_REQUEST_PARAMETERS_ERROR",
        "꼭 넣어야 하는 요청 변수가 빠졌어요. 활용 가이드의 필수 항목을 확인해 주세요",
    ),
    (12, "NO_OPENAPI_SERVICE_ERROR", "요청한 오픈API 서비스가 없거나 폐기됐어요. 요청 주소를 확인해 주세요"),
    (
        20,
        "SERVICE_ACCESS_DENIED_ERROR",
        "서비스 접근이 거부됐어요. 요청 주소에 인증키(serviceKey)를 넣었는지, 이 API의 활용 신청이 승인됐는지 확인해 주세요",
    ),
    (
        20,
        "SERVICE_KEY_IS_NULL",
        "요청에 인증키가 없어요. 요청 주소에 공공데이터포털에서 받은 인증키(serviceKey)를 넣어 주세요",
    ),
    (20, "PERMISSION_DENIED", "접근 권한 확인에서 거부됐어요. 이 API의 활용 신청과 승인 상태를 확인해 주세요"),
    (
        21,
        "TEMPORARILY_DISABLE_THE_SERVICEKEY_ERROR",
        "인증키가 일시적으로 사용 중지됐어요. 공공데이터포털 마이페이지에서 상태를 확인해 주세요",
    ),
    (
        22,
        "LIMITED_NUMBER_OF_SERVICE_REQUESTS_EXCEEDS_ERROR",
        "하루 요청 한도(트래픽)를 넘었어요. 내일 다시 요청하거나 활용 신청에서 트래픽 늘리기를 신청해 주세요",
    ),
    (
        23,
        "LIMITED_NUMBER_OF_SERVICE_REQUESTS_PER_SECOND_EXCEEDS_ERROR",
        "1초에 보낼 수 있는 요청 수를 넘었어요. 잠시 뒤 요청 사이에 간격을 두고 다시 받아 주세요",
    ),
    (
        29,
        "BLACKLIST_IP_ACCESS_ERROR",
        "차단된 IP에서 요청했어요. 요청한 컴퓨터(서버)의 IP를 확인하고, 차단을 풀어야 하면 공공데이터 활용지원센터에 문의해 주세요",
    ),
    (
        30,
        "SERVICE_KEY_IS_NOT_REGISTERED_ERROR",
        "등록되지 않은 인증키예요. 키를 빠짐없이 복사했는지, 인코딩 키와 디코딩 키를 바꿔 넣지 않았는지, 승인 뒤 1~2시간이 지났는지 확인해 주세요",
    ),
    (
        31,
        "DEADLINE_HAS_EXPIRED_ERROR",
        "활용 기간이 끝난 인증키예요. 공공데이터포털에서 활용 기간 연장을 신청해 주세요",
    ),
    (32, "UNREGISTERED_IP_ERROR", "등록되지 않은 IP에서 요청했어요. 활용 신청에 등록한 IP를 확인해 주세요"),
    (33, "UNSIGNED_CALL_ERROR", "서명되지 않은 호출이에요. 요청 방식을 활용 가이드와 맞춰 주세요"),
    (99, "UNKNOWN_ERROR", "알 수 없는 오류예요. 잠시 뒤 다시 요청하고, 계속되면 제공기관에 문의해 주세요"),
];

/// Codes of 서울 열린데이터광장, and of NEIS and 열린국회정보 (NEIS's message list,
/// selectOpenApiMeta.do, 2026-12-22), where they differ from other `ERROR-` ones.
const PORTALS: &[(&str, &str)] = &[
    ("INFO-100", "인증키가 유효하지 않아요. 서울 열린데이터광장에서 발급한 인증키를 확인해 주세요"),
    ("INFO-300", "관리자가 이 인증키의 사용을 제한했어요"),
    ("ERROR-290", "인증키가 유효하지 않아요. API를 제공하는 포털에서 발급받은 인증키를 빠짐없이 넣었는지 확인해 주세요"),
    ("ERROR-337", "하루 요청 한도를 넘었어요. 오늘은 더 요청할 수 없으니 내일 다시 요청해 주세요"),
];

const OTHER: &str = "API가 데이터 대신 오류를 돌려줬어요. 아래 메시지와 활용 가이드의 오류 코드를 확인해 주세요";

/// What an error code or name means: data.go.kr's table, then Seoul's and NEIS's.
pub fn explain(code: &str, message: &str) -> &'static str {
    explain_as(code, message, true)
}

/// [`explain`]; `numbers`: a number is data.go.kr's, not another API's own.
fn explain_as(code: &str, message: &str, numbers: bool) -> &'static str {
    let c = trim_ws(code);
    // A name is the same name with spaces: "SERVICE KEY IS NOT REGISTERED ERROR."
    let message = message.replace(' ', "_");
    let number: Option<u32> = c.parse().ok().filter(|_| numbers && c.bytes().all(|b| b.is_ascii_digit()));
    if let Some(n) = number {
        // Code 20 comes with three names; prefer the one the answer carries.
        let mut same = DATA_GO_KR.iter().filter(|e| e.0 == n).peekable();
        if let Some(first) = same.peek().copied() {
            return same.find(|e| message.contains(e.1)).unwrap_or(first).2;
        }
    }
    for (_, name, why) in DATA_GO_KR {
        if c.contains(name) || message.contains(name) {
            return why;
        }
    }
    if let Some(e) = PORTALS.iter().find(|e| e.0 == c) {
        return e.1;
    }
    if c.starts_with("ERROR-3") {
        return "요청 주소의 값(서비스 이름, 시작·끝 위치, 파일 형식 등)이 잘못됐어요. 아래 메시지를 확인해 주세요";
    }
    if c.starts_with("ERROR-") {
        return "제공기관 서버 오류예요. 잠시 뒤 다시 요청해 주세요";
    }
    OTHER
}

/// `s` without the white space XML and JSON know (space, tab, CR, LF).
pub(crate) fn trim_ws(s: &str) -> &str {
    s.trim_matches(|c| matches!(c, ' ' | '\t' | '\n' | '\r'))
}

/// Is `code` the "no data" code (`03`, `INFO-200`)?
fn code_no_data(code: &str, numbers: bool) -> bool {
    let c = trim_ws(code);
    c == "INFO-200"
        || (numbers && !c.is_empty() && c.bytes().all(|b| b.is_ascii_digit()) && c.trim_start_matches('0') == "3")
}

/// Does a message say that there is no data (`조회된 데이타가 없습니다`,
/// `결과가 존재하지 않습니다`, `NODATA_ERROR`)?
fn says_no_data(message: &str) -> bool {
    let up = message.to_ascii_uppercase();
    let letter = |c: char| c.is_ascii_alphabetic();
    let no = |before: &str| before.trim_end_matches([' ', '_']).strip_suffix("NO").is_some_and(|b| !b.ends_with(letter));
    if up.match_indices("DATA").any(|(i, w)| no(&up[..i]) && !up[i + w.len()..].starts_with(letter)) {
        return true;
    }
    let m: String = message.chars().filter(|c| !matches!(c, ' ' | '\t' | '\n' | '\r')).collect();
    let none = |rest: &str| {
        let rest = ["가", "이", "는", "은"].iter().find_map(|p| rest.strip_prefix(p)).unwrap_or(rest);
        rest.starts_with("없") || rest.starts_with("존재하지않")
    };
    let nouns = ["데이터", "데이타", "자료", "결과"];
    nouns.iter().any(|noun| m.match_indices(noun).any(|(i, _)| none(&m[i + noun.len()..])))
}

/// The data.go.kr error names that may come as the whole answer, in plain
/// text, when the gateway refuses a request.
pub(crate) fn error_in_text(text: &str) -> Option<ApiError> {
    let t = text.trim();
    for (n, name, why) in DATA_GO_KR {
        if t.contains(name) {
            return Some(ApiError { code: format!("{n:02}"), message: short(t), explain: why });
        }
    }
    if t.len() < 200 && (t.contains("Unauthorized") || t.contains("Forbidden")) {
        return Some(ApiError {
            code: String::from(if t.contains("Unauthorized") { "Unauthorized" } else { "Forbidden" }),
            message: short(t),
            explain: "인증키가 맞지 않거나 이 API를 쓸 권한이 없어요. 인증키(인코딩·디코딩 키)와 활용 신청 상태를 확인해 주세요",
        });
    }
    None
}

fn short(t: &str) -> String {
    let mut s: String = t.chars().take(160).collect();
    if s.len() < t.len() {
        s.push('…');
    }
    s
}

/// How the record list was found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Shape {
    /// An array: each element is a record.
    List,
    /// One record.
    Single,
    /// One record that no list was expected for: the whole document or an
    /// object in it, which may be an error answer instead.
    Whole,
    /// The list is there but holds nothing (`"items": ""`, `<items/>`).
    Empty,
}

pub(crate) struct Located<'a> {
    pub path: Option<Path>,
    pub records: Vec<&'a Node>,
    pub candidates: Vec<(Path, usize)>,
    pub header: Header,
    pub api_error: Option<ApiError>,
}

pub(crate) fn locate<'a>(root: &'a Node, want: Option<&Path>, sink: &mut Sink) -> Located<'a> {
    let mut lists = Vec::new();
    match root {
        Node::Arr(items) => lists.push(List::new(items, Path::root(), true)),
        _ => lists_in(root, &mut Path::root(), true, &mut lists),
    }
    let candidates: Vec<(Path, usize)> = lists.iter().map(|l| (l.path.clone(), l.len)).collect();
    let mut found =
        Located { path: None, records: Vec::new(), candidates: Vec::new(), header: Header::default(), api_error: None };

    // The data.go.kr gateway's own error answer.
    if let Some(gw) = root.get("OpenAPI_ServiceResponse") {
        let h = gw.get("cmmMsgHeader").unwrap_or(gw);
        let text = |k: &str| h.get(k).and_then(Node::scalar_text).map(|s| trim_ws(s).to_string());
        let (err, auth, reason) = (text("errMsg"), text("returnAuthMsg"), text("returnReasonCode"));
        let code = reason.clone().or_else(|| auth.clone()).unwrap_or_else(|| String::from("?"));
        let message = match (&auth, &err) {
            (Some(a), Some(e)) => format!("{a} ({e})"),
            (Some(a), None) => a.clone(),
            (None, Some(e)) => e.clone(),
            (None, None) => String::new(),
        };
        found.header.result_code = reason;
        found.header.result_msg = auth.or(err);
        let explain = explain(&code, &message);
        found.api_error = Some(ApiError { code, message, explain });
        found.candidates = candidates;
        return found;
    }

    let (mut path, shape) = match want {
        Some(p) => match p.find(root) {
            Some(Node::Obj(_)) if p.is_root() => (Some(p.clone()), Shape::Whole),
            Some(n) => (Some(p.clone()), shape_of(n)),
            None => {
                let list: Vec<String> = candidates.iter().take(5).map(|(p, n)| format!("{p} ({n}개)")).collect();
                let hint = if list.is_empty() {
                    String::from("배열이 없어요")
                } else {
                    format!("찾은 목록: {}", list.join(", "))
                };
                sink.add(Check::PathNotFound, 0, format!("문서에 이 경로가 없어요: {p}. {hint}"));
                (None, Shape::Empty)
            }
        },
        None => auto(root, &lists),
    };
    let node = path.as_ref().and_then(|p| p.find(root));
    match (shape, node) {
        (Shape::List, Some(Node::Arr(items))) => found.records = items.iter().collect(),
        (Shape::Single | Shape::Whole, Some(n)) => found.records.push(n),
        _ => {}
    }

    let data = holds_data(root);
    let mut said = header(root, node);
    if said.header.result_code.is_none() {
        // The record may be the answer about an error.
        if let (Shape::Whole, Some(n)) = (shape, node) {
            said.take_result(header(n, None));
        }
    }
    if said.header.result_code.is_none() && !data {
        if let Some((code, message)) = result_without_header(root) {
            said.header.result_code = Some(code.to_string());
            said.header.result_msg = Some(message.to_string());
        }
    }
    found.header = said.header;
    let code = found.header.result_code.as_deref();
    let message = found.header.result_msg.as_deref().unwrap_or_default();
    let bad = code.filter(|c| !well(c));
    // Beside a list the words may be about a part of it.
    let none = shape == Shape::Whole || found.records.is_empty();
    let no_data = bad.filter(|c| code_no_data(c, said.numbers) || (none && says_no_data(message)));
    if let Some(c) = bad.filter(|_| no_data.is_none()) {
        let explain = explain_as(c, message, said.numbers);
        found.api_error = Some(ApiError { code: trim_ws(c).to_string(), explain, message: message.to_string() });
    }
    // An answer that says nothing but how it went is no record, nor is one that says there is none.
    let nothing = if data { want.is_none() && no_data.is_some() } else { code.is_some() };
    if shape == Shape::Whole && nothing {
        found.records.clear();
        path = None;
    }
    if want.is_none() && matches!(shape, Shape::Single | Shape::Whole) {
        if let (Some(p), Some(Node::Obj(_))) = (path.as_ref().filter(|p| known_list(p)), node) {
            sink.add(
                Check::SingleRecordObject,
                0,
                format!("결과가 1건이라 목록({p}) 대신 객체 하나로 왔어요: 1행으로 읽었어요"),
            );
        }
    }
    if found.api_error.is_none() && found.records.is_empty() && !sink.has(Check::PathNotFound) {
        let why = match (no_data, found.header.total()) {
            (Some(c), _) if code_no_data(c, said.numbers) => format!("(결과 코드 {})", trim_ws(c)),
            (Some(c), _) => format!("(결과 코드 {}: {})", trim_ws(c), short(trim_ws(message))),
            (_, Some(t)) => format!("(totalCount {t})"),
            _ => String::new(),
        };
        sink.add(Check::NoData, 0, format!("결과가 0건이에요{why}"));
    }
    // The values of an answer that is an error and nothing else are in the finding about it.
    if want.is_none() && (found.api_error.is_none() || !found.records.is_empty()) {
        let left = Outside::of(root, path.as_ref());
        if left.count > 0 {
            sink.add(Check::OutsideList, 0, outside_message(path.as_ref(), &left));
        }
    }
    found.path = path;
    found.candidates = candidates;
    found
}

fn outside_message(path: Option<&Path>, left: &Outside) -> String {
    let place = match path {
        Some(p) => format!("목록({p}) 밖의 값은 표에 없어요"),
        None => String::from("목록이 비어 있고, 그 밖의 값은 표에 없어요"),
    };
    let more = left.count - left.names.len();
    let more = if more > 0 { format!(" 외 {more}개") } else { String::new() };
    format!("{place}: {}{more}. 함께 담으려면 목록 위치를 문서 전체($)로 바꿔 주세요", left.names.join(", "))
}

/// Was this list found by its known place (`items.item`, Seoul `row`)?
fn known_list(p: &Path) -> bool {
    matches!(p.last_key(), Some("item" | "row" | "items"))
}

fn shape_of(n: &Node) -> Shape {
    match n {
        Node::Arr(_) => Shape::List,
        Node::Null => Shape::Empty,
        Node::Str(s) if is_ws(s) => Shape::Empty,
        _ => Shape::Single,
    }
}

/// The record list of an answer of a known shape, else what [`search`] finds.
fn auto(root: &Node, lists: &[List]) -> (Option<Path>, Shape) {
    // data.go.kr: {response: {header, body: {items: {item: [...]}, totalCount, ...}}}
    let (base, bp) = match root.get("response") {
        Some(r @ Node::Obj(_)) => (r, Path::root().key("response")),
        _ => (root, Path::root()),
    };
    if let Some(body) = base.get("body") {
        let bodyp = bp.key("body");
        if let Some(items) = body.get("items") {
            return items_rule(items, bodyp.key("items"));
        }
        // Some services put the item list straight in the body.
        if let Some(item) = body.get("item") {
            return item_rule(item, bodyp.key("item"));
        }
        return search(body, bodyp, lists);
    }
    if base.get("header").is_some() && !data_beside(base, "header") {
        // An error or an empty answer.
        return (None, Shape::Empty);
    }
    // Seoul: {ServiceName: {list_total_count, RESULT: {CODE, MESSAGE}, row: [...]}}
    if let Node::Obj(_) = root {
        let e = root.entries();
        if e.len() == 1 {
            let (k, v) = e[0];
            if v.get("row").is_some() || v.get("RESULT").is_some() || v.get("list_total_count").is_some() {
                return match v.get("row") {
                    Some(row) => item_rule(row, Path::root().key(k).key("row")),
                    None => (None, Shape::Empty),
                };
            }
            if let Some(parts) = head_and_row(root) {
                return match parts.iter().enumerate().find_map(|(i, p)| Some((i, p.get("row")?))) {
                    Some((i, row)) => {
                        let mut p = Path::root().key(k);
                        p.0.push(Seg::Index(i));
                        item_rule(row, p.key("row"))
                    }
                    None => (None, Shape::Empty),
                };
            }
        }
        if root.get("RESULT").is_some() && !data_beside(root, "RESULT") {
            return (None, Shape::Empty);
        }
        // odcloud: {currentCount, data: [...], matchCount, page, perPage, totalCount}
        if let Some(Node::Arr(_)) = root.get("data") {
            if ["totalCount", "currentCount", "matchCount", "perPage"].iter().any(|k| root.get(k).is_some()) {
                return (Some(Path::root().key("data")), Shape::List);
            }
        }
    }
    match search(root, Path::root(), lists) {
        // Nothing but counts and a result: still something to show.
        (None, _) if lists.is_empty() => (Some(Path::root()), Shape::Whole),
        found => found,
    }
}

/// The parts of a JSON answer of NEIS, 경기데이터드림 or 열린국회정보:
/// `{ServiceName: [{head: [{list_total_count}, {RESULT}]}, {row: [...]}]}`.
/// (Their XML answers have Seoul's shape.)
fn head_and_row(root: &Node) -> Option<&[Node]> {
    let [(_, Node::Arr(parts))] = root.entries()[..] else { return None };
    let known = |p: &Node| matches!(p.entries()[..], [("head" | "row", Node::Arr(_))]);
    (!parts.is_empty() && parts.iter().all(known)).then_some(parts)
}

/// The records of `n` at `at`, whose shape is not known: `n` itself when it
/// is an array, else the list most likely to be the records, else one record.
fn search(n: &Node, at: Path, lists: &[List]) -> (Option<Path>, Shape) {
    if let Node::Arr(_) = n {
        return (Some(at), Shape::List);
    }
    let below = || lists.iter().filter(|l| l.path.0.starts_with(&at.0));
    // Reversed, because the last of equals wins.
    let best = below().rev().filter(|l| l.len > 0 && (l.objects + l.arrays) * 2 >= l.len);
    let best = best.max_by_key(|l| (l.likely, l.objects * 2 >= l.len, l.len, Reverse(l.path.0.len())));
    // `"records": []` beside a list of something else: an answer without results.
    if !best.is_some_and(|l| l.likely) && below().any(|l| l.no_results) {
        return (None, Shape::Empty);
    }
    if let Some(l) = best {
        return (Some(l.path.clone()), Shape::List);
    }
    match one_record(n, at) {
        Some((p, Node::Arr(_))) => (Some(p), Shape::List),
        Some((p, _)) => (Some(p), Shape::Whole),
        None => (None, Shape::Empty),
    }
}

fn items_rule(items: &Node, p: Path) -> (Option<Path>, Shape) {
    match items {
        Node::Arr(_) => (Some(p), Shape::List),
        Node::Obj(pairs) if pairs.is_empty() => (None, Shape::Empty),
        Node::Obj(_) => {
            if let Some(item) = items.get("item") {
                return item_rule(item, p.key("item"));
            }
            let e = items.entries();
            if e.len() == 1 && !e[0].0.starts_with('@') {
                return item_rule(e[0].1, p.key(e[0].0));
            }
            (Some(p), Shape::Single)
        }
        Node::Null => (None, Shape::Empty),
        Node::Str(s) if is_ws(s) => (None, Shape::Empty),
        _ => (Some(p), Shape::Single),
    }
}

fn item_rule(item: &Node, p: Path) -> (Option<Path>, Shape) {
    match item {
        Node::Arr(_) => (Some(p), Shape::List),
        Node::Null => (None, Shape::Empty),
        Node::Str(s) if is_ws(s) => (None, Shape::Empty),
        _ => (Some(p), Shape::Single),
    }
}

/// An array reached through object keys only (not inside another array).
struct List {
    path: Path,
    len: usize,
    /// How many of its elements are objects, and how many are arrays.
    objects: usize,
    arrays: usize,
    /// Its path is one records are likely to have: a record name at the
    /// end, names found around records on the way.
    likely: bool,
    /// It is empty, likely to be the records, and has no data beside it.
    no_results: bool,
}

impl List {
    fn new(items: &[Node], path: Path, likely: bool) -> List {
        List {
            path,
            len: items.len(),
            objects: items.iter().filter(|i| matches!(i, Node::Obj(_))).count(),
            arrays: items.iter().filter(|i| matches!(i, Node::Arr(_))).count(),
            likely,
            no_results: false,
        }
    }
}

/// Adds the arrays in the object `n` at `at` to `out`, in document order.
/// `around`: every key on the way to it is a name found around records.
fn lists_in(n: &Node, at: &mut Path, around: bool, out: &mut Vec<List>) {
    let e = n.entries();
    // The root's only key may have any name.
    let only = at.is_root() && e.len() == 1;
    let mut empty = Vec::new();
    for (k, v) in e {
        at.0.push(Seg::Key(k.to_string()));
        match v {
            Node::Arr(items) => {
                let likely = only || (around && record_name(k));
                if likely && items.is_empty() {
                    empty.push(out.len());
                }
                out.push(List::new(items, at.clone(), likely));
            }
            Node::Obj(_) => lists_in(v, at, only || (around && around_records(k)), out),
            _ => {}
        }
        at.0.pop();
    }
    if !empty.is_empty() && !data_values(n) {
        for i in empty {
            out[i].no_results = true;
        }
    }
}

/// The objects in the `head` of [`head_and_row`].
fn heads(root: &Node) -> impl Iterator<Item = &Node> {
    let heads = head_and_row(root).unwrap_or_default().iter().filter_map(|p| p.get("head"));
    heads.filter_map(|h| if let Node::Arr(items) = h { Some(items) } else { None }).flatten()
}

/// What [`header`] reads.
#[derive(Default)]
struct Said {
    header: Header,
    /// The numbers of the result code are data.go.kr's: `30` is an
    /// unregistered key and `03` no data. Other APIs number their own.
    numbers: bool,
}

impl Said {
    fn take_result(&mut self, from: Said) {
        if from.header.result_code.is_some() {
            self.header.result_code = from.header.result_code;
            self.header.result_msg = from.header.result_msg;
            self.numbers = from.numbers;
        }
    }
}

/// Header fields, breadth first over objects outside `skip` (the records)
/// and outside arrays, but for the `head` of [`head_and_row`]; the first
/// found wins. Keys are compared without a namespace prefix.
fn header(root: &Node, skip: Option<&Node>) -> Said {
    let mut said = Said::default();
    let h = &mut said.header;
    let mut level: Vec<(&Node, Option<&str>, usize)> = alloc::vec![(root, None, 0)];
    level.extend(heads(root).map(|n| (n, None, 1)));
    while !level.is_empty() {
        let mut next = Vec::new();
        for (n, parent, depth) in level {
            if skip.is_some_and(|s| core::ptr::eq(s, n)) {
                continue;
            }
            let entries = n.entries();
            // An error code is one when it comes with its message.
            let has = |name: &str| entries.iter().any(|(k, v)| local(k) == name && value(v).is_some());
            let error = has("errorCode") && has("errorMessage");
            let err = has("err") && has("errMsg");
            for &(k, v) in &entries {
                let k = local(k);
                if let Node::Obj(_) = v {
                    next.push((v, Some(k), depth + 1));
                    continue;
                }
                let Some(t) = v.scalar_text() else { continue };
                let slot = match k {
                    "resultCode" | "headerCd" => &mut h.result_code,
                    "errorCode" if error => &mut h.result_code,
                    "err" if err => &mut h.result_code,
                    "resultMsg" | "resultMessage" | "headerMsg" => &mut h.result_msg,
                    "errorMessage" if error => &mut h.result_msg,
                    "errMsg" if err => &mut h.result_msg,
                    "CODE" if parent == Some("RESULT") => &mut h.result_code,
                    "MESSAGE" | "MSG" if parent == Some("RESULT") => &mut h.result_msg,
                    "page" if depth == 0 => &mut h.page_no,
                    "perPage" if depth == 0 => &mut h.num_of_rows,
                    _ => match plain(k).as_str() {
                        "totalcount" | "listtotalcount" | "totcount" | "totalcnt" | "totcnt" => &mut h.total_count,
                        "pageno" | "pagenum" | "pageindex" | "currentpage" => &mut h.page_no,
                        "numofrows" | "pagesize" | "countperpage" => &mut h.num_of_rows,
                        _ => continue,
                    },
                };
                if slot.is_none() {
                    *slot = Some(t.to_string());
                    if matches!(k, "resultCode" | "CODE") {
                        said.numbers = parent != Some("msgHeader");
                    }
                }
            }
        }
        level = next;
    }
    said
}

/// A key without its namespace prefix (`ns2:resultCode`).
fn local(k: &str) -> &str {
    k.rsplit(':').next().unwrap_or(k)
}

/// The first `code` or `status` with a message, breadth first: the answer
/// of an API that holds no data and has no header fields.
fn result_without_header(root: &Node) -> Option<(&str, &str)> {
    let mut objects: Vec<&Node> = alloc::vec![root];
    objects.extend(heads(root));
    let mut i = 0;
    while let Some(&n) = objects.get(i) {
        if let Some(found) = code_and_message(n) {
            return Some(found);
        }
        objects.extend(n.entries().into_iter().map(|e| e.1).filter(|v| matches!(v, Node::Obj(_))));
        i += 1;
    }
    None
}
