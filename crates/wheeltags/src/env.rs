//! Environments and the ordered list of tags pip accepts in them.
//!
//! Two kinds:
//!
//! - [`Environment`]: pip running *on* a machine (`pip install` with no
//!   target options). Its list is what `packaging.tags` computes there:
//!   `cpython_tags` (or `generic_tags`) and `compatible_tags` over the
//!   machine's platform list.
//! - [`PipTarget`]: `pip download/install --platform … --python-version …
//!   --implementation … --abi …`, which `pip._internal.utils.
//!   compatibility_tags.get_supported` turns into a list. pip takes most
//!   `--platform` values literally (only `macosx_*`, `ios_*`, `android_*`,
//!   `manylinux2014_*` and `manylinux2010_*` are widened), so this list is
//!   usually much shorter than the machine's.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use core::fmt;

use crate::platform::{self, Libc};
use crate::pystr;
use crate::tag::Tag;

/// `"".join(map(str, version[:2]))`.
pub fn nodot(version: &[u32]) -> String {
    version.iter().take(2).map(|v| v.to_string()).collect()
}

/// `_cpython_abis`: the ABIs of a CPython build, most specific first.
/// `ucs4` matters before 3.3 only, `pymalloc` before 3.8 only.
pub fn cpython_abis(
    version: &[u32],
    debug: bool,
    free_threaded: bool,
    pymalloc: bool,
    ucs4: bool,
) -> Vec<String> {
    let v = (
        version.first().copied().unwrap_or(0),
        version.get(1).copied().unwrap_or(0),
    );
    let nd = nodot(version);
    let threading = if v >= (3, 13) && free_threaded {
        "t"
    } else {
        ""
    };
    let d = if debug { "d" } else { "" };
    let mut m = "";
    let mut u = "";
    let mut abis = Vec::new();
    if v < (3, 8) {
        if pymalloc {
            m = "m";
        }
        if v < (3, 3) && ucs4 {
            u = "u";
        }
    } else if debug {
        abis.push(format!("cp{nd}{threading}"));
    }
    abis.insert(0, format!("cp{nd}{threading}{d}{m}{u}"));
    abis
}

/// `_is_threaded_cpython`: the first ABI is `cp<digits><flags>` with a `t`
/// among the flags (before any line feed).
pub(crate) fn is_threaded(abis: &[String]) -> bool {
    let Some(first) = abis.first() else {
        return false;
    };
    let Some(rest) = first.strip_prefix("cp") else {
        return false;
    };
    let digits: usize = rest
        .chars()
        .take_while(|&c| pystr::is_decimal(c))
        .map(char::len_utf8)
        .sum();
    if digits == 0 {
        return false;
    }
    rest[digits..]
        .split('\n')
        .next()
        .unwrap_or("")
        .contains('t')
}

fn ge_3_2(version: &[u32]) -> bool {
    version.len() > 1 && (version[0], version[1]) >= (3, 2)
}

/// `packaging.tags.cpython_tags(version, abis, platforms)`.
pub fn cpython_tags(version: &[u32], abis: &[String], platforms: &[String]) -> Vec<Tag> {
    let interpreter = format!("cp{}", nodot(version));
    let mut abis: Vec<String> = abis.to_vec();
    let threading = is_threaded(&abis);
    let explicit: &[&str] = if threading {
        &["abi3", "abi3t", "none"]
    } else {
        &["abi3", "none"]
    };
    for e in explicit {
        if let Some(i) = abis.iter().position(|a| a == e) {
            abis.remove(i);
        }
    }
    let mut out = Vec::new();
    for abi in &abis {
        for p in platforms {
            out.push(Tag::new(&interpreter, abi, p));
        }
    }
    let use_abi3 = ge_3_2(version) && !threading;
    let use_abi3t = ge_3_2(version) && threading;
    if use_abi3 {
        out.extend(platforms.iter().map(|p| Tag::new(&interpreter, "abi3", p)));
    }
    if use_abi3t {
        out.extend(platforms.iter().map(|p| Tag::new(&interpreter, "abi3t", p)));
    }
    out.extend(platforms.iter().map(|p| Tag::new(&interpreter, "none", p)));
    if use_abi3 || use_abi3t {
        let mut minor = version[1] as i64 - 1;
        while minor > 1 {
            let older = format!("cp{}", nodot(&[version[0], minor as u32]));
            for p in platforms {
                if use_abi3 {
                    out.push(Tag::new(&older, "abi3", p));
                }
                if use_abi3t {
                    out.push(Tag::new(&older, "abi3t", p));
                }
            }
            minor -= 1;
        }
    }
    out
}

