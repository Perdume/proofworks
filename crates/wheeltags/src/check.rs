//! Does a wheel install, at which priority, and if not, why not.
//!
//! The verdict is exact: a wheel installs when one of its tags is in the
//! environment's tag list, and its priority is pip's (`find_most_preferred_tag`
//! over `{tag: index}`, so a tag listed twice counts at its last index).
//! The reasons are worked out per wheel tag and per side: the interpreter/ABI
//! pair is judged against the pairs the list contains, the platform against
//! the platforms it contains, so a reason never blames a side that would have
//! been accepted. Each side then gets the most specific explanation the
//! environment allows (glibc too old, wrong macOS architecture, ABI of a
//! free-threaded build, pip's literal `--platform`, …).

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::env::{self, Environment, Machine, PipTags, PipTarget};
use crate::filename::WheelName;
use crate::platform::{self, Libc};
use crate::tag::Tag;

/// Where wheels are checked.
#[derive(Clone, Debug)]
pub enum Target {
    /// pip running on a machine.
    Machine(Environment),
    /// `pip install/download --platform … --python-version …`.
    Pip(PipTarget),
}

/// One reason a wheel does not install, with the wheel tags it applies to.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Reason {
    /// Stable identifier: `implementation`, `python_version`, `python_too_old`,
    /// `python_major`, `abi`, `abi3_free_threaded`, `abi3t_gil`, `os`, `arch`,
    /// `libc`, `glibc_too_old`, `manylinux_floor`, `musl_too_old`,
    /// `macos_arch`, `macos_too_old`, `macos_minor`, `macos_format`,
    /// `ios_too_old`, `android_too_old`, `pip_literal`, `host_platforms`,
    /// `combination`, `interpreter`, `platform`.
    pub code: &'static str,
    /// One sentence.
    pub message: String,
    /// The wheel's tags this reason applies to.
    pub tags: Vec<Tag>,
}

/// The verdict for one wheel.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Verdict {
    /// pip installs it; `priority` is the index of `tag` in the environment's
    /// list (0 is best) out of `of` tags.
    Installable {
        /// The wheel tag that matched best.
        tag: Tag,
        /// Its index in the environment's tag list.
        priority: usize,
        /// Length of that list.
        of: usize,
    },
    /// pip skips it.
    NotInstallable {
        /// Why, most informative first.
        reasons: Vec<Reason>,
    },
}

struct Interp {
    implementation: String,
    version: Vec<u32>,
    abis: Vec<String>,
    threaded: bool,
    debug: bool,
    pip: bool,
    abis_from_host: bool,
}

/// An environment with its tag list, ready to judge wheels.
#[derive(Clone, Debug)]
pub struct Checker {
    target: Target,
    tags: Vec<Tag>,
    priority: BTreeMap<Tag, usize>,
    pairs: BTreeSet<(String, String)>,
    platforms: BTreeSet<String>,
    platform_list: Vec<String>,
    pip: Option<PipTags>,
}

impl Checker {
    /// Build the tag list of `target`.
    pub fn new(target: Target) -> Checker {
        let (tags, pip, platform_list) = match &target {
            Target::Machine(e) => (e.supported_tags(), None, e.machine.platforms()),
            Target::Pip(p) => {
                let t = p.supported();
                (t.tags.clone(), Some(t.clone()), t.platforms)
            }
        };
        let mut priority = BTreeMap::new();
        let mut pairs = BTreeSet::new();
        let mut platforms = BTreeSet::new();
        for (i, t) in tags.iter().enumerate() {
            priority.insert(t.clone(), i);
            pairs.insert((t.interpreter.clone(), t.abi.clone()));
            platforms.insert(t.platform.clone());
        }
        Checker {
            target,
            tags,
            priority,
            pairs,
            platforms,
            platform_list,
            pip,
        }
    }

    /// The environment.
    pub fn target(&self) -> &Target {
        &self.target
    }

    /// Every accepted tag, most preferred first.
    pub fn tags(&self) -> &[Tag] {
        &self.tags
    }

