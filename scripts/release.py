#!/usr/bin/env python3
"""Release tooling for the proofworks workspace (GAPS.md §G4). Standard library only.

    python3 scripts/release.py check            manifest lint + `cargo publish --dry-run` of every crate
    python3 scripts/release.py names            which package names are already taken on crates.io
    python3 scripts/release.py smoke  TARGET    run every built binary once (`--help`, empty stdin)
    python3 scripts/release.py bundle TARGET VERSION OUTDIR
                                                one archive with every binary for TARGET, plus .sha256
    python3 scripts/release.py notes  VERSION   Markdown release notes (tool table) on stdout

`check` is what `make publish-check` runs. Every crate still carries `publish = false`: that
line is the latch that keeps an accidental `cargo publish` from going out before the naming
decision in GAPS.md §G4/§G9 is made. `cargo publish --dry-run` refuses latched crates, so the
check copies the tracked workspace to target/publish-check/ws, drops the latch there, and runs
the real dry run (package, then build each package from its own tarball).

That copy is also where a real publish starts. proofkit compiles the command lines of its
sibling crates from their own files, which no package of proofkit made in the repository would
hold; the copy has them inside proofkit. After the dry run the crates latched in the repository
are latched in the copy again, so `cargo publish` refuses them there too. Lifting the latch in
the repository and running the check again is the only step left between a green check and a
real publish.
"""

from __future__ import annotations

import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tarfile
import time
import urllib.error
import urllib.request
import zipfile
from collections.abc import Iterator
from contextlib import contextmanager
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
REPO_URL = "https://github.com/Perdume/proofworks"
LICENSE_FILES = ("LICENSE-MIT", "LICENSE-APACHE")
CRATE_SIZE_LIMIT = 10 * 1024 * 1024  # crates.io rejects .crate files above 10 MiB
KEYWORD_RE = re.compile(r"[A-Za-z][A-Za-z0-9_+-]{0,19}")  # crates.io keyword rule

# crates.io category slugs (https://crates.io/api/v1/category_slugs, 2026-12-09).
CATEGORIES = set("""
accessibility aerospace aerospace::drones aerospace::protocols aerospace::simulation
aerospace::space-protocols aerospace::unmanned-aerial-vehicles algorithms api-bindings
artificial-intelligence asynchronous authentication automotive caching command-line-interface
command-line-utilities compilers compression computer-vision concurrency config cryptography
cryptography::cryptocurrencies data-structures database database-implementations date-and-time
development-tools development-tools::build-utils development-tools::cargo-plugins
development-tools::debugging development-tools::ffi development-tools::procedural-macro-helpers
development-tools::profiling development-tools::testing email embedded emulators encoding
external-ffi-bindings filesystem finance game-development game-engines games graphics gui
hardware-support internationalization localization mathematics memory-management multimedia
multimedia::audio multimedia::encoding multimedia::images multimedia::video network-programming
no-std no-std::no-alloc os os::android-apis os::freebsd-apis os::linux-apis os::macos-apis
os::unix-apis os::windows-apis parser-implementations parsing rendering rendering::data-formats
rendering::engine rendering::graphics-api rust-patterns science science::bioinformatics
science::bioinformatics::genomics science::bioinformatics::proteomics
science::bioinformatics::sequence-analysis science::computational-biology
science::computational-biology::structural-modeling science::computational-biology::systems-biology
science::computational-chemistry science::computational-chemistry::cheminformatics
science::computational-chemistry::electronic-structure
science::computational-chemistry::molecular-simulation science::geo science::materials
science::neuroscience science::quantum-computing science::robotics security simulation
template-engine text-editors text-processing value-formatting virtualization visualization wasm
web-programming web-programming::http-client web-programming::http-server
web-programming::websocket
""".split())


def die(msg: str) -> None:
    print(msg, file=sys.stderr)
    sys.exit(1)


def metadata(cwd: Path = ROOT) -> dict:
    out = subprocess.run(
        ["cargo", "metadata", "--no-deps", "--format-version", "1"],
        cwd=cwd, check=True, capture_output=True, text=True, encoding="utf-8",
    ).stdout
    return json.loads(out)


def packages(cwd: Path = ROOT) -> list[dict]:
    return sorted(metadata(cwd)["packages"], key=lambda p: p["name"])


def binaries() -> list[tuple[str, dict]]:
    """(binary name, package) for every bin target in the workspace, sorted by binary name."""
    bins = [(t["name"], p) for p in packages() for t in p["targets"] if "bin" in t["kind"]]
    return sorted(bins, key=lambda b: b[0])


