#!/usr/bin/env python3
"""Gate for the agent skills in skills/ and the Claude Code plugin files.

    python3 scripts/skills-check.py [--build] [--no-run] [-v] [SKILL ...]

Checks, for every skills/<name>/ (or only the named ones):

  frontmatter   SKILL.md starts with a `---` block; known keys only; `name` equals the
                directory, kebab-case, <= 64 chars, no "claude"/"anthropic"; `description`
                present, <= 1024 chars, no `<`/`>`, not written in first or second person
  body          <= 500 lines after the frontmatter
  links         every relative Markdown link in SKILL.md and reference/*.md resolves to a
                file inside the skill directory (so the skill still works when copied to
                ~/.claude/skills/); every reference/*.md is linked from SKILL.md
  install       a skill whose examples run a workspace binary names its install command
                (`cargo install --git https://github.com/Perdume/proofworks <crate>`)
  console       every ```console block in SKILL.md and reference/*.md is executed: `$ `
                lines are commands, the lines up to the next `$ ` line or the end of the
                block are the expected output (stdout and stderr together, as a terminal
                shows them; trailing spaces ignored; a line `...` stands for any number of
                lines). Each block runs in a fresh copy of fixtures/ with target/release
                first on PATH; commands of one block share that directory. Exit status is
                not compared: write `; echo "exit=$?"` to show it.
  evals         at least 3 test cases: case folders evals/<case>/ (the layout
                `claude plugin eval` reads: prompt.md and/or case.yaml, graders/*.md) and/or
                entries of the older evals/evals.json (skill-creator), checked for shape
  catalog       skills/README.md links every skill

and once for the repository: .claude-plugin/marketplace.json lists one plugin whose root is
skills/ (so an install copies the skills, not the whole workspace), skills/.claude-plugin/
plugin.json has the fields Claude Code needs and scans skills/, and every MCP server command
is a binary of this workspace.

--build   first `cargo build --release --bins -p <crate>` every crate whose binary a
          console block runs (`make skills` passes it)
--no-run  skip executing console blocks (static checks only)

Exit status: 0 all checks pass, 1 a check failed, 2 usage or environment error.
Standard library only.
"""

import difflib
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SKILLS = os.path.join(ROOT, "skills")
RELEASE = os.path.join(ROOT, "target", "release")
REPO_URL = "https://github.com/Perdume/proofworks"

# SKILL.md frontmatter keys Claude Code reads (code.claude.com/docs/en/skills,
# "Frontmatter reference"). Claude Code ignores unknown keys silently; the gate
# does not, so a typo such as `allowed_tools` is caught here.
SKILL_KEYS = {
    "name", "description", "when_to_use", "argument-hint", "arguments",
    "disable-model-invocation", "user-invocable", "allowed-tools", "disallowed-tools",
    "model", "effort", "context", "agent", "background", "hooks", "paths", "shell",
    "metadata", "license", "compatibility",
}
# prompt.md frontmatter keys `claude plugin eval` accepts (an unknown key is an
# error there): code.claude.com/docs/en/plugin-evals, "prompt.md frontmatter".
PROMPT_KEYS = {
    "schema_version", "name", "description", "tags", "plugins", "runs",
    "expected_outcome", "model", "max_turns", "timeout_seconds", "allowed_tools",
    "disallowed_tools", "append_system_prompt", "env",
}
CASE_KEYS = {
    "schema_version", "name", "description", "tags", "plugins", "runs",
    "expected_outcome", "execution", "context", "graders",
}
GRADER_TYPES = {"regex", "tool_used", "tool_order", "file_exists", "llm", "baseline"}
GRADER_REQUIRED = {"regex": ["pattern"], "tool_used": ["tool"], "tool_order": ["before", "after"],
                   "file_exists": ["path"], "baseline": ["baseline_file"]}
RESERVED_CASE_NAMES = {"results", "mocks", "node_modules", "files", "true", "false", "null"}
MIN_EVALS = 3
MAX_BODY_LINES = 500
COMMAND_TIMEOUT = 60

FIRST_OR_SECOND_PERSON = re.compile(r"^(I|I'm|I'll|I can|We|We'll|You|You'll|Your|My|Our|Let's)\b")
LINK = re.compile(r"(?<!!)\[[^\]]*\]\(([^)\s]+)(?:\s+\"[^\"]*\")?\)")
FENCE = re.compile(r"^(\s*)(`{3,}|~{3,})\s*([\w+-]*)\s*$")


class Report:
    def __init__(self, verbose):
        self.verbose = verbose
        self.failures = 0
        self.passes = 0

    def fail(self, where, message):
        self.failures += 1
        print(f"FAIL {where}: {message}")

    def ok(self, where, message):
        self.passes += 1
        if self.verbose:
            print(f"ok   {where}: {message}")