    /// The `pip --platform` details, in that mode.
    pub fn pip_tags(&self) -> Option<&PipTags> {
        self.pip.as_ref()
    }

    /// pip's priority of one tag (lower is better), if accepted.
    pub fn priority(&self, tag: &Tag) -> Option<usize> {
        self.priority.get(tag).copied()
    }

    /// The best (lowest) priority among `tags`, with the tag that has it.
    pub fn best<'a>(&self, tags: &'a [Tag]) -> Option<(usize, &'a Tag)> {
        tags.iter()
            .filter_map(|t| self.priority(t).map(|p| (p, t)))
            .min_by_key(|&(p, _)| p)
    }

    /// Judge one wheel.
    pub fn check(&self, wheel: &WheelName) -> Verdict {
        if let Some((priority, tag)) = self.best(&wheel.tags) {
            return Verdict::Installable {
                tag: tag.clone(),
                priority,
                of: self.tags.len(),
            };
        }
        let mut reasons: Vec<Reason> = Vec::new();
        for t in &wheel.tags {
            for (code, message) in self.explain(t) {
                match reasons
                    .iter_mut()
                    .find(|r| r.code == code && r.message == message)
                {
                    Some(r) => r.tags.push(t.clone()),
                    None => reasons.push(Reason {
                        code,
                        message,
                        tags: alloc::vec![t.clone()],
                    }),
                }
            }
        }
        Verdict::NotInstallable { reasons }
    }

    fn interp(&self) -> Interp {
        match &self.target {
            Target::Machine(e) => Interp {
                implementation: e.python.implementation.clone(),
                version: alloc::vec![e.python.version.0, e.python.version.1],
                abis: e.abis(),
                threaded: e.python.implementation == "cp" && env::is_threaded(&e.abis()),
                debug: e.python.debug,
                pip: false,
                abis_from_host: false,
            },
            Target::Pip(p) => {
                let tags = self.pip.as_ref();
                let abis = match (&p.abis, tags.and_then(|t| t.abis_from_host.clone())) {
                    (Some(a), _) if !a.is_empty() => a.clone(),
                    (_, Some(h)) => h,
                    _ => Vec::new(),
                };
                let version = match &p.python_version {
                    Some(v) => {
                        let nd = env::nodot(v);
                        if nd.len() > 1 {
                            alloc::vec![nd[..1].parse().unwrap_or(0), nd[1..].parse().unwrap_or(0)]
                        } else {
                            alloc::vec![nd.parse().unwrap_or(0)]
                        }
                    }
                    None => alloc::vec![p.host.version.0, p.host.version.1],
                };
                Interp {
                    implementation: p
                        .implementation
                        .clone()
                        .unwrap_or_else(|| String::from("cp")),
                    version,
                    threaded: env::is_threaded(&abis),
                    debug: abis
                        .first()
                        .is_some_and(|a| a.starts_with("cp") && a.contains('d')),
                    abis,
                    pip: true,
                    abis_from_host: p.abis.as_ref().is_none_or(|a| a.is_empty()),
                }
            }
        }
    }

    fn explain(&self, t: &Tag) -> Vec<(&'static str, String)> {
        let pair_ok = self.pairs.contains(&(t.interpreter.clone(), t.abi.clone()));
        let platform_ok = self.platforms.contains(&t.platform);
        let mut out = Vec::new();
        if pair_ok && platform_ok {
            let msg = if t.platform == "any" && t.abi != "none" {
                format!(
                    "{t}: platform 'any' only goes with ABI 'none'; an ABI-specific build ({}) needs a concrete platform",
                    t.abi
                )
            } else {
                format!(
                    "{t}: this environment accepts {}-{} and the platform {} separately, but not together",
                    t.interpreter, t.abi, t.platform
                )
            };
            out.push(("combination", msg));
            return out;
        }
        if !pair_ok {
            out.push(self.explain_interpreter(t));
        }
        if !platform_ok {
            out.push(self.explain_platform(t));
        }
        out
    }

    fn explain_interpreter(&self, t: &Tag) -> (&'static str, String) {
        let e = self.interp();
        let env_name = impl_name(&e.implementation);
        let env_ver = match e.version.as_slice() {
            [a, b, ..] => format!("{a}.{b}"),
            [a] => format!("{a}"),
            [] => String::new(),
        };
        let env_ft = if e.threaded { "t" } else { "" };
        let env_ver = format!("{env_ver}{env_ft}");
        let (w_impl, w_digits) = split_interpreter(&t.interpreter);
        let w_ver: Option<(u32, Option<u32>)> = if w_digits.is_empty() {
            None
        } else {
            let major = w_digits[..1].parse().ok();
            let minor = if w_digits.len() > 1 {
                w_digits[1..].parse().ok()
            } else {
                None
            };
            major.map(|m| (m, minor))
        };
        let wv_text = match w_ver {
            Some((a, Some(b))) => format!("{a}.{b}"),
            Some((a, None)) => format!("{a}"),
            None => String::new(),
        };
        let env_major = e.version.first().copied();
        let env_minor = e.version.get(1).copied();
        let i = &t.interpreter;
        let a = &t.abi;

        if w_impl == "py" {
            if a != "none" {
                return (
                    "abi",
                    format!("{i}-{a}: a generic '{i}' tag only goes with ABI 'none'"),
                );
            }
            if let Some((wm, wmin)) = w_ver {
                if Some(wm) != env_major {
                    return (
                        "python_major",
                        format!("{i} is for Python {wm}; this is {env_name} {env_ver}"),
                    );
                }
                if let (Some(wmin), Some(m)) = (wmin, env_minor) {
                    if wmin > m {
                        return (
                            "python_too_old",
                            format!(
                                "{i} means Python {wv_text} or newer; this is {env_name} {env_ver}"
                            ),
                        );
                    }
                }
                if wmin.is_some() && env_minor.is_none() {
                    return (
                        "python_version",
                        format!(
                            "{i} needs a minor version; pip --python-version {env_ver} only accepts py{env_ver} among the py tags"
                        ),
                    );
                }
            }
            return (
                "interpreter",
                format!("{i}-{a} is not accepted by {env_name} {env_ver}"),
            );
        }

        if w_impl != e.implementation {
            let mut msg = format!(
                "{i} wheels are for {}; this is {env_name} {env_ver}",
                impl_name(&w_impl)
            );
            if e.pip
                && matches!(
                    e.implementation.as_str(),
                    "cpython" | "pypy" | "python" | "graalpy" | "jython" | "ironpython"
                )
            {
                msg.push_str(&format!(
                    " (pip takes --implementation literally: '{}' is not '{}')",
                    e.implementation,
                    env::implementation_code(&e.implementation)
                ));
            }
            return ("implementation", msg);
        }

        let same_version = match (w_ver, env_major, env_minor) {
            (Some((wm, Some(wmin))), Some(m), Some(mi)) => wm == m && wmin == mi,
            (Some((wm, None)), Some(m), None) => wm == m,
            _ => false,
        };
        let newer = match (w_ver, env_major, env_minor) {
            (Some((wm, Some(wmin))), Some(m), Some(mi)) => wm == m && wmin > mi,
            _ => false,
        };

        if e.implementation == "cp" {
            match a.as_str() {
                "abi3" => {
                    if e.threaded {
                        return (
                            "abi3_free_threaded",
                            format!(
                                "{i}-abi3: the stable ABI (abi3) does not load on free-threaded CPython {env_ver}; it needs a cp{}t, abi3t or pure-Python wheel",
                                env::nodot(&e.version)
                            ),
                        );
                    }
                    if newer {
                        return (
                            "python_too_old",
                            format!(
                                "{i}-abi3 needs CPython {wv_text} or newer (built against {wv_text}'s stable ABI); this is {env_name} {env_ver}"
                            ),
                        );
                    }
                    return (
                        "abi",
                        format!(
                            "{i}-abi3 is not accepted by {env_name} {env_ver} (abi3 covers CPython 3.2 and later of the same major version)"
                        ),
                    );
                }
                "abi3t" => {
                    if !e.threaded {
                        return (
                            "abi3t_gil",
                            format!(
                                "{i}-abi3t is the stable ABI of free-threaded builds; this {env_name} {env_ver} is a regular (GIL) build, which loads abi3 instead"
                            ),
                        );
                    }
                    if newer {
                        return (
                            "python_too_old",
                            format!(
                                "{i}-abi3t needs CPython {wv_text} or newer; this is {env_name} {env_ver}"
                            ),
                        );
                    }
                }
                "none" if !same_version => {
                    return (
                        "python_version",
                        format!(
                            "{i}-none matches CPython {wv_text} exactly (use py3-none for any Python 3); this is {env_name} {env_ver}"
                        ),
                    );
                }
                _ => {}
            }
            if a.starts_with("cp") {
                if !same_version {
                    return (
                        "python_version",
                        format!(
                            "{i}-{a} is built for CPython {wv_text} only; this is {env_name} {env_ver}"
                        ),
                    );
                }
                let w_flags = a
                    .trim_start_matches(['c', 'p'])
                    .trim_start_matches(|c: char| c.is_ascii_digit());
                let ours = e
                    .abis
                    .iter()
                    .map(|x| x.to_lowercase())
                    .collect::<Vec<_>>()
                    .join(", ");
                let msg = if w_flags.contains('t') && !e.threaded {
                    format!(
                        "{a} is the free-threaded ABI; this {env_name} {env_ver} is a regular build (ABI {ours})"
                    )
                } else if !w_flags.contains('t') && e.threaded {
                    format!(
                        "{a} is the regular (GIL) ABI; free-threaded CPython {env_ver} loads only {ours}, abi3t and pure-Python wheels"
                    )
                } else if w_flags.contains('d') && !e.debug {
                    format!(
                        "{a} is a debug-build ABI; this {env_name} {env_ver} is not a debug build (ABI {ours})"
                    )
                } else {
                    format!("ABI {a} is not one of this Python's ABIs ({ours})")
                };
                return ("abi", self.with_abi_hint(&e, msg, a));
            }
            return (
                "abi",
                self.with_abi_hint(
                    &e,
                    format!(
                        "ABI {a} is not a CPython ABI; this {env_name} {env_ver} loads {}",
                        e.abis.join(", ")
                    ),
                    a,
                ),
            );
        }

        if !same_version {
            return (
                "python_version",
                format!(
                    "{i} wheels are for {} {wv_text} only; this is {env_name} {env_ver}",
                    impl_name(&w_impl)
                ),
            );
        }
        let ours = if e.abis.is_empty() {
            String::from("none")
        } else {
            e.abis.join(", ")
        };
        (
            "abi",
            self.with_abi_hint(
                &e,
                format!("ABI {a} is not this {env_name} {env_ver}'s ABI ({ours})"),
                a,
            ),
        )
    }

    fn with_abi_hint(&self, e: &Interp, mut msg: String, wheel_abi: &str) -> String {
        if e.pip && e.abis_from_host {
            msg.push_str(&format!(
                "; without --abi pip uses the ABI of the Python running pip ({}), so pass --abi {wheel_abi} if the target uses it",
                e.abis.join(", ")
            ));
        }
        msg
    }

    fn explain_platform(&self, t: &Tag) -> (&'static str, String) {
        let p = t.platform.as_str();
        match &self.target {
            Target::Machine(env) => explain_machine_platform(p, &env.machine, &self.platform_list),
            Target::Pip(target) => self.explain_pip_platform(p, target),
        }
    }

    fn explain_pip_platform(&self, p: &str, target: &PipTarget) -> (&'static str, String) {
        let given = target.platforms.join(" ");
        if self.pip.as_ref().is_some_and(|x| x.host_platform_fallback) {
            return (
                "host_platforms",
                if target.platforms.is_empty() {
                    format!(
                        "without --platform pip uses the platforms of the machine running pip; {p} depends on that machine"
                    )
                } else {
                    format!(
                        "--platform {given} widens to no platform at all, so pip 26.3 falls back to the platforms of the machine running pip; {p} depends on that machine"
                    )
                },
            );
        }
        for given_p in &target.platforms {
            let m = Machine::from_tag(given_p);
            if matches!(m, Machine::Other(_)) {
                continue;
            }
            if m.platforms().iter().any(|q| q == p) {
                return (
                    "pip_literal",
                    format!(
                        "pip takes --platform {given_p} literally and does not accept {p}, which a real {m} machine accepts (pip widens only manylinux2014/2010, macosx, ios and android tags); add --platform {p}"
                    ),
                );
            }
        }
        if let [only] = target.platforms.as_slice() {
            let m = Machine::from_tag(only);
            if matches!(
                m,
                Machine::MacOs { .. } | Machine::Ios { .. } | Machine::Android { .. }
            ) && m.platforms() == self.platform_list
            {
                return explain_machine_platform(p, &m, &self.platform_list);
            }
        }
        let list = &self.platform_list;
        let shown = if list.len() > 6 {
            format!("{} … ({} in all)", list[..6].join(" "), list.len())
        } else {
            list.join(" ")
        };
        (
            "platform",
            format!("{p} is not among the platforms pip accepts for --platform {given}: {shown}"),
        )
    }
}