# ---------------------------------------------------------------------------------------------
# check


def lint(pkgs: list[dict]) -> list[str]:
    """Every problem that would stop a crates.io publish or leave a crate page incomplete."""
    errors: list[str] = []
    for p in pkgs:
        name, crate_dir = p["name"], Path(p["manifest_path"]).parent

        def err(msg: str) -> None:
            errors.append(f"{name}: {msg}")

        for field in ("description", "license", "repository", "homepage", "rust_version"):
            if not p.get(field):
                err(f"missing `{field.replace('_', '-')}`")
        if p.get("license_file"):
            err("set `license` (SPDX), not `license-file`")
        if not p.get("readme") or not (crate_dir / p["readme"]).is_file():
            err("no README.md (crates.io shows it as the crate page)")
        for lic in LICENSE_FILES:
            if not (crate_dir / lic).is_file():
                err(f"no {lic}; fix: ln -s ../../{lic} crates/{crate_dir.name}/{lic}")

        kws = p.get("keywords") or []
        if not 1 <= len(kws) <= 5:
            err(f"needs 1 to 5 keywords, has {len(kws)}")
        for k in kws:
            if not KEYWORD_RE.fullmatch(k):
                err(f"keyword {k!r} breaks the crates.io rule (ASCII, starts with a letter, <= 20 chars)")
        cats = p.get("categories") or []
        if not 1 <= len(cats) <= 5:
            err(f"needs 1 to 5 categories, has {len(cats)}")
        for c in cats:
            if c not in CATEGORIES:
                err(f"category {c!r} is not a crates.io category slug")

        for d in p["dependencies"]:
            if d.get("path") and d["kind"] in (None, "build") and d["req"] == "*":
                err(f"path dependency `{d['name']}` needs a `version` to publish")
    return errors


def tracked_files() -> list[str]:
    """Files git would commit (tracked + untracked-but-not-ignored) under the published paths."""
    out = subprocess.run(
        ["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard", "--",
         "Cargo.toml", *LICENSE_FILES, "crates"],
        cwd=ROOT, check=True, capture_output=True,
    ).stdout
    return sorted({f for f in out.decode().split("\0") if f and os.path.lexists(ROOT / f)})


def forget_earlier_run(target: Path, pkgs: list[dict]) -> int:
    """Remove what an earlier dry run on this machine left that cargo would trust as current.

    `cargo publish --dry-run --workspace` builds every crate against its workspace dependencies
    as registry packages of a local registry, all at version 0.1.0. Cargo treats a registry
    package of a given version as immutable: it reuses the copy unpacked under
    $CARGO_HOME/registry/src/-<hash>/<name>-<version> (a registry without a host name gets the
    leading `-`) and the library compiled from it under the target dir, without looking at the
    new tarball. So on a machine that ran the check before, a crate was built against its
    dependencies as they were at that first run, and anything added since was "not found".
    Returns how many unpacked copies were dropped.
    """
    shutil.rmtree(target / "debug", ignore_errors=True)
    home = Path(os.environ.get("CARGO_HOME") or Path.home() / ".cargo")
    ours = {f"{p['name']}-{p['version']}" for p in pkgs}
    dropped = 0
    for registry in (home / "registry" / "src").glob("-*"):
        for unpacked in registry.iterdir():
            if unpacked.name in ours and unpacked.is_dir():
                shutil.rmtree(unpacked)
                dropped += 1
    return dropped


# In crates/proofkit/src/tools.rs: the source of a command line, in the crate it belongs to.
SIBLING_RE = re.compile(r'#\[path = "\.\./\.\./([\w-]+)/(src/[^"]+\.rs)"\]')
# What reads another file into a Rust source: `mod x;`, with or without a `#[path = "..."]`, and
# `include!`, `include_str!` and `include_bytes!`.
READS_RE = re.compile(r"""(?mx)
      ^[ \t]* (?P<attributes> (?: \#\[ [^\]]* \] \s* )*) (?: pub (?: \( [^)]* \) )? \s+ )? mod \s+ (?P<module>\w+) \s* ;
    | \b include (?: _str | _bytes )? ! \s* \( (?P<argument> [^)]*) \)""")