# ---------------------------------------------------------------------------
# A small YAML subset: what SKILL.md / prompt.md frontmatter and case.yaml use.
#   key: value          scalars (plain, 'single', "double"), true/false, integers
#   key: [a, b, "c"]    flow lists of scalars
#   key: | or key: >    block scalars (indented lines)
#   key:                followed by indented `- item` lines or an indented mapping
# Anything else is a parse error, which keeps skill authors inside what the gate
# (and a reviewer) can read with confidence.
# ---------------------------------------------------------------------------

class YamlError(Exception):
    pass


def _scalar(text):
    t = text.strip()
    if t == "":
        return ""
    if t[0] == '"':
        if not t.endswith('"') or len(t) < 2:
            raise YamlError(f"unterminated double-quoted string: {t}")
        try:
            return json.loads(t)
        except ValueError as e:
            raise YamlError(f"bad double-quoted string {t}: {e}")
    if t[0] == "'":
        if not t.endswith("'") or len(t) < 2:
            raise YamlError(f"unterminated single-quoted string: {t}")
        return t[1:-1].replace("''", "'")
    if t in ("true", "True"):
        return True
    if t in ("false", "False"):
        return False
    if re.fullmatch(r"-?\d+", t):
        return int(t)
    if t.startswith(("[", "{", "&", "*", "!", "|", ">", "%", "@", "`")):
        raise YamlError(f"unsupported YAML value: {t}")
    if " #" in t:
        t = t.split(" #", 1)[0].rstrip()
    if ": " in t:
        raise YamlError(f"plain scalar contains ': ' (quote it): {t}")
    return t


def _flow_list(text):
    inner = text.strip()[1:-1].strip()
    if not inner:
        return []
    items, cur, quote = [], "", None
    for ch in inner:
        if quote:
            cur += ch
            if ch == quote:
                quote = None
        elif ch in "\"'":
            quote = ch
            cur += ch
        elif ch == ",":
            items.append(_scalar(cur))
            cur = ""
        else:
            cur += ch
    if quote:
        raise YamlError(f"unterminated quote in list: {text}")
    items.append(_scalar(cur))
    return items


def parse_yaml(text):
    lines = text.split("\n")
    value, i = _parse_map(lines, 0, 0)
    while i < len(lines):
        if lines[i].strip() and not lines[i].lstrip().startswith("#"):
            raise YamlError(f"line {i + 1}: unexpected indentation: {lines[i]!r}")
        i += 1
    return value


def _indent(line):
    return len(line) - len(line.lstrip(" "))


def _parse_map(lines, i, indent):
    out = {}
    while i < len(lines):
        line = lines[i]
        if not line.strip() or line.lstrip().startswith("#"):
            i += 1
            continue
        if "\t" in line[: _indent(line) + 1]:
            raise YamlError(f"line {i + 1}: tab in indentation")
        ind = _indent(line)
        if ind < indent:
            break
        if ind > indent:
            raise YamlError(f"line {i + 1}: unexpected indentation: {line!r}")
        m = re.match(r"^([A-Za-z0-9_.-]+):(?:\s+(.*))?$", line.strip())
        if not m:
            raise YamlError(f"line {i + 1}: expected `key: value`: {line!r}")
        key, rest = m.group(1), (m.group(2) or "").strip()
        if key in out:
            raise YamlError(f"line {i + 1}: duplicate key `{key}`")
        i += 1
        if rest in ("|", ">", "|-", ">-", "|+", ">+"):
            block = []
            while i < len(lines) and (not lines[i].strip() or _indent(lines[i]) > indent):
                block.append(lines[i])
                i += 1
            while block and not block[-1].strip():
                block.pop()
            pad = min((_indent(b) for b in block if b.strip()), default=0)
            body = [b[pad:] for b in block]
            if rest.startswith(">"):
                text, para = [], []
                for b in body:
                    if b.strip():
                        para.append(b.strip())
                    else:
                        text.append(" ".join(para))
                        para = []
                text.append(" ".join(para))
                out[key] = "\n".join(t for t in text if t)
            else:
                out[key] = "\n".join(body)
            if not rest.endswith("-") and out[key]:
                out[key] += "\n"
        elif rest == "":
            nxt = i
            while nxt < len(lines) and (not lines[nxt].strip() or lines[nxt].lstrip().startswith("#")):
                nxt += 1
            if nxt < len(lines) and _indent(lines[nxt]) > indent:
                child = _indent(lines[nxt])
                if lines[nxt].strip().startswith("- "):
                    items = []
                    i = nxt
                    while i < len(lines) and (not lines[i].strip() or (_indent(lines[i]) == child and lines[i].strip().startswith("- "))):
                        if lines[i].strip():
                            items.append(_scalar(lines[i].strip()[2:]))
                        i += 1
                    out[key] = items
                else:
                    out[key], i = _parse_map(lines, nxt, child)
            else:
                out[key] = None
        elif rest.startswith("["):
            if not rest.endswith("]"):
                raise YamlError(f"line {i}: flow list must close on the same line")
            out[key] = _flow_list(rest)
        else:
            out[key] = _scalar(rest)
    return out, i