/// `packaging.tags.generic_tags(interpreter, abis, platforms)`.
pub fn generic_tags(interpreter: &str, abis: &[String], platforms: &[String]) -> Vec<Tag> {
    let mut abis: Vec<String> = abis.to_vec();
    if !abis.iter().any(|a| a == "none") {
        abis.push(String::from("none"));
    }
    let mut out = Vec::new();
    for abi in &abis {
        for p in platforms {
            out.push(Tag::new(interpreter, abi, p));
        }
    }
    out
}

/// `_py_interpreter_range`: `py3X`, `py3`, then `py3(X-1)` … `py30`.
pub fn py_interpreter_range(version: &[u32]) -> Vec<String> {
    let mut out = Vec::new();
    if version.len() > 1 {
        out.push(format!("py{}", nodot(version)));
    }
    out.push(format!("py{}", version[0]));
    if version.len() > 1 {
        for minor in (0..version[1]).rev() {
            out.push(format!("py{}", nodot(&[version[0], minor])));
        }
    }
    out
}

/// `packaging.tags.compatible_tags(version, interpreter, platforms)`.
pub fn compatible_tags(
    version: &[u32],
    interpreter: Option<&str>,
    platforms: &[String],
) -> Vec<Tag> {
    let range = py_interpreter_range(version);
    let mut out = Vec::new();
    for v in &range {
        for p in platforms {
            out.push(Tag::new(v, "none", p));
        }
    }
    if let Some(i) = interpreter {
        out.push(Tag::new(i, "none", "any"));
    }
    for v in &range {
        out.push(Tag::new(v, "none", "any"));
    }
    out
}

/// What an error in an environment description is.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct EnvError(pub String);

impl fmt::Display for EnvError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A Python interpreter.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Python {
    /// Interpreter abbreviation: `cp` (CPython), `pp` (PyPy), or another
    /// implementation's name as `sys.implementation.name` gives it (`graalpy`).
    pub implementation: String,
    /// `(major, minor)`.
    pub version: (u32, u32),
    /// A debug build (`d` ABI flag).
    pub debug: bool,
    /// A free-threaded build (`t` ABI flag, 3.13 and later).
    pub free_threaded: bool,
}

/// Map an implementation name to its tag abbreviation
/// (`packaging.tags.INTERPRETER_SHORT_NAMES`).
pub fn implementation_code(name: &str) -> String {
    let lowered = name.to_ascii_lowercase();
    match lowered.as_str() {
        "cpython" | "cp" => String::from("cp"),
        "pypy" | "pp" => String::from("pp"),
        "python" | "py" => String::from("py"),
        "ironpython" | "ip" => String::from("ip"),
        "jython" | "jy" => String::from("jy"),
        _ => lowered,
    }
}

impl Python {
    /// Parse `3.12`, `3.13t` (free-threaded), `3.12d` (debug), `3.13td`,
    /// optionally with a patch number (`3.12.4`), for implementation `implementation`.
    pub fn parse(spec: &str, implementation: &str) -> Result<Python, EnvError> {
        let bad = || {
            EnvError(format!(
                "Python version '{spec}' is not MAJOR.MINOR with optional t (free-threaded) and d (debug), e.g. 3.12, 3.13t"
            ))
        };
        let body = spec.trim_end_matches(['t', 'd']);
        let flags = &spec[body.len()..];
        let free_threaded = flags.contains('t');
        let debug = flags.contains('d');
        if flags.len() > 2 || (flags.len() == 2 && flags != "td") {
            return Err(bad());
        }
        let nums: Vec<&str> = body.split('.').collect();
        if nums.len() < 2
            || nums.len() > 3
            || nums
                .iter()
                .any(|n| n.is_empty() || !n.bytes().all(|b| b.is_ascii_digit()))
        {
            return Err(bad());
        }
        let major: u32 = nums[0].parse().map_err(|_| bad())?;
        let minor: u32 = nums[1].parse().ok().filter(|&m| m <= 99).ok_or_else(bad)?;
        if major > 9 {
            return Err(EnvError(format!(
                "Python version '{spec}': tags write the major version as one digit (cp312 is 3.12)"
            )));
        }
        let implementation = implementation_code(implementation);
        if free_threaded && (implementation != "cp" || (major, minor) < (3, 13)) {
            return Err(EnvError(format!(
                "Python version '{spec}': free-threaded (t) builds are CPython 3.13 and later"
            )));
        }
        Ok(Python {
            implementation,
            version: (major, minor),
            debug,
            free_threaded,
        })
    }