def read_into(source: Path, modules: Path) -> Iterator[tuple[Path, Path]]:
    """Every file the Rust file `source` reads into itself, and the folder of that file's own modules.

    `modules` is that folder for `source`: where a `mod x;` without a path looks for x.rs or
    x/mod.rs. It is the file's own folder for a main.rs, a mod.rs and a file a `#[path]` names.
    """
    for m in READS_RE.finditer(source.read_text(encoding="utf-8")):
        if m["module"]:
            named = re.search(r'#\[path\s*=\s*"([^"]+)"', m["attributes"])
            if named:
                file = source.parent / named[1]
                yield file, file.parent
            else:
                file, inner = modules / f"{m['module']}.rs", modules / m["module"]
                yield (file if file.is_file() else inner / "mod.rs"), inner
        else:
            literal = re.fullmatch(r'\s*"([^"\\]+)"\s*,?\s*', m["argument"])
            if not literal:
                die(f"publish-check: FAIL ({source}: cannot tell which file `{m[0]}` reads)")
            file = source.parent / literal[1]
            yield file, file.parent


def copy_siblings_in(crates: Path) -> int:
    """Give proofkit, in the copied `crates` folder, the files it compiles from its sibling crates.

    crates/proofkit/src/tools.rs compiles the command lines of this workspace from the crates they
    belong to (`#[path = "../../<crate>/src/bin/<tool>.rs"]`). A package holds only what is under
    its own folder, so each of those files, and each file it reads in turn, is copied to
    src/tools/<crate>/ under the path it has in its crate, where the relative paths between them
    still hold, and tools.rs names the copies. Returns the number of files.
    """
    src = crates / "proofkit" / "src"
    tools = (src / "tools.rs").read_text(encoding="utf-8")
    for line in tools.splitlines():
        if re.match(r"\s*#\[\s*path\b", line) and not SIBLING_RE.fullmatch(line.strip()):
            die(f"publish-check: FAIL (proofkit/src/tools.rs: `{line.strip()}` is not "
                '`#[path = "../../<crate>/src/<file>.rs"]`)')
    todo = [(crates / crate / file, (crates / crate / file).parent) for crate, file in SIBLING_RE.findall(tools)]
    done = set()
    while todo:
        source, modules = todo.pop()
        rel = Path(os.path.relpath(source, crates))  # without the `..` of the paths that led here
        if rel in done:
            continue
        done.add(rel)
        if not source.is_file():
            die(f"publish-check: FAIL (proofkit compiles {rel.as_posix()}, which does not exist)")
        if source.suffix == ".rs":
            for file, inner in read_into(source, modules):
                if Path(os.path.relpath(file, crates)).parts[0] != rel.parts[0]:
                    die(f"publish-check: FAIL ({rel.as_posix()} reads {os.path.relpath(file, crates)}, "
                        "outside its crate: a package cannot hold it)")
                todo.append((file, inner))
        copy = src / "tools" / rel
        copy.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(source, copy)
    (src / "tools.rs").write_text(SIBLING_RE.sub(r'#[path = "tools/\1/\2"]', tools), encoding="utf-8")
    return len(done)


@contextmanager
def latch_lifted(manifests: list[Path]) -> Iterator[int]:
    """`publish = false` is out of `manifests` inside the `with`, and back in them after it.

    The copy they are in stays behind, and nobody should publish a latched crate from it. Gives
    the number of latched crates.
    """
    latched = {}
    for manifest in manifests:
        text = manifest.read_text(encoding="utf-8")
        lifted = re.sub(r"(?m)^publish = false\n", "", text)
        if lifted != text:
            latched[manifest] = text
            manifest.write_text(lifted, encoding="utf-8")
    try:
        yield len(latched)
    finally:
        for manifest, text in latched.items():
            manifest.write_text(text, encoding="utf-8")