def split_frontmatter(text):
    """Return (frontmatter text or None, body text, body's first line number)."""
    lines = text.split("\n")
    if not lines or lines[0].rstrip() != "---":
        return None, text, 1
    for j in range(1, len(lines)):
        if lines[j].rstrip() == "---":
            return "\n".join(lines[1:j]), "\n".join(lines[j + 1:]), j + 2
    raise YamlError("frontmatter opened with `---` is never closed")


# ---------------------------------------------------------------------------
# Workspace binaries
# ---------------------------------------------------------------------------

def workspace_bins():
    """Map binary name -> crate (package) name, from `cargo metadata`."""
    try:
        out = subprocess.run(
            ["cargo", "metadata", "--no-deps", "--format-version", "1", "--offline"],
            cwd=ROOT, capture_output=True, text=True, check=True,
        ).stdout
    except (OSError, subprocess.CalledProcessError) as e:
        detail = getattr(e, "stderr", "") or str(e)
        raise SystemExit(f"skills-check: cargo metadata failed (is Rust installed?): {detail.strip()}")
    bins = {}
    for pkg in json.loads(out)["packages"]:
        for target in pkg["targets"]:
            if "bin" in target["kind"]:
                bins[target["name"]] = pkg["name"]
    return bins


WORD = re.compile(r"[A-Za-z0-9_][A-Za-z0-9_.-]*")


def bins_in(command, bins):
    """Workspace binaries a shell command line may run (any word equal to a bin name).

    A word right after `proofkit` is a proofkit subcommand: `proofkit globdiff`
    runs globdiff inside the proofkit binary (crates/proofkit/src/tools.rs), so
    it needs proofkit installed, not globdiff. A word right after `import` or
    `from` is a module in inline Python (`python3 -c 'import shlex'`)."""
    used = set()
    prev = None
    for m in WORD.finditer(command):
        w = m.group(0)
        after = prev.group(0) if prev is not None and not command[prev.end():m.start()].strip() else None
        if w in bins and after not in ("proofkit", "import", "from"):
            used.add(w)
        prev = m
    return used


# ---------------------------------------------------------------------------
# Markdown: console blocks and links
# ---------------------------------------------------------------------------

class Example:
    def __init__(self, path, line, command):
        self.path, self.line, self.command = path, line, command
        self.expected = []


def console_blocks(path):
    """Yield (block start line, [Example]) for each ```console block of a file."""
    with open(path, encoding="utf-8") as f:
        lines = f.read().split("\n")
    i = 0
    while i < len(lines):
        m = FENCE.match(lines[i])
        if not m:
            i += 1
            continue
        indent, fence, lang = m.group(1), m.group(2), m.group(3)
        start = i + 1
        i += 1
        body = []
        while i < len(lines):
            close = FENCE.match(lines[i])
            if close and close.group(2)[0] == fence[0] and len(close.group(2)) >= len(fence) and not close.group(3):
                break
            body.append((i + 1, lines[i][len(indent):] if lines[i].startswith(indent) else lines[i].lstrip()))
            i += 1
        i += 1
        if lang != "console":
            continue
        examples = []
        cont = False
        for lineno, text in body:
            if cont:
                examples[-1].command += "\n" + text
                cont = text.endswith("\\")
            elif text.startswith("$ ") or text == "$":
                examples.append(Example(path, lineno, text[2:]))
                cont = text.endswith("\\")
            elif examples:
                examples[-1].expected.append(text)
            elif text.strip():
                raise ValueError(f"{path}:{lineno}: console block text before the first `$ ` command")
        while examples and examples[-1].expected and not examples[-1].expected[-1].strip():
            examples[-1].expected.pop()
        yield start, examples


def markdown_links(path):
    """Yield (line number, target) for every Markdown link outside code fences."""
    with open(path, encoding="utf-8") as f:
        lines = f.read().split("\n")
    fence = None
    for n, line in enumerate(lines, 1):
        m = FENCE.match(line)
        if m:
            if fence is None:
                fence = m.group(2)[0]
            elif m.group(2)[0] == fence and not m.group(3):
                fence = None
            continue
        if fence:
            continue
        stripped = re.sub(r"`[^`]*`", "", line)
        for lm in LINK.finditer(stripped):
            yield n, lm.group(1)


