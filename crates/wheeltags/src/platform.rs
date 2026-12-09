//! Platform tag lists, most preferred first, as packaging 26.3 builds them:
//! `mac_platforms`, `ios_platforms`, `android_platforms`, and the Linux list
//! (`linux_<arch>`, then manylinux, then musllinux) with the C library
//! version given instead of detected.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

/// The C library of a Linux machine.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Libc {
    /// glibc `major.minor`.
    Glibc(u32, u32),
    /// musl `major.minor`.
    Musl(u32, u32),
    /// Neither detected: only `linux_<arch>` applies.
    Unknown,
}

/// Architectures for which packaging emits manylinux tags without checking
/// the interpreter binary (armv7l and i686 also qualify: packaging checks the
/// interpreter is an armhf or i386 build, which is assumed here).
pub const MANYLINUX_ARCHS: &[&str] = &[
    "x86_64",
    "aarch64",
    "ppc64",
    "ppc64le",
    "s390x",
    "loongarch64",
    "riscv64",
];

/// `_normalize_string`: `.`, `-` and space become `_`.
pub fn normalize(s: &str) -> String {
    s.replace(['.', '-', ' '], "_")
}

/// The architectures a Linux interpreter of `arch` loads: armv8l (a 32-bit
/// ARM userland on a 64-bit kernel) also takes armv7l.
pub fn linux_archs(arch: &str) -> Vec<String> {
    if arch == "armv8l" {
        vec![String::from("armv8l"), String::from("armv7l")]
    } else {
        vec![String::from(arch)]
    }
}

/// The oldest glibc manylinux tags go back to for these architectures:
/// 2.5 when x86_64 or i686 is among them, 2.17 otherwise.
pub fn manylinux_floor(archs: &[String]) -> (u32, u32) {
    if archs.iter().any(|a| a == "x86_64" || a == "i686") {
        (2, 5)
    } else {
        (2, 17)
    }
}

/// The legacy alias of a glibc version (`manylinux1` = 2.5, `manylinux2010`
/// = 2.12, `manylinux2014` = 2.17).
pub fn legacy_alias(glibc: (u32, u32)) -> Option<&'static str> {
    match glibc {
        (2, 17) => Some("manylinux2014"),
        (2, 12) => Some("manylinux2010"),
        (2, 5) => Some("manylinux1"),
        _ => None,
    }
}

/// The glibc version a legacy alias stands for.
pub fn legacy_glibc(alias: &str) -> Option<(u32, u32)> {
    match alias {
        "manylinux2014" => Some((2, 17)),
        "manylinux2010" => Some((2, 12)),
        "manylinux1" => Some((2, 5)),
        _ => None,
    }
}

/// manylinux tags for a glibc machine (`_manylinux.platform_tags`).
pub fn manylinux_platforms(archs: &[String], glibc: (u32, u32)) -> Vec<String> {
    let mut out = Vec::new();
    let compatible = archs.iter().any(|a| a == "armv7l" || a == "i686")
        || archs.iter().any(|a| MANYLINUX_ARCHS.contains(&a.as_str()));
    if !compatible {
        return out;
    }
    let floor = manylinux_floor(archs);
    // The current version, then every older major with minor 50
    // (packaging's `_LAST_GLIBC_MINOR` default), down to major 2.
    let mut maxes = vec![glibc];
    let mut major = glibc.0;
    while major > 2 {
        major -= 1;
        maxes.push((major, 50));
    }
    for arch in archs {
        for &(major, max_minor) in &maxes {
            let min_minor: i64 = if major == floor.0 {
                floor.1 as i64 - 1
            } else {
                -1
            };
            let mut minor = max_minor as i64;
            while minor > min_minor {
                let v = (major, minor as u32);
                out.push(format!("manylinux_{}_{}_{arch}", v.0, v.1));
                if let Some(alias) = legacy_alias(v) {
                    out.push(format!("{alias}_{arch}"));
                }
                minor -= 1;
            }
        }
    }
    out
}

/// musllinux tags for a musl machine (`_musllinux.platform_tags`).
pub fn musllinux_platforms(archs: &[String], musl: (u32, u32)) -> Vec<String> {
    let mut out = Vec::new();
    for arch in archs {
        for minor in (0..=musl.1).rev() {
            out.push(format!("musllinux_{}_{minor}_{arch}", musl.0));
        }
    }
    out
}

/// The platform list of a Linux interpreter (`_linux_platforms`, 26.3
/// order: `linux_<arch>` first).
pub fn linux_platforms(arch: &str, libc: Libc) -> Vec<String> {
    let arch = normalize(arch);
    let archs = linux_archs(&arch);
    let mut out: Vec<String> = archs.iter().map(|a| format!("linux_{a}")).collect();
    // packaging reads glibc as (-1, -1) on a non-glibc system, which yields
    // no manylinux tag at all.
    if let Libc::Glibc(major, minor) = libc {
        if major >= 2 {
            out.extend(manylinux_platforms(&archs, (major, minor)));
        }
    }
    if let Libc::Musl(major, minor) = libc {
        out.extend(musllinux_platforms(&archs, (major, minor)));
    }
    out
}