fn impl_name(code: &str) -> String {
    match code {
        "cp" => String::from("CPython"),
        "pp" => String::from("PyPy"),
        "py" => String::from("any Python"),
        "ip" => String::from("IronPython"),
        "jy" => String::from("Jython"),
        "graalpy" => String::from("GraalPy"),
        other => format!("'{other}'"),
    }
}

/// `cp312` → (`cp`, `312`); `graalpy311` → (`graalpy`, `311`).
fn split_interpreter(i: &str) -> (String, String) {
    let digits = i.chars().rev().take_while(char::is_ascii_digit).count();
    let cut = i.len() - digits;
    (String::from(&i[..cut]), String::from(&i[cut..]))
}

enum WheelPlatform<'a> {
    Manylinux {
        glibc: (u32, u32),
        arch: &'a str,
    },
    Musllinux {
        musl: (u32, u32),
        arch: &'a str,
    },
    Linux {
        arch: &'a str,
    },
    Mac {
        version: (u32, u32),
        format: &'a str,
    },
    Windows(&'a str),
    Ios {
        version: (u32, u32),
        multiarch: &'a str,
    },
    Android {
        api: u32,
        abi: &'a str,
    },
    Wasm,
    Other,
}

fn two(s: &str) -> Option<(u32, u32, &str)> {
    let mut it = s.splitn(3, '_');
    let a = it.next()?;
    let b = it.next()?;
    let rest = it.next()?;
    if rest.is_empty()
        || a.is_empty()
        || b.is_empty()
        || !a.bytes().all(|c| c.is_ascii_digit())
        || !b.bytes().all(|c| c.is_ascii_digit())
    {
        return None;
    }
    Some((a.parse().ok()?, b.parse().ok()?, rest))
}