def heading_anchors(path):
    """GitHub-style anchors of the Markdown headings of a file (outside code fences)."""
    with open(path, encoding="utf-8") as f:
        lines = f.read().split("\n")
    anchors, seen, fence = set(), {}, None
    for line in lines:
        m = FENCE.match(line)
        if m:
            if fence is None:
                fence = m.group(2)[0]
            elif m.group(2)[0] == fence and not m.group(3):
                fence = None
            continue
        h = None if fence else re.match(r"^#{1,6}\s+(.*?)\s*#*\s*$", line)
        if h:
            slug = re.sub(r"[^\w\- ]", "", h.group(1).strip().lower()).replace(" ", "-")
            k = seen.get(slug, 0)
            seen[slug] = k + 1
            anchors.add(slug if k == 0 else f"{slug}-{k}")
    return anchors


def match_output(expected, actual):
    """Expected lines (with `...` wildcards) against actual lines, trailing spaces ignored."""
    exp = [e.rstrip() for e in expected]
    act = [a.rstrip() for a in actual]
    memo = {}

    def go(i, j):
        if (i, j) in memo:
            return memo[(i, j)]
        if i == len(exp):
            r = j == len(act)
        elif exp[i] == "...":
            r = any(go(i + 1, k) for k in range(j, len(act) + 1))
        else:
            r = j < len(act) and exp[i] == act[j] and go(i + 1, j + 1)
        memo[(i, j)] = r
        return r

    sys.setrecursionlimit(max(10000, 4 * (len(exp) + len(act))))
    return go(0, 0)


# ---------------------------------------------------------------------------
# Checks
# ---------------------------------------------------------------------------

def rel(path):
    return os.path.relpath(path, ROOT)


def check_frontmatter(skill, path, rep):
    with open(path, encoding="utf-8") as f:
        text = f.read()
    where = rel(path)
    try:
        fm_text, body, _ = split_frontmatter(text)
    except YamlError as e:
        rep.fail(where, str(e))
        return None, ""
    if fm_text is None:
        rep.fail(where, "SKILL.md must start with a `---` frontmatter block on line 1")
        return None, text
    try:
        fm = parse_yaml(fm_text)
    except YamlError as e:
        rep.fail(where, f"frontmatter: {e}")
        return None, body
    unknown = sorted(set(fm) - SKILL_KEYS)
    if unknown:
        rep.fail(where, f"unknown frontmatter key(s) {unknown}; Claude Code would ignore them silently")
    name = fm.get("name")
    if name != skill:
        rep.fail(where, f"name `{name}` must equal the directory name `{skill}`")
    if not isinstance(name, str) or not re.fullmatch(r"[a-z0-9]+(-[a-z0-9]+)*", name or "") or len(name) > 64:
        rep.fail(where, "name must be kebab-case (a-z, 0-9, single hyphens), at most 64 characters")
    elif re.search(r"claude|anthropic", name):
        rep.fail(where, "name must not contain `claude` or `anthropic`")
    desc = fm.get("description")
    if not isinstance(desc, str) or not desc.strip():
        rep.fail(where, "description is required: it is how Claude decides to load the skill")
    else:
        if len(desc) > 1024:
            rep.fail(where, f"description is {len(desc)} characters; the limit is 1024")
        if "<" in desc or ">" in desc:
            rep.fail(where, "description must not contain `<` or `>`")
        if FIRST_OR_SECOND_PERSON.match(desc.strip()):
            rep.fail(where, "description must be written in the third person (it is injected into the system prompt)")
        combined = len(desc) + len(fm.get("when_to_use") or "")
        if combined > 1536:
            rep.fail(where, f"description + when_to_use is {combined} characters; Claude Code truncates at 1536")
    rep.ok(where, "frontmatter")
    return fm, body