    /// The interpreter tag, e.g. `cp312`, `pp310`.
    pub fn interpreter(&self) -> String {
        format!(
            "{}{}",
            self.implementation,
            nodot(&[self.version.0, self.version.1])
        )
    }

    /// The ABIs this build loads when none are given: CPython's from its
    /// build flags; PyPy's `pypy<XY>_pp73` (PyPy 7.3); nothing for others
    /// (pass them explicitly, e.g. `graalpy242_311_native`).
    pub fn default_abis(&self, linux: bool) -> Vec<String> {
        let v = [self.version.0, self.version.1];
        match self.implementation.as_str() {
            "cp" => cpython_abis(&v, self.debug, self.free_threaded, true, linux),
            "pp" => vec![format!("pypy{}_pp73", nodot(&v))],
            _ => Vec::new(),
        }
    }
}

impl fmt::Display for Python {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self.implementation.as_str() {
            "cp" => "CPython",
            "pp" => "PyPy",
            other => other,
        };
        write!(f, "{name} {}.{}", self.version.0, self.version.1)?;
        if self.free_threaded {
            f.write_str(" free-threaded")?;
        }
        if self.debug {
            f.write_str(" debug")?;
        }
        Ok(())
    }
}

/// A machine, described by the newest platform tag it accepts.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Machine {
    /// Linux: the interpreter's architecture and C library.
    Linux {
        /// `x86_64`, `aarch64`, `i686`, `armv7l`, `armv8l`, …
        arch: String,
        /// glibc or musl version.
        libc: Libc,
    },
    /// macOS version and the interpreter's architecture.
    MacOs {
        /// `(major, minor)`.
        version: (u32, u32),
        /// `arm64`, `x86_64`, …
        arch: String,
    },
    /// iOS version and `sys.implementation._multiarch`.
    Ios {
        /// `(major, minor)`.
        version: (u32, u32),
        /// `arm64_iphoneos`, `arm64_iphonesimulator`, `x86_64_iphonesimulator`.
        multiarch: String,
    },
    /// Android API level and ABI.
    Android {
        /// API level.
        api: u32,
        /// `arm64_v8a`, `armeabi_v7a`, `x86_64`, `x86`.
        abi: String,
    },
    /// Any other machine: Windows (`win_amd64`, `win32`, `win_arm64`) and
    /// everything else accept exactly one platform tag.
    Other(String),
}

/// The largest numbers read from a machine tag. packaging would build a list
/// with one entry per version below the given one, so `macosx_4000000000_0_x86_64`
/// would never finish; past these limits a tag is taken literally instead.
pub const MAX_GLIBC_MAJOR: u32 = 9;
/// See [`MAX_GLIBC_MAJOR`]: largest minor version of glibc or musl, and largest Android API level.
pub const MAX_MINOR: u32 = 999;
/// See [`MAX_GLIBC_MAJOR`]: largest macOS or iOS version number.
pub const MAX_APPLE: u32 = 99;

fn num(s: &str, max: u32) -> Option<u32> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse().ok().filter(|&n| n <= max)
}

/// Split `<a>_<b>_<rest>` where `a` and `b` are numbers no larger than the limits.
fn two_nums(s: &str, max_a: u32, max_b: u32) -> Option<(u32, u32, &str)> {
    let (a, rest) = s.split_once('_')?;
    let (b, rest) = rest.split_once('_')?;
    if rest.is_empty() {
        return None;
    }
    Some((num(a, max_a)?, num(b, max_b)?, rest))
}