fn mac_binary_formats(version: (u32, u32), arch: &str) -> Vec<&'static str> {
    let mut formats: Vec<&'static str> = Vec::new();
    let arch_static: &'static str = match arch {
        "x86_64" => "x86_64",
        "i386" => "i386",
        "ppc64" => "ppc64",
        "ppc" => "ppc",
        "arm64" => "arm64",
        "intel" => "intel",
        "universal2" => "universal2",
        "universal" => "universal",
        _ => "",
    };
    match arch {
        "x86_64" => {
            if version < (10, 4) {
                return formats;
            }
            formats.extend(["x86_64", "intel", "fat64", "fat3"]);
        }
        "i386" => {
            if version < (10, 4) {
                return formats;
            }
            formats.extend(["i386", "intel", "fat3", "fat"]);
        }
        "ppc64" => {
            if !((10, 4)..=(10, 5)).contains(&version) {
                return formats;
            }
            formats.extend(["ppc64", "fat64"]);
        }
        "ppc" => {
            if version > (10, 6) {
                return formats;
            }
            formats.extend(["ppc", "fat3", "fat"]);
        }
        _ => formats.push(arch_static),
    }
    if arch == "arm64" || arch == "x86_64" {
        formats.push("universal2");
    }
    if ["x86_64", "i386", "ppc64", "ppc", "intel"].contains(&arch) {
        formats.push("universal");
    }
    formats
}

/// `packaging.tags.mac_platforms(version, arch)`.
pub fn mac_platforms(version: (u32, u32), arch: &str) -> Vec<String> {
    let mut out = Vec::new();
    // An architecture outside packaging's list keeps its own name.
    let fmt_name = |f: &str| {
        if f.is_empty() {
            String::from(arch)
        } else {
            String::from(f)
        }
    };
    if ((10, 0)..(11, 0)).contains(&version) {
        for minor in (0..=version.1).rev() {
            for f in mac_binary_formats((10, minor), arch) {
                out.push(format!("macosx_10_{minor}_{}", fmt_name(f)));
            }
        }
    }
    if version >= (11, 0) {
        for major in (11..=version.0).rev() {
            for f in mac_binary_formats((major, 0), arch) {
                out.push(format!("macosx_{major}_0_{}", fmt_name(f)));
            }
        }
        if arch == "x86_64" {
            for minor in (4..=16).rev() {
                for f in mac_binary_formats((10, minor), arch) {
                    out.push(format!("macosx_10_{minor}_{f}"));
                }
            }
        } else {
            for minor in (4..=16).rev() {
                out.push(format!("macosx_10_{minor}_universal2"));
            }
        }
    }
    out
}

/// `packaging.tags.ios_platforms(version, multiarch)`.
pub fn ios_platforms(version: (u32, u32), multiarch: &str) -> Vec<String> {
    let multiarch = multiarch.replace('-', "_");
    let mut out = Vec::new();
    if version.0 < 12 {
        return out;
    }
    out.push(format!("ios_{}_{}_{multiarch}", version.0, version.1));
    for minor in (0..version.1).rev() {
        out.push(format!("ios_{}_{minor}_{multiarch}", version.0));
    }
    for major in (12..version.0).rev() {
        for minor in (0..=9).rev() {
            out.push(format!("ios_{major}_{minor}_{multiarch}"));
        }
    }
    out
}

/// `packaging.tags.android_platforms(api_level, abi)`.
pub fn android_platforms(api_level: u32, abi: &str) -> Vec<String> {
    let abi = normalize(abi);
    (16..=api_level)
        .rev()
        .map(|v| format!("android_{v}_{abi}"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists() {
        let l = linux_platforms("x86_64", Libc::Glibc(2, 17));
        assert_eq!(l[0], "linux_x86_64");
        assert_eq!(l[1], "manylinux_2_17_x86_64");
        assert_eq!(l[2], "manylinux2014_x86_64");
        assert_eq!(l.last().unwrap(), "manylinux1_x86_64");
        assert_eq!(
            linux_platforms("aarch64", Libc::Glibc(2, 16)),
            ["linux_aarch64"]
        );
        assert_eq!(
            linux_platforms("armv6l", Libc::Glibc(2, 31)),
            ["linux_armv6l"]
        );
        let m = mac_platforms((11, 3), "arm64");
        assert_eq!(m[0], "macosx_11_0_arm64");
        assert_eq!(m[2], "macosx_10_16_universal2");
        assert!(ios_platforms((11, 0), "arm64_iphoneos").is_empty());
        assert_eq!(
            android_platforms(17, "arm64-v8a"),
            ["android_17_arm64_v8a", "android_16_arm64_v8a"]
        );
    }
}