def check_links(skill_dir, files, rep):
    skill_real = os.path.realpath(skill_dir)
    linked = set()
    for path in files:
        for n, target in markdown_links(path):
            if re.match(r"^[a-z][a-z0-9+.-]*:", target, re.I) or target.startswith("#"):
                continue
            target_path, _, anchor = target.partition("#")
            resolved = os.path.realpath(os.path.join(os.path.dirname(path), target_path))
            where = f"{rel(path)}:{n}"
            if not (resolved == skill_real or resolved.startswith(skill_real + os.sep)):
                rep.fail(where, f"link `{target}` leaves the skill directory; it breaks when the skill is "
                                f"copied to ~/.claude/skills/ (link to {REPO_URL}/blob/main/... instead)")
            elif not os.path.exists(resolved):
                rep.fail(where, f"link `{target}` points to a missing file")
            elif anchor and resolved.endswith(".md") and anchor not in heading_anchors(resolved):
                rep.fail(where, f"link `{target}`: no heading with anchor `#{anchor}` in {os.path.basename(resolved)}")
            else:
                linked.add(resolved)
                rep.ok(where, f"link {target}")
        for n, target in markdown_links(path):
            if target.startswith("#") and target[1:] not in heading_anchors(path):
                rep.fail(f"{rel(path)}:{n}", f"link `{target}`: no heading with that anchor in this file")
    ref_dir = os.path.join(skill_dir, "reference")
    if os.path.isdir(ref_dir):
        for name in sorted(os.listdir(ref_dir)):
            p = os.path.realpath(os.path.join(ref_dir, name))
            if name.endswith(".md") and p not in linked:
                rep.fail(rel(p), "not linked from SKILL.md, so Claude never finds it")


def collect_examples(files, rep):
    blocks = []
    for path in files:
        try:
            for start, examples in console_blocks(path):
                if not examples:
                    rep.fail(f"{rel(path)}:{start}", "empty console block")
                    continue
                blocks.append((path, start, examples))
        except ValueError as e:
            rep.fail(rel(path), str(e))
    return blocks


def run_block(skill_dir, path, start, examples, rep):
    tmp = tempfile.mkdtemp(prefix="skills-check-")
    try:
        work, home = os.path.join(tmp, "work"), os.path.join(tmp, "home")
        fixtures = os.path.join(skill_dir, "fixtures")
        if os.path.isdir(fixtures):
            shutil.copytree(fixtures, work, symlinks=True)
        else:
            os.makedirs(work)
        os.makedirs(home)
        env = {
            "PATH": RELEASE + os.pathsep + os.environ.get("PATH", "/usr/bin:/bin"),
            "HOME": home,
            "TZ": "UTC",
            "LANG": "C.UTF-8",
            "LC_ALL": "C.UTF-8",
            "TERM": "dumb",
            "NO_COLOR": "1",
            "CLAUDE_PROJECT_DIR": work,
            "GIT_CONFIG_NOSYSTEM": "1",
            "GIT_AUTHOR_NAME": "skills-check",
            "GIT_AUTHOR_EMAIL": "skills-check@example.invalid",
            "GIT_AUTHOR_DATE": "2026-01-01T00:00:00Z",
            "GIT_COMMITTER_NAME": "skills-check",
            "GIT_COMMITTER_EMAIL": "skills-check@example.invalid",
            "GIT_COMMITTER_DATE": "2026-01-01T00:00:00Z",
        }
        for key in ("TZDIR", "SYSTEMROOT"):
            if key in os.environ:
                env[key] = os.environ[key]
        for ex in examples:
            where = f"{rel(path)}:{ex.line}"
            try:
                proc = subprocess.run(
                    ["bash", "--noprofile", "--norc", "-c", ex.command],
                    cwd=work, env=env, stdin=subprocess.DEVNULL,
                    stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=COMMAND_TIMEOUT,
                )
            except subprocess.TimeoutExpired:
                rep.fail(where, f"`{ex.command}` did not finish in {COMMAND_TIMEOUT} s")
                continue
            actual = proc.stdout.decode("utf-8", errors="replace").split("\n")
            if actual and actual[-1] == "":
                actual.pop()
            if match_output(ex.expected, actual):
                rep.ok(where, f"$ {ex.command}")
            else:
                diff = "\n".join(difflib.unified_diff(
                    [e.rstrip() for e in ex.expected], [a.rstrip() for a in actual],
                    "expected (in the skill)", "actual", lineterm=""))
                rep.fail(where, f"output of `$ {ex.command}` differs (exit status {proc.returncode}):\n{diff}")
    finally:
        shutil.rmtree(tmp, ignore_errors=True)


def read_json(path, rep):
    try:
        with open(path, encoding="utf-8") as f:
            return json.load(f)
    except (OSError, ValueError) as e:
        rep.fail(rel(path), f"not valid JSON: {e}")
        return None