fn classify(p: &str) -> WheelPlatform<'_> {
    if let Some((a, b, arch)) = p.strip_prefix("manylinux_").and_then(two) {
        return WheelPlatform::Manylinux {
            glibc: (a, b),
            arch,
        };
    }
    for alias in ["manylinux1_", "manylinux2010_", "manylinux2014_"] {
        if let Some(arch) = p.strip_prefix(alias) {
            if !arch.is_empty() {
                let g = platform::legacy_glibc(&alias[..alias.len() - 1]).unwrap_or((2, 17));
                return WheelPlatform::Manylinux { glibc: g, arch };
            }
        }
    }
    if let Some((a, b, arch)) = p.strip_prefix("musllinux_").and_then(two) {
        return WheelPlatform::Musllinux { musl: (a, b), arch };
    }
    if let Some(arch) = p.strip_prefix("linux_") {
        return WheelPlatform::Linux { arch };
    }
    if let Some((a, b, format)) = p.strip_prefix("macosx_").and_then(two) {
        return WheelPlatform::Mac {
            version: (a, b),
            format,
        };
    }
    if p == "win32" || p.starts_with("win_") {
        return WheelPlatform::Windows(p);
    }
    if let Some((a, b, multiarch)) = p.strip_prefix("ios_").and_then(two) {
        return WheelPlatform::Ios {
            version: (a, b),
            multiarch,
        };
    }
    if let Some(rest) = p.strip_prefix("android_") {
        if let Some((api, abi)) = rest.split_once('_') {
            if let Ok(api) = api.parse() {
                return WheelPlatform::Android { api, abi };
            }
        }
    }
    if p.starts_with("pyemscripten_")
        || p.starts_with("emscripten_")
        || p.starts_with("pyodide_")
        || p.starts_with("wasi_")
    {
        return WheelPlatform::Wasm;
    }
    WheelPlatform::Other
}