impl Machine {
    /// The machine whose newest platform tag is `tag`:
    /// `manylinux_2_28_x86_64` (glibc 2.28), `manylinux2014_aarch64`
    /// (glibc 2.17), `musllinux_1_2_x86_64` (musl 1.2), `linux_armv7l` (C
    /// library unknown), `macosx_14_0_arm64`, `ios_17_0_arm64_iphoneos`,
    /// `android_24_arm64_v8a`; anything else (`win_amd64`) is a machine that
    /// accepts exactly that tag.
    pub fn from_tag(tag: &str) -> Machine {
        if let Some(rest) = tag.strip_prefix("manylinux_") {
            if let Some((a, b, arch)) = two_nums(rest, MAX_GLIBC_MAJOR, MAX_MINOR) {
                return Machine::Linux {
                    arch: String::from(arch),
                    libc: Libc::Glibc(a, b),
                };
            }
        }
        for alias in ["manylinux1", "manylinux2010", "manylinux2014"] {
            if let Some(arch) = tag.strip_prefix(alias).and_then(|r| r.strip_prefix('_')) {
                if !arch.is_empty() {
                    let (a, b) = platform::legacy_glibc(alias).unwrap_or((2, 17));
                    return Machine::Linux {
                        arch: String::from(arch),
                        libc: Libc::Glibc(a, b),
                    };
                }
            }
        }
        if let Some(rest) = tag.strip_prefix("musllinux_") {
            if let Some((a, b, arch)) = two_nums(rest, MAX_GLIBC_MAJOR, MAX_MINOR) {
                return Machine::Linux {
                    arch: String::from(arch),
                    libc: Libc::Musl(a, b),
                };
            }
        }
        if let Some(arch) = tag.strip_prefix("linux_") {
            if !arch.is_empty() {
                return Machine::Linux {
                    arch: String::from(arch),
                    libc: Libc::Unknown,
                };
            }
        }
        if let Some(rest) = tag.strip_prefix("macosx_") {
            if let Some((a, b, arch)) = two_nums(rest, MAX_APPLE, MAX_APPLE) {
                return Machine::MacOs {
                    version: (a, b),
                    arch: String::from(arch),
                };
            }
        }
        if let Some(rest) = tag.strip_prefix("ios_") {
            if let Some((a, b, multiarch)) = two_nums(rest, MAX_APPLE, MAX_APPLE) {
                return Machine::Ios {
                    version: (a, b),
                    multiarch: String::from(multiarch),
                };
            }
        }
        if let Some(rest) = tag.strip_prefix("android_") {
            if let Some((api, abi)) = rest.split_once('_') {
                if let (Some(api), false) = (num(api, MAX_MINOR), abi.is_empty()) {
                    return Machine::Android {
                        api,
                        abi: String::from(abi),
                    };
                }
            }
        }
        Machine::Other(String::from(tag))
    }

    /// The platform tags accepted there, most preferred first.
    pub fn platforms(&self) -> Vec<String> {
        match self {
            Machine::Linux { arch, libc } => platform::linux_platforms(arch, *libc),
            Machine::MacOs { version, arch } => platform::mac_platforms(*version, arch),
            Machine::Ios { version, multiarch } => platform::ios_platforms(*version, multiarch),
            Machine::Android { api, abi } => platform::android_platforms(*api, abi),
            Machine::Other(tag) => vec![tag.clone()],
        }
    }

    /// Whether this is Linux (CPython before 3.3 defaults to a UCS-4 build there).
    pub fn is_linux(&self) -> bool {
        matches!(self, Machine::Linux { .. })
    }
}

impl fmt::Display for Machine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Machine::Linux {
                arch,
                libc: Libc::Glibc(a, b),
            } => write!(f, "Linux {arch}, glibc {a}.{b}"),
            Machine::Linux {
                arch,
                libc: Libc::Musl(a, b),
            } => write!(f, "Linux {arch}, musl {a}.{b}"),
            Machine::Linux {
                arch,
                libc: Libc::Unknown,
            } => write!(f, "Linux {arch}, C library unknown"),
            Machine::MacOs { version, arch } => {
                write!(f, "macOS {}.{} {arch}", version.0, version.1)
            }
            Machine::Ios { version, multiarch } => {
                write!(f, "iOS {}.{} {multiarch}", version.0, version.1)
            }
            Machine::Android { api, abi } => write!(f, "Android API {api} {abi}"),
            Machine::Other(tag) => match tag.as_str() {
                "win_amd64" => f.write_str("Windows x64"),
                "win32" => f.write_str("Windows x86 (32-bit)"),
                "win_arm64" => f.write_str("Windows ARM64"),
                _ => write!(f, "platform {tag}"),
            },
        }
    }
}