def check_case(case_dir, skill, rep):
    name = os.path.basename(case_dir)
    where = rel(case_dir)
    if not re.fullmatch(r"[a-z][a-z0-9-]*", name) or name in RESERVED_CASE_NAMES:
        rep.fail(where, "case name must be lowercase letters, digits and hyphens, start with a letter, "
                        f"and not be one of {sorted(RESERVED_CASE_NAMES)}")
    prompt_path = os.path.join(case_dir, "prompt.md")
    case_path = os.path.join(case_dir, "case.yaml")
    prompt = ""
    if os.path.isfile(prompt_path):
        with open(prompt_path, encoding="utf-8") as f:
            text = f.read()
        try:
            fm_text, prompt, _ = split_frontmatter(text)
            fm = parse_yaml(fm_text) if fm_text is not None else {}
            unknown = sorted(set(fm) - PROMPT_KEYS)
            if unknown:
                rep.fail(rel(prompt_path), f"unknown frontmatter key(s) {unknown}; `claude plugin eval` rejects them")
            if "name" in fm and fm["name"] != name:
                rep.fail(rel(prompt_path), f"name `{fm['name']}` differs from the folder `{name}`")
        except YamlError as e:
            rep.fail(rel(prompt_path), f"frontmatter: {e}")
    if os.path.isfile(case_path):
        with open(case_path, encoding="utf-8") as f:
            text = f.read()
        try:
            case = parse_yaml(text)
            if not re.search(r"^schema_version:\s*[\"']1\.1[\"']\s*$", text, re.M):
                rep.fail(rel(case_path), 'needs `schema_version: "1.1"` (quoted)')
            if case.get("name") != name:
                rep.fail(rel(case_path), f"name must be the folder name `{name}`")
            unknown = sorted(set(case) - CASE_KEYS)
            if unknown:
                rep.fail(rel(case_path), f"unknown key(s) {unknown}")
            exec_prompt = (case.get("execution") or {}).get("prompt") if isinstance(case.get("execution"), dict) else None
            prompt = prompt or exec_prompt or ""
        except YamlError as e:
            rep.fail(rel(case_path), str(e))
    if not prompt.strip():
        rep.fail(where, "no prompt: write it as the body of prompt.md")
    graders_dir = os.path.join(case_dir, "graders")
    graders = sorted(g for g in os.listdir(graders_dir) if g.endswith(".md")) if os.path.isdir(graders_dir) else []
    if not graders:
        rep.fail(where, "needs at least one graders/*.md (a case without graders fails to load)")
    for g in graders:
        gpath = os.path.join(graders_dir, g)
        with open(gpath, encoding="utf-8") as f:
            text = f.read()
        try:
            fm_text, body, _ = split_frontmatter(text)
            if fm_text is None:
                rep.fail(rel(gpath), "needs a frontmatter block with `type` (the CLI ignores the file otherwise)")
                continue
            fm = parse_yaml(fm_text)
        except YamlError as e:
            rep.fail(rel(gpath), f"frontmatter: {e}")
            continue
        gtype = fm.get("type")
        if gtype not in GRADER_TYPES:
            rep.fail(rel(gpath), f"type must be one of {sorted(GRADER_TYPES)}")
            continue
        for key in GRADER_REQUIRED.get(gtype, []):
            if key not in fm:
                rep.fail(rel(gpath), f"`{gtype}` grader needs `{key}`")
        if gtype == "llm" and not body.strip() and not fm.get("criteria"):
            rep.fail(rel(gpath), "llm grader needs the rubric as its body")
        if gtype == "tool_used" and fm.get("input_match"):
            try:
                re.compile(fm["input_match"])
            except re.error as e:
                rep.fail(rel(gpath), f"input_match is not a valid regex: {e}")
    rep.ok(where, "eval case")
    return 1


def check_evals_json(path, skill, skill_dir, rep):
    data = read_json(path, rep)
    if data is None:
        return 0
    where = rel(path)
    if not isinstance(data, dict) or not isinstance(data.get("evals"), list):
        rep.fail(where, 'expected {"skill_name": ..., "evals": [...]}')
        return 0
    if data.get("skill_name") not in (None, skill):
        rep.fail(where, f"skill_name `{data.get('skill_name')}` must be `{skill}`")
    count = 0
    for k, e in enumerate(data["evals"]):
        w = f"{where} evals[{k}]"
        if not isinstance(e, dict):
            rep.fail(w, "each eval must be an object")
            continue
        if not isinstance(e.get("prompt"), str) or not e["prompt"].strip():
            rep.fail(w, "prompt (non-empty string) is required")
            continue
        if "expected_output" in e and not isinstance(e["expected_output"], str):
            rep.fail(w, "expected_output must be a string")
        checks = e.get("expectations", e.get("assertions", []))
        if not isinstance(checks, list) or not all(isinstance(c, str) and c.strip() for c in checks):
            rep.fail(w, "expectations must be a list of non-empty strings")
        for fpath in e.get("files", []) or []:
            if not os.path.exists(os.path.join(skill_dir, fpath)):
                rep.fail(w, f"input file `{fpath}` does not exist (paths are relative to the skill root)")
        count += 1
    return count