def dry_run() -> None:
    base = ROOT / "target" / "publish-check"
    ws = base / "ws"
    shutil.rmtree(ws, ignore_errors=True)
    for rel in tracked_files():
        src, dst = ROOT / rel, ws / rel
        dst.parent.mkdir(parents=True, exist_ok=True)
        if src.is_symlink():
            os.symlink(os.readlink(src), dst)
        else:
            shutil.copy2(src, dst)
    copied = copy_siblings_in(ws / "crates")
    print(f"publish-check: {copied} files that proofkit compiles from other crates are copied into its "
          f"src/tools in {ws.relative_to(ROOT)}")

    env = dict(os.environ, CARGO_TARGET_DIR=str(base / "target"))
    dropped = forget_earlier_run(base / "target", packages())
    if dropped:
        print(f"publish-check: dropped {dropped} unpacked crate(s) and the builds left by an earlier run")
    pkg_dir = base / "target" / "package"
    for old in pkg_dir.rglob("*.crate"):
        old.unlink()
    cmd = ["cargo", "publish", "--dry-run", "--workspace", "--allow-dirty"]
    manifests = sorted(ws.glob("crates/*/Cargo.toml"))
    with latch_lifted(manifests) as latched:
        print(f"publish-check: {latched} of {len(manifests)} crates latched with `publish = false`; "
              f"latch lifted in {ws.relative_to(ROOT)}")
        print("publish-check: " + " ".join(cmd))
        passed = subprocess.run(cmd, cwd=ws, env=env).returncode == 0
    if not passed:
        die("publish-check: FAIL (cargo publish --dry-run)")

    # A multi-package dry run leaves the tarballs in package/tmp-crate (older cargo: package/).
    crates = sorted({c.name: c for c in pkg_dir.rglob("*.crate")}.values())
    if len(crates) != len(manifests):
        die(f"publish-check: FAIL (expected {len(manifests)} .crate files, found {len(crates)})")
    too_big = [c for c in crates if c.stat().st_size > CRATE_SIZE_LIMIT]
    for c in too_big:
        print(f"publish-check: {c.name} is {c.stat().st_size / 2**20:.1f} MiB (> 10 MiB)", file=sys.stderr)
    if too_big:
        die("publish-check: FAIL (package size)")
    biggest = max(crates, key=lambda c: c.stat().st_size)
    print(f"publish-check: {len(crates)} packages built from their own tarballs; "
          f"largest {biggest.name} {biggest.stat().st_size / 2**20:.2f} MiB of 10 MiB")
    print(f"publish-check: the copy to publish from (RELEASING.md) is {ws}; "
          f"{latched} crates are latched there as in the repository")


def cmd_check(_: list[str]) -> None:
    if subprocess.run([sys.executable, str(ROOT / "scripts" / "test_release.py")]).returncode != 0:
        die("publish-check: FAIL (scripts/test_release.py)")
    pkgs = packages()
    errors = lint(pkgs)
    for e in errors:
        print(f"publish-check: {e}", file=sys.stderr)
    if errors:
        die(f"publish-check: FAIL ({len(errors)} manifest problems)")
    print(f"publish-check: manifests of {len(pkgs)} crates are complete")
    dry_run()
    print("publish-check: PASS")


# ---------------------------------------------------------------------------------------------
# names


def cmd_names(_: list[str]) -> None:
    ua = os.environ.get("CRATES_IO_USER_AGENT", "crate-name-check/1.0")
    taken = 0
    print("| crate | crates.io | latest | what the existing crate is |")
    print("|---|---|---|---|")
    for i, p in enumerate(packages()):
        if i:
            time.sleep(1)  # crates.io asks API clients for at most one request per second
        req = urllib.request.Request(f"https://crates.io/api/v1/crates/{p['name']}", headers={"User-Agent": ua})
        try:
            with urllib.request.urlopen(req, timeout=20) as r:
                c = json.load(r)["crate"]
        except urllib.error.HTTPError as e:
            if e.code != 404:
                die(f"names: {p['name']}: HTTP {e.code}")
            print(f"| {p['name']} | free | | |")
            continue
        taken += 1
        desc = " ".join((c.get("description") or "").split())[:70].replace("|", "/")
        print(f"| {p['name']} | **taken** | {c['max_version']} | {desc} |")
    print(f"\n{taken} of {len(packages())} names are taken.")


# ---------------------------------------------------------------------------------------------
# smoke / bundle / notes


def exe(target: str) -> str:
    return ".exe" if "windows" in target else ""


def built(target: str, name: str) -> Path:
    path = ROOT / "target" / target / "release" / (name + exe(target))
    if not path.is_file():
        die(f"{path} is missing; build first: cargo build --release --workspace --bins --target {target}")
    return path


def cmd_smoke(args: list[str]) -> None:
    """Every binary must start and exit on its own: a loader error, a crash or a hang fails."""
    target = args[0]
    bad = []
    for name, _ in binaries():
        try:
            rc = subprocess.run([str(built(target, name)), "--help"], stdin=subprocess.DEVNULL,
                                capture_output=True, timeout=20).returncode
        except subprocess.TimeoutExpired:
            rc = "timeout"
        except OSError as e:
            rc = f"exec error {e.errno}"
        crashed = not isinstance(rc, int) or rc < 0 or rc in (126, 127) or rc >= 0xC0000000
        print(f"smoke: {name:14} --help -> {rc}{'  CRASH' if crashed else ''}")
        if crashed:
            bad.append(name)
    if bad:
        die(f"smoke: FAIL {bad}")
    print(f"smoke: {len(binaries())} binaries start and exit on {target}")