/// pip running on a machine: `pip install` without target options.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Environment {
    /// The interpreter.
    pub python: Python,
    /// ABIs to use instead of the interpreter's defaults.
    pub abis: Option<Vec<String>>,
    /// The machine.
    pub machine: Machine,
}

impl Environment {
    /// The ABIs in effect.
    pub fn abis(&self) -> Vec<String> {
        match &self.abis {
            Some(a) => a.clone(),
            None => self.python.default_abis(self.machine.is_linux()),
        }
    }

    /// Every tag pip accepts there, most preferred first (pip ranks a wheel by
    /// the first of these it matches).
    pub fn supported_tags(&self) -> Vec<Tag> {
        let platforms = self.machine.platforms();
        let v = [self.python.version.0, self.python.version.1];
        let interpreter = self.python.interpreter();
        let abis = self.abis();
        let mut out = if self.python.implementation == "cp" {
            cpython_tags(&v, &abis, &platforms)
        } else {
            generic_tags(&interpreter, &abis, &platforms)
        };
        out.extend(compatible_tags(&v, Some(&interpreter), &platforms));
        out
    }
}

/// The Python that runs pip, which `pip --platform` mode consults where its
/// options leave something out.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Host {
    /// `(major, minor)` of that CPython.
    pub version: (u32, u32),
    /// Its build is free-threaded.
    pub free_threaded: bool,
    /// Its build is a debug build.
    pub debug: bool,
}

impl Default for Host {
    /// CPython 3.13, an ordinary build.
    fn default() -> Host {
        Host {
            version: (3, 13),
            free_threaded: false,
            debug: false,
        }
    }
}

impl Host {
    /// `_generic_abi()` of that CPython: its `EXT_SUFFIX` ABI, e.g. `cp313`.
    pub fn generic_abi(&self) -> String {
        let t = if self.free_threaded && self.version >= (3, 13) {
            "t"
        } else {
            ""
        };
        let d = if self.debug { "d" } else { "" };
        format!("cp{}{t}{d}", nodot(&[self.version.0, self.version.1]))
    }
}

/// `pip install/download` with `--platform`, `--python-version`,
/// `--implementation` and `--abi` (each `None` when not given).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct PipTarget {
    /// `--python-version` as pip parses it (`3.12` and `312` are `[3, 12]`,
    /// `3` is `[3]`).
    pub python_version: Option<Vec<u32>>,
    /// `--implementation`, taken literally (`cp`, `pp`, `py`, …).
    pub implementation: Option<String>,
    /// `--abi` values.
    pub abis: Option<Vec<String>>,
    /// `--platform` values, in order.
    pub platforms: Vec<String>,
    /// The Python that runs pip.
    pub host: Host,
}

/// The tags of a [`PipTarget`], and what pip filled in from the host.
#[derive(Clone, Debug)]
pub struct PipTags {
    /// Every tag, most preferred first.
    pub tags: Vec<Tag>,
    /// The platform list after pip widened `--platform`.
    pub platforms: Vec<String>,
    /// The `--platform` values widened to nothing (`macosx_10_3_x86_64`,
    /// `ios_11_0_…`, `android_15_…`), so pip 26.3 silently uses the
    /// platforms of the machine running pip instead; `tags` leaves the
    /// platform-specific tags out in that case.
    pub host_platform_fallback: bool,
    /// The ABIs came from the Python running pip (`--abi` missing).
    pub abis_from_host: Option<Vec<String>>,
}

/// pip's `--python-version` parser (`_convert_python_version`): `3`, `37`,
/// `3.7`, `3.7.3`.
pub fn parse_pip_python_version(value: &str) -> Result<Vec<u32>, EnvError> {
    let parts: Vec<&str> = value.split('.').collect();
    if parts.len() > 3 {
        return Err(EnvError(format!(
            "--python-version '{value}': at most three version parts are allowed"
        )));
    }
    let parts: Vec<&str> = if parts.len() == 1 && value.len() > 1 {
        let split = value
            .char_indices()
            .nth(1)
            .map(|(i, _)| i)
            .unwrap_or(value.len());
        vec![&value[..split], &value[split..]]
    } else {
        parts
    };
    let mut out = Vec::new();
    for p in parts {
        let n = p.trim().parse::<u32>().map_err(|_| {
            EnvError(format!(
                "--python-version '{value}': each version part must be an integer"
            ))
        })?;
        if n > 99 {
            return Err(EnvError(format!(
                "--python-version '{value}': version parts above 99 are not supported"
            )));
        }
        out.push(n);
    }
    Ok(out)
}