def check_evals(skill, skill_dir, rep):
    evals = os.path.join(skill_dir, "evals")
    if not os.path.isdir(evals):
        rep.fail(rel(skill_dir), f"needs evals/ with at least {MIN_EVALS} test cases")
        return
    total = 0
    for name in sorted(os.listdir(evals)):
        p = os.path.join(evals, name)
        if os.path.isdir(p) and name not in ("results", "mocks", "files"):
            if os.path.isfile(os.path.join(p, "prompt.md")) or os.path.isfile(os.path.join(p, "case.yaml")):
                total += check_case(p, skill, rep)
            else:
                rep.fail(rel(p), "neither prompt.md nor case.yaml: not a test case")
    ej = os.path.join(evals, "evals.json")
    if os.path.isfile(ej):
        total += check_evals_json(ej, skill, skill_dir, rep)
    if total < MIN_EVALS:
        rep.fail(rel(evals), f"{total} test case(s); at least {MIN_EVALS} realistic user requests are required")


PLUGIN_SOURCE = "./skills"


def check_plugin(bins, rep):
    mpath = os.path.join(ROOT, ".claude-plugin", "marketplace.json")
    ppath = os.path.join(SKILLS, ".claude-plugin", "plugin.json")
    market = read_json(mpath, rep) if os.path.isfile(mpath) else rep.fail(rel(mpath), "missing")
    plugin = read_json(ppath, rep) if os.path.isfile(ppath) else rep.fail(rel(ppath), "missing")
    if not isinstance(market, dict) or not isinstance(plugin, dict):
        return
    ident = re.compile(r"[A-Za-z0-9][A-Za-z0-9._-]*")
    reserved = re.compile(r"^(claude|anthropic|anthropics|cc-plugin)-|^(claude|anthropic|anthropics|claude-code)$", re.I)
    if not ident.fullmatch(str(market.get("name", ""))) or ".." in str(market.get("name")):
        rep.fail(rel(mpath), "name: letters, digits, `.`, `_`, `-`, starting with a letter or digit")
    if not (isinstance(market.get("owner"), dict) and str(market["owner"].get("name", "")).strip()):
        rep.fail(rel(mpath), "owner.name is required")
    entries = market.get("plugins")
    if not isinstance(entries, list) or not entries:
        rep.fail(rel(mpath), "plugins must list at least one entry")
        return
    entry = next((e for e in entries if isinstance(e, dict) and str(e.get("source", "")).rstrip("/") == PLUGIN_SOURCE), None)
    if entry is None:
        rep.fail(rel(mpath), f"no plugin entry with source `{PLUGIN_SOURCE}` (the plugin root is skills/, so an "
                             "install copies the skills and not the whole workspace)")
        return
    pname = plugin.get("name")
    if entry.get("name") != pname:
        rep.fail(rel(mpath), f"entry name `{entry.get('name')}` must equal plugin.json name `{pname}`")
    if not isinstance(pname, str) or not re.fullmatch(r"[a-z0-9]+(-[a-z0-9]+)*", pname) or reserved.search(pname):
        rep.fail(rel(ppath), "name must be kebab-case and not pass as one of Anthropic's own plugins")
    for key in ("description", "author"):
        if not plugin.get(key):
            rep.fail(rel(ppath), f"`{key}` is missing (`claude plugin validate` warns)")
    scan = plugin.get("skills")
    scan = scan if isinstance(scan, list) else [scan]
    if not any(str(x).rstrip("/") in (".", "") for x in scan if x is not None):
        rep.fail(rel(ppath), 'needs "skills": "./" so the plugin loads skills/<name>/SKILL.md from its own root')
    servers = plugin.get("mcpServers") or {}
    if not isinstance(servers, dict):
        rep.fail(rel(ppath), "mcpServers: the gate expects an inline map")
        servers = {}
    for sname, conf in servers.items():
        cmd = (conf or {}).get("command", "")
        if cmd.startswith("${CLAUDE_PLUGIN_ROOT}/"):
            if not os.path.exists(os.path.join(ROOT, cmd[len("${CLAUDE_PLUGIN_ROOT}/"):])):
                rep.fail(rel(ppath), f"mcpServers.{sname}: `{cmd}` does not exist in the repository")
        elif cmd not in bins:
            rep.fail(rel(ppath), f"mcpServers.{sname}: `{cmd}` is not a binary of this workspace, "
                                 "so `cargo install --git` cannot provide it")
    rep.ok(rel(mpath), "plugin manifests")