def sha256(path: Path) -> str:
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def tool_rows() -> list[tuple[str, str, str]]:
    return [(name, p["name"], " ".join(p["description"].split())) for name, p in binaries()]


def cmd_bundle(args: list[str]) -> None:
    target, version, outdir = args
    stem = f"proofworks-{version}-{target}"
    out = Path(outdir).resolve()
    stage = out / stem
    shutil.rmtree(stage, ignore_errors=True)
    stage.mkdir(parents=True)
    rows = tool_rows()
    for name, _, _ in rows:
        shutil.copy2(built(target, name), stage / (name + exe(target)))
    for lic in LICENSE_FILES:
        shutil.copy2(ROOT / lic, stage / lic)
    width = max(len(n) for n, _, _ in rows)
    readme = [f"proofworks {version} for {target}", "",
              "Zero-dependency command line tools. Put this folder on your PATH, or copy the",
              "tools you want into a folder that is. Each tool prints its usage with --help.",
              f"Documentation and source: {REPO_URL}", "",
              "`base32` has the same name as the GNU coreutils tool: put this folder after /usr/bin",
              "on PATH, or rename it, if you also use the coreutils one.", "",
              "Licensed under either of MIT (LICENSE-MIT) or Apache-2.0 (LICENSE-APACHE) at your option.", ""]
    readme += [f"{n:<{width}}  {d}" for n, _, d in rows]
    (stage / "README.txt").write_text("\n".join(readme) + "\n", encoding="utf-8")

    if "windows" in target:
        archive = out / f"{stem}.zip"
        with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as z:
            for f in sorted(stage.iterdir()):
                z.write(f, f"{stem}/{f.name}")
    else:
        archive = out / f"{stem}.tar.gz"

        def norm(ti: tarfile.TarInfo) -> tarfile.TarInfo:
            ti.uid = ti.gid = 0
            ti.uname = ti.gname = ""
            ti.mode = 0o755 if ti.isdir() or (stage / Path(ti.name).name).stat().st_mode & 0o111 else 0o644
            return ti

        with tarfile.open(archive, "w:gz", compresslevel=9) as t:
            t.add(stage, arcname=stem, filter=norm)
    (out / f"{archive.name}.sha256").write_text(f"{sha256(archive)}  {archive.name}\n")
    shutil.rmtree(stage)
    print(f"bundle: {archive} ({archive.stat().st_size / 2**20:.1f} MiB, {len(rows)} tools)")


def cmd_notes(args: list[str]) -> None:
    version = args[0]
    rows = tool_rows()
    print(f"""Prebuilt, statically linked command line tools from proofworks {version}: {len(rows)} tools, no runtime dependencies.

| Platform | Archive |
|---|---|
| Linux x86_64 (static, musl) | `proofworks-{version}-x86_64-unknown-linux-musl.tar.gz` |
| Linux arm64 (static, musl) | `proofworks-{version}-aarch64-unknown-linux-musl.tar.gz` |
| macOS Apple silicon | `proofworks-{version}-aarch64-apple-darwin.tar.gz` |
| macOS Intel | `proofworks-{version}-x86_64-apple-darwin.tar.gz` |
| Windows x86_64 | `proofworks-{version}-x86_64-pc-windows-msvc.zip` |

Each archive holds every tool, `README.txt` and the licenses. `base32` has the same name as the GNU coreutils tool, so put the folder after `/usr/bin` on `PATH` if you use both. Check a download with `sha256sum -c SHA256SUMS --ignore-missing`. The macOS binaries are not notarized: if macOS refuses to open a tool, run `xattr -d com.apple.quarantine <tool>` once.

Library users: `cargo add <crate> --git {REPO_URL}`.

| Tool | Crate | What it does |
|---|---|---|""")
    for name, crate, desc in rows:
        print(f"| `{name}` | [{crate}]({REPO_URL}/tree/main/crates/{crate}) | {desc.replace('|', '/')} |")


COMMANDS = {"check": cmd_check, "names": cmd_names, "smoke": cmd_smoke, "bundle": cmd_bundle, "notes": cmd_notes}

if __name__ == "__main__":
    if len(sys.argv) < 2 or sys.argv[1] not in COMMANDS:
        die(__doc__)
    command, args = COMMANDS[sys.argv[1]], sys.argv[2:]
    arity = {"check": 0, "names": 0, "smoke": 1, "bundle": 3, "notes": 1}[sys.argv[1]]
    if len(args) != arity:
        die(__doc__)
    command(args)