/// pip's `_get_python_version(version_info_to_nodot(...))`: the first digit is
/// the major version, the rest the minor (`3.12` → `(3, 12)`).
fn pip_version_tuple(v: &[u32]) -> Vec<u32> {
    let nd = nodot(v);
    if nd.len() > 1 {
        let major = nd[..1].parse().unwrap_or(0);
        let minor = nd[1..].parse().unwrap_or(0);
        vec![major, minor]
    } else {
        vec![nd.parse().unwrap_or(0)]
    }
}

fn apple_split(arch: &str) -> Option<(&str, u32, u32, &str)> {
    // r"(.+)_(\d+)_(\d+)_(.+)" with re.match: the greedy first group takes
    // the last split that leaves `_<digits>_<digits>_<something>`; `.` stops
    // at a line feed.
    let line = arch.split('\n').next().unwrap_or("");
    let idx: Vec<usize> = line.match_indices('_').map(|(i, _)| i).collect();
    for &i in idx.iter().rev() {
        if i == 0 {
            continue;
        }
        let rest = &line[i + 1..];
        let mut it = rest.splitn(3, '_');
        let (a, b, tail) = (it.next()?, it.next(), it.next());
        let (Some(b), Some(tail)) = (b, tail) else {
            continue;
        };
        if tail.is_empty()
            || !a.chars().all(pystr::is_decimal)
            || !b.chars().all(pystr::is_decimal)
            || a.is_empty()
            || b.is_empty()
        {
            continue;
        }
        let a: u32 = pystr::decimal_value(a)
            .parse()
            .ok()
            .filter(|&n| n <= MAX_APPLE)?;
        let b: u32 = pystr::decimal_value(b)
            .parse()
            .ok()
            .filter(|&n| n <= MAX_APPLE)?;
        return Some((&line[..i], a, b, tail));
    }
    None
}

/// `_get_custom_platforms`: how pip widens one `--platform` value.
pub fn pip_widen_platform(arch: &str) -> Vec<String> {
    let (prefix, suffix) = match arch.split_once('_') {
        Some((p, s)) => (p, Some(s)),
        None => (arch, None),
    };
    if arch.starts_with("macosx") {
        return match apple_split(arch) {
            Some((name, a, b, actual)) => platform::mac_platforms((a, b), actual)
                .into_iter()
                .map(|p| format!("{name}_{}", &p["macosx_".len()..]))
                .collect(),
            None => vec![String::from(arch)],
        };
    }
    if arch.starts_with("ios") {
        return match apple_split(arch) {
            Some((name, a, b, actual)) => platform::ios_platforms((a, b), actual)
                .into_iter()
                .map(|p| format!("{name}_{}", &p["ios_".len()..]))
                .collect(),
            None => vec![String::from(arch)],
        };
    }
    if prefix == "android" {
        // re.fullmatch(r"android_(\d+)_(.+)")
        if let Some(rest) = suffix {
            if let Some((api, abi)) = rest.split_once('_') {
                if !api.is_empty()
                    && api.chars().all(pystr::is_decimal)
                    && !abi.is_empty()
                    && !abi.contains('\n')
                {
                    if let Some(api) = pystr::decimal_value(api)
                        .parse()
                        .ok()
                        .filter(|&n| n <= MAX_MINOR)
                    {
                        return platform::android_platforms(api, abi);
                    }
                }
            }
        }
        return vec![String::from(arch)];
    }
    let mut out = vec![String::from(arch)];
    if let Some(suffix) = suffix {
        if prefix == "manylinux2014" {
            if suffix == "i686" || suffix == "x86_64" {
                out.push(format!("manylinux2010_{suffix}"));
                out.push(format!("manylinux1_{suffix}"));
            }
        } else if prefix == "manylinux2010" {
            out.push(format!("manylinux1_{suffix}"));
        }
    } else if prefix == "manylinux2010" {
        // "manylinux2010".partition("_") has an empty separator and suffix:
        // pip appends "manylinux1" + "" + "".
        out.push(String::from("manylinux1"));
    }
    out
}