fn family(w: &WheelPlatform<'_>) -> &'static str {
    match w {
        WheelPlatform::Manylinux { .. }
        | WheelPlatform::Musllinux { .. }
        | WheelPlatform::Linux { .. } => "Linux",
        WheelPlatform::Mac { .. } => "macOS",
        WheelPlatform::Windows(_) => "Windows",
        WheelPlatform::Ios { .. } => "iOS",
        WheelPlatform::Android { .. } => "Android",
        WheelPlatform::Wasm => "WebAssembly (Pyodide/Emscripten)",
        WheelPlatform::Other => "other",
    }
}

fn windows_name(tag: &str) -> String {
    match tag {
        "win32" => String::from("32-bit x86 Windows (win32)"),
        "win_amd64" => String::from("64-bit x86 Windows (win_amd64)"),
        "win_arm64" => String::from("ARM64 Windows (win_arm64)"),
        other => format!("Windows ({other})"),
    }
}

fn explain_machine_platform(p: &str, machine: &Machine, list: &[String]) -> (&'static str, String) {
    let w = classify(p);
    let fam = family(&w);
    match (machine, &w) {
        (Machine::Linux { arch, libc }, WheelPlatform::Manylinux { glibc, arch: warch }) => {
            let archs = platform::linux_archs(&platform::normalize(arch));
            match libc {
                Libc::Musl(a, b) => {
                    return (
                        "libc",
                        format!(
                            "{p}: manylinux wheels need glibc; this system uses musl {a}.{b} (look for a musllinux wheel)"
                        ),
                    );
                }
                Libc::Unknown => {
                    return (
                        "libc",
                        format!(
                            "{p}: this Linux system's C library is not known, so only linux_{arch} wheels apply (describe the machine as manylinux_X_Y_{arch} or musllinux_X_Y_{arch})"
                        ),
                    );
                }
                Libc::Glibc(..) => {}
            }
            if !archs.iter().any(|a| a == warch) {
                return ("arch", arch_message(p, warch, arch));
            }
            let manylinux_capable = archs.iter().any(|a| a == "armv7l" || a == "i686")
                || archs
                    .iter()
                    .any(|a| platform::MANYLINUX_ARCHS.contains(&a.as_str()));
            if !manylinux_capable {
                return (
                    "arch",
                    format!("{p}: pip accepts no manylinux wheel on {arch}, only linux_{arch}"),
                );
            }
            if let Libc::Glibc(ga, gb) = libc {
                if *glibc > (*ga, *gb) {
                    return (
                        "glibc_too_old",
                        format!(
                            "{p} needs glibc {}.{} or newer; this system has glibc {ga}.{gb}",
                            glibc.0, glibc.1
                        ),
                    );
                }
                let floor = platform::manylinux_floor(&archs);
                if *glibc < floor {
                    return (
                        "manylinux_floor",
                        format!(
                            "{p}: manylinux tags for {warch} start at glibc {}.{}{}, so pip never accepts this one",
                            floor.0,
                            floor.1,
                            if floor == (2, 17) {
                                " (manylinux2014)"
                            } else {
                                " (manylinux1)"
                            }
                        ),
                    );
                }
            }
        }
        (Machine::Linux { arch, libc }, WheelPlatform::Musllinux { musl, arch: warch }) => {
            let archs = platform::linux_archs(&platform::normalize(arch));
            match libc {
                Libc::Glibc(a, b) => {
                    return (
                        "libc",
                        format!(
                            "{p}: musllinux wheels need musl libc (Alpine and similar); this system uses glibc {a}.{b} (look for a manylinux wheel)"
                        ),
                    );
                }
                Libc::Unknown => {
                    return (
                        "libc",
                        format!(
                            "{p}: this Linux system's C library is not known, so only linux_{arch} wheels apply (describe the machine as musllinux_X_Y_{arch})"
                        ),
                    );
                }
                Libc::Musl(..) => {}
            }
            if !archs.iter().any(|a| a == warch) {
                return ("arch", arch_message(p, warch, arch));
            }
            if let Libc::Musl(ma, mb) = libc {
                return (
                    "musl_too_old",
                    format!(
                        "{p} needs musl {}.{} or newer (same major version); this system has musl {ma}.{mb}",
                        musl.0, musl.1
                    ),
                );
            }
        }
        (Machine::Linux { arch, .. }, WheelPlatform::Linux { arch: warch }) => {
            return ("arch", arch_message(p, warch, arch));
        }
        (
            Machine::MacOs { version, arch },
            WheelPlatform::Mac {
                version: wv,
                format,
            },
        ) => {
            let entries: Vec<((u32, u32), &str)> = list
                .iter()
                .filter_map(|q| q.strip_prefix("macosx_").and_then(two))
                .map(|(a, b, f)| ((a, b), f))
                .collect();
            let formats: BTreeSet<&str> = entries.iter().map(|&(_, f)| f).collect();
            if !formats.contains(format) {
                let loads = formats.iter().copied().collect::<Vec<_>>().join(", ");
                let msg = match (arch.as_str(), *format) {
                    (
                        "arm64",
                        "x86_64" | "intel" | "fat64" | "fat3" | "fat" | "universal" | "i386",
                    ) => format!(
                        "{p}: an arm64 Python (Apple silicon) loads only arm64 and universal2 wheels; {format} needs an x86_64 Python, e.g. under Rosetta 2"
                    ),
                    ("x86_64", "arm64") => format!(
                        "{p}: arm64 wheels need an arm64 Python; this Python is x86_64 (also when it runs under Rosetta 2 on Apple silicon), which loads {loads}"
                    ),
                    _ => format!("{p}: a macOS {arch} Python loads {loads} builds, not {format}"),
                };
                return ("macos_arch", msg);
            }
            if wv.0 >= 11 && wv.1 > 0 {
                return (
                    "macos_minor",
                    format!(
                        "{p}: for macOS 11 and later pip accepts only X_0 tags (macosx_{}_0, macosx_{}_0, …), so no pip installs a wheel tagged {}.{}; wheel builders write macosx_{}_0_{format}",
                        version.0.max(11),
                        version.0.max(11).saturating_sub(1).max(11),
                        wv.0,
                        wv.1,
                        wv.0
                    ),
                );
            }
            let versions: Vec<(u32, u32)> = entries
                .iter()
                .filter(|&&(_, f)| f == *format)
                .map(|&(v, _)| v)
                .collect();
            let max = versions.iter().copied().max().unwrap_or((0, 0));
            let min = versions.iter().copied().min().unwrap_or((0, 0));
            if *wv > max {
                return (
                    "macos_too_old",
                    format!(
                        "{p} needs macOS {}.{} or newer; this is macOS {}.{}",
                        wv.0, wv.1, version.0, version.1
                    ),
                );
            }
            if *wv < min {
                return (
                    "macos_format",
                    format!(
                        "{p}: pip accepts {format} builds only for macOS {}.{} and later targets",
                        min.0, min.1
                    ),
                );
            }
        }
        (
            Machine::Ios { version, multiarch },
            WheelPlatform::Ios {
                version: wv,
                multiarch: wm,
            },
        ) => {
            if *wm != multiarch.replace('-', "_") {
                return (
                    "arch",
                    format!("{p} is built for {wm}; this is {multiarch}"),
                );
            }
            if *wv > *version {
                return (
                    "ios_too_old",
                    format!(
                        "{p} needs iOS {}.{} or newer; this is iOS {}.{}",
                        wv.0, wv.1, version.0, version.1
                    ),
                );
            }
            if wv.0 < 12 {
                return (
                    "ios_too_old",
                    format!("{p}: pip accepts iOS tags from 12.0 on only"),
                );
            }
        }
        (
            Machine::Android { api, abi },
            WheelPlatform::Android {
                api: wapi,
                abi: wabi,
            },
        ) => {
            if *wabi != platform::normalize(abi) {
                return (
                    "arch",
                    format!("{p} is built for {wabi}; this device is {abi}"),
                );
            }
            if wapi > api {
                return (
                    "android_too_old",
                    format!("{p} needs Android API level {wapi} or newer; this is API {api}"),
                );
            }
            if *wapi < 16 {
                return (
                    "android_too_old",
                    format!("{p}: pip accepts Android tags from API level 16 on only"),
                );
            }
        }
        (Machine::Other(tag), WheelPlatform::Windows(w))
            if tag == "win32" || tag.starts_with("win_") =>
        {
            let mut msg = format!(
                "{p} is for {}; this Python is {}",
                windows_name(w),
                windows_name(tag)
            );
            if *w == "win32" && tag == "win_amd64" {
                msg.push_str(" (a 64-bit Python cannot load 32-bit extensions)");
            } else if *w == "win_amd64" && tag == "win32" {
                msg.push_str(" (a 32-bit Python on 64-bit Windows still needs win32 wheels)");
            } else if *w == "win_amd64" && tag == "win_arm64" {
                msg.push_str(" (an ARM64 Python loads only win_arm64 wheels; a win_amd64 one needs an x64 Python under emulation)");
            }
            return ("arch", msg);
        }
        _ => {}
    }
    let here = machine_family(machine);
    if fam != "other" && here != "other" && fam != here {
        return ("os", format!("{p} is a {fam} wheel; this is {machine}"));
    }
    let shown = if list.len() > 6 {
        format!("{} … ({} in all)", list[..6].join(" "), list.len())
    } else if list.is_empty() {
        String::from("none")
    } else {
        list.join(" ")
    };
    (
        "platform",
        format!("{p} is not among the platforms {machine} accepts: {shown}"),
    )
}

fn machine_family(m: &Machine) -> &'static str {
    match m {
        Machine::Linux { .. } => "Linux",
        Machine::MacOs { .. } => "macOS",
        Machine::Ios { .. } => "iOS",
        Machine::Android { .. } => "Android",
        Machine::Other(t) if t == "win32" || t.starts_with("win_") => "Windows",
        Machine::Other(_) => "other",
    }
}

fn arch_message(p: &str, wheel_arch: &str, arch: &str) -> String {
    let mut msg = format!("{p} is built for {wheel_arch}; this Python is {arch}");
    if arch == "i686" && wheel_arch == "x86_64" {
        msg.push_str(" (a 32-bit Python on a 64-bit system needs i686 wheels)");
    } else if arch == "armv8l" || arch == "armv7l" {
        if wheel_arch == "aarch64" {
            msg.push_str(" (a 32-bit ARM Python on a 64-bit kernel needs armv7l wheels)");
        }
    } else if arch == "aarch64" && wheel_arch == "x86_64" {
        msg.push_str(" (an x86_64 wheel does not run on ARM; look for aarch64)");
    }
    msg
}

impl Reason {
    /// The tags as text, comma-separated.
    pub fn tags_text(&self) -> String {
        self.tags
            .iter()
            .map(|t| t.to_string())
            .collect::<Vec<_>>()
            .join(", ")
    }
}