def main(argv):
    args = [a for a in argv if not a.startswith("-")]
    flags = {a for a in argv if a.startswith("-")}
    unknown = flags - {"--build", "--no-run", "-v", "--verbose", "-h", "--help"}
    if "-h" in flags or "--help" in flags:
        print(__doc__.strip())
        return 0
    if unknown:
        print(f"skills-check: unknown option {sorted(unknown)[0]}\nTry 'scripts/skills-check.py --help'.", file=sys.stderr)
        return 2
    rep = Report("-v" in flags or "--verbose" in flags)
    if not os.path.isdir(SKILLS):
        print("skills-check: no skills/ directory", file=sys.stderr)
        return 2
    all_skills = sorted(d for d in os.listdir(SKILLS) if os.path.isdir(os.path.join(SKILLS, d)) and not d.startswith("."))
    for d in all_skills:
        if not os.path.isfile(os.path.join(SKILLS, d, "SKILL.md")):
            rep.fail(f"skills/{d}", "directory without SKILL.md")
    all_skills = [d for d in all_skills if os.path.isfile(os.path.join(SKILLS, d, "SKILL.md"))]
    chosen = args or all_skills
    missing = [s for s in chosen if s not in all_skills]
    if missing:
        print(f"skills-check: no skill named {missing[0]} (have: {', '.join(all_skills)})", file=sys.stderr)
        return 2

    bins = workspace_bins()
    check_plugin(bins, rep)
    readme = os.path.join(SKILLS, "README.md")
    catalog = open(readme, encoding="utf-8").read() if os.path.isfile(readme) else ""
    if not catalog:
        rep.fail("skills/README.md", "missing: the catalog of skills")

    plans = []
    for skill in chosen:
        skill_dir = os.path.join(SKILLS, skill)
        skill_md = os.path.join(skill_dir, "SKILL.md")
        fm, body = check_frontmatter(skill, skill_md, rep)
        n_body = len(body.rstrip("\n").split("\n"))
        if n_body > MAX_BODY_LINES:
            rep.fail(rel(skill_md), f"body is {n_body} lines; keep it under {MAX_BODY_LINES} and move detail to reference/")
        ref_dir = os.path.join(skill_dir, "reference")
        files = [skill_md] + sorted(
            os.path.join(ref_dir, f) for f in (os.listdir(ref_dir) if os.path.isdir(ref_dir) else []) if f.endswith(".md"))
        check_links(skill_dir, files, rep)
        blocks = collect_examples(files, rep)
        if not blocks:
            rep.fail(rel(skill_md), "no ```console example: a skill here proves its procedure by running it")
        used = set()
        for _, _, examples in blocks:
            for ex in examples:
                used |= bins_in(ex.command, bins)
        with open(skill_md, encoding="utf-8") as f:
            skill_text = f.read()
        for crate in sorted({bins[b] for b in used}):
            install = f"cargo install --git {REPO_URL} {crate}"
            if install not in skill_text:
                rep.fail(rel(skill_md), f"examples run `{crate}`; SKILL.md must give its install command: `{install}`")
        check_evals(skill, skill_dir, rep)
        if f"({skill}/SKILL.md)" not in catalog:
            rep.fail("skills/README.md", f"does not link `{skill}/SKILL.md`")
        plans.append((skill, skill_dir, blocks, used))

    run = "--no-run" not in flags
    if run:
        needed = sorted({bins[b] for _, _, _, used in plans for b in used})
        if "--build" in flags and needed:
            cmd = ["cargo", "build", "--release", "--bins"] + [x for c in needed for x in ("-p", c)]
            print("==> " + " ".join(cmd), flush=True)
            if subprocess.run(cmd, cwd=ROOT).returncode != 0:
                print("skills-check: cargo build failed", file=sys.stderr)
                return 2
        absent = sorted(b for _, _, _, used in plans for b in used if not os.path.isfile(os.path.join(RELEASE, b)))
        if absent:
            print(f"skills-check: target/release/{absent[0]} is missing; run `make skills` "
                  "(or pass --build)", file=sys.stderr)
            return 2
        for skill, skill_dir, blocks, _ in plans:
            n = sum(len(ex) for _, _, ex in blocks)
            before = rep.failures
            for path, start, examples in blocks:
                run_block(skill_dir, path, start, examples, rep)
            status = "ok" if rep.failures == before else "FAILED"
            print(f"==> {skill}: {n} console commands in {len(blocks)} blocks: {status}")

    print(f"skills-check: {len(chosen)} skill(s), {rep.passes} checks passed, {rep.failures} failed")
    return 1 if rep.failures else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