/// `_expand_allowed_platforms`.
pub fn pip_widen_platforms(platforms: &[String]) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    let mut out = Vec::new();
    for p in platforms {
        if seen.contains(p) {
            continue;
        }
        let additions: Vec<String> = pip_widen_platform(p)
            .into_iter()
            .filter(|c| !seen.contains(c))
            .collect();
        seen.extend(additions.iter().cloned());
        out.extend(additions);
    }
    out
}

impl PipTarget {
    /// pip's `get_supported(version, platforms, impl, abis)`.
    pub fn supported(&self) -> PipTags {
        let host_v = vec![self.host.version.0, self.host.version.1];
        let python_version = match &self.python_version {
            Some(v) => pip_version_tuple(v),
            None => host_v.clone(),
        };
        let version_text = match &self.python_version {
            Some(v) => nodot(v),
            None => nodot(&host_v),
        };
        let implementation = self
            .implementation
            .clone()
            .unwrap_or_else(|| String::from("cp"));
        let interpreter = format!("{implementation}{version_text}");
        let widened = pip_widen_platforms(&self.platforms);
        let host_platform_fallback = !self.platforms.is_empty() && widened.is_empty();
        let is_cpython = implementation == "cp";
        let mut abis_from_host = None;
        let mut tags = if is_cpython {
            let abis = match &self.abis {
                Some(a) if !a.is_empty() => a.clone(),
                _ => {
                    let a = if python_version.len() > 1 {
                        cpython_abis(
                            &python_version,
                            self.host.debug,
                            self.host.free_threaded,
                            true,
                            true,
                        )
                    } else {
                        Vec::new()
                    };
                    abis_from_host = Some(a.clone());
                    a
                }
            };
            cpython_tags(&python_version, &abis, &widened)
        } else {
            let abis = match &self.abis {
                Some(a) if !a.is_empty() => a.clone(),
                _ => {
                    let a = vec![self.host.generic_abi()];
                    abis_from_host = Some(a.clone());
                    a
                }
            };
            generic_tags(&interpreter, &abis, &widened)
        };
        tags.extend(compatible_tags(
            &python_version,
            Some(&interpreter),
            &widened,
        ));
        PipTags {
            tags,
            platforms: widened,
            host_platform_fallback,
            abis_from_host,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::ToString;

    #[test]
    fn abis() {
        assert_eq!(cpython_abis(&[3, 12], false, false, true, true), ["cp312"]);
        assert_eq!(
            cpython_abis(&[3, 13], true, true, true, true),
            ["cp313td", "cp313t"]
        );
        assert_eq!(cpython_abis(&[3, 7], true, false, true, true), ["cp37dm"]);
        assert_eq!(cpython_abis(&[2, 7], false, false, true, true), ["cp27mu"]);
    }

    #[test]
    fn native() {
        let env = Environment {
            python: Python::parse("3.12", "cp").unwrap(),
            abis: None,
            machine: Machine::from_tag("manylinux2014_x86_64"),
        };
        let tags = env.supported_tags();
        assert_eq!(tags[0].to_string(), "cp312-cp312-linux_x86_64");
        assert_eq!(tags[1].to_string(), "cp312-cp312-manylinux_2_17_x86_64");
        assert_eq!(tags.last().unwrap().to_string(), "py30-none-any");
    }

    #[test]
    fn pip_widening() {
        assert_eq!(
            pip_widen_platform("manylinux_2_28_x86_64"),
            ["manylinux_2_28_x86_64"]
        );
        assert_eq!(pip_widen_platform("manylinux2014_x86_64").len(), 3);
        assert_eq!(
            pip_widen_platform("macosxcustom_11_0_arm64")[0],
            "macosxcustom_11_0_arm64"
        );
        assert!(pip_widen_platform("macosx_10_3_x86_64").is_empty());
        assert_eq!(parse_pip_python_version("312").unwrap(), [3, 12]);
        assert_eq!(parse_pip_python_version("3.12.1").unwrap(), [3, 12, 1]);
    }
}
