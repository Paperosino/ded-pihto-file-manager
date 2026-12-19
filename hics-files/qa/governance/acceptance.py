#!/usr/bin/env python3
"""Independent acceptance for the governance packaging rule (REQ-ENG-012).

REQ-ENG-012: ``packaging/`` MUST NOT contain scripts that modify files outside
``$DESTDIR`` while a package is built.  The oracle reads the checkout only; it
builds nothing, executes nothing and writes no files.

* When ``packaging/`` is absent there are no packaging scripts, so the
  requirement holds; the script reports that fact as an explicit PASS.
* When ``packaging/`` exists, every script under it (recognised by extension,
  shebang or well-known packaging file name) is tokenised statically, without
  executing it.  Comments and backslash continuations are handled.
* Any creation, removal, move, copy/install destination, ownership or mode
  change, ``sed -i``, ``dd of=``, ``tar -C``, ``unzip -d``, redirection or
  ``cd``/``pushd`` into an absolute system path (``/usr``, ``/etc``, ``/opt``
  and the other system roots) that is not prefixed by
  ``$DESTDIR``/``${DESTDIR}``/``$(DESTDIR)`` is a FAIL.
* A script that performs any filesystem mutation must reference ``$DESTDIR``
  on a mutation target (the variable must appear outside comments); otherwise
  the ``packaging-destdir-required`` check fails.

Known limits of the static scan: paths assembled dynamically into variables
before ``rm``/``mv`` (e.g. ``for f in /etc/*; do rm "$f"; done``), mutation
verbs executed through an unrecognised interpreter (``python -c``, ``perl -e``)
and ``find -delete`` are not resolved.  The scan is conservative and reports
every explicit absolute write it can see.

``--root`` may point at another checkout.

Usage:  python3 -B qa/governance/acceptance.py [--root DIR] [--skip-self-test]
Exit:   0 every check passed, 1 at least one FAIL/GAP, 2 bad arguments.
"""
from __future__ import annotations

import argparse
import re
import sys
from pathlib import Path

IDS = ("REQ-ENG-012",)

# Absolute prefixes outside $DESTDIR that a packaging script must never mutate.
SYSTEM_ROOTS = (
    "/usr", "/etc", "/opt", "/bin", "/sbin", "/lib", "/lib64",
    "/var", "/boot", "/srv", "/root", "/home", "/dev", "/proc", "/sys", "/run",
)

DESTDIR_RE = re.compile(r"\$(?:DESTDIR\b|\{DESTDIR\}|\(DESTDIR\))")

MUTATE_ALL = {
    "rm", "rmdir", "mkdir", "touch", "chmod", "chown", "chgrp", "truncate",
    "tee", "unlink",
}
MUTATE_DEST = {"cp", "install", "ln", "rsync"}
WRAPPERS = {"sudo", "doas", "env", "command", "exec", "nohup", "time", "nice"}
SAFE_REDIRECT_TARGETS = {"/dev/null", "/dev/stdout", "/dev/stderr", "/dev/tty"}

SCRIPT_SUFFIXES = {
    ".sh", ".bash", ".dash", ".ksh", ".zsh", ".py", ".pl", ".rb", ".awk", ".sed",
}
SCRIPT_NAMES = {
    "PKGBUILD", "APKBUILD", "Makefile", "makefile", "GNUmakefile",
    "preinst", "postinst", "prerm", "postrm", "config", "rules",
}


class Report:
    def __init__(self) -> None:
        self.lines: list[tuple[str, str, str, str]] = []
        self.failures = 0
        self.passes = 0

    def pass_(self, rid: str, name: str, detail: str) -> None:
        self.passes += 1
        self.lines.append(("PASS", rid, name, detail))

    def fail(self, rid: str, name: str, detail: str) -> None:
        self.failures += 1
        self.lines.append(("FAIL", rid, name, detail))

    def check(self, rid: str, name: str, ok: bool, pass_detail: str,
              fail_detail: str) -> bool:
        if ok:
            self.pass_(rid, name, pass_detail)
        else:
            self.fail(rid, name, fail_detail)
        return ok

    def emit(self) -> int:
        for status, rid, name, detail in self.lines:
            print(f"{status} {rid} {name}: {detail}", flush=True)
        print(
            f"SUMMARY governance: {self.passes} PASS, {self.failures} FAIL/GAP; "
            f"{len(IDS)} ids covered",
            flush=True,
        )
        return 1 if self.failures else 0


# ---------------------------------------------------------------------------
# Shell tokenisation (static, never executes anything)
# ---------------------------------------------------------------------------

def logical_lines(text: str):
    """Yield (first_line_number, line) with backslash continuations joined."""
    lines = text.splitlines()
    i = 0
    while i < len(lines):
        start = i + 1
        buf = lines[i]
        while buf.endswith("\\") and i + 1 < len(lines):
            buf = buf[:-1] + " " + lines[i + 1].lstrip()
            i += 1
        yield start, buf
        i += 1


def tokenize_shell(line: str) -> list[tuple[str, str]]:
    """Split one logical shell line into ('word'|'op', value) tokens.

    Comments start at an unquoted '#' that begins a word, so a shebang and
    trailing comments are dropped.  Redirection operators are separate ops.
    """
    tokens: list[tuple[str, str]] = []
    word: list[str] = []
    in_word = False
    quote: str | None = None
    i, n = 0, len(line)
    while i < n:
        ch = line[i]
        if quote:
            if ch == "\\" and quote == '"' and i + 1 < n:
                word.append(line[i:i + 2])
                i += 2
                continue
            if ch == quote:
                quote = None
            word.append(ch)
            i += 1
            continue
        if ch in "'\"":
            quote = ch
            word.append(ch)
            in_word = True
            i += 1
            continue
        if ch == "\\" and i + 1 < n:
            word.append(line[i:i + 2])
            in_word = True
            i += 2
            continue
        if ch == "$" and i + 1 < n and line[i + 1] == "(":
            # Keep $(...) substitutions (e.g. Make's $(DESTDIR)) inside the word
            # instead of splitting the parentheses into separate operator tokens.
            depth, j = 0, i
            while j < n:
                if line[j] == "(":
                    depth += 1
                elif line[j] == ")":
                    depth -= 1
                    if depth == 0:
                        j += 1
                        break
                j += 1
            word.append(line[i:j])
            in_word = True
            i = j
            continue
        if ch == "#" and not in_word:
            break
        if ch.isspace():
            if in_word:
                tokens.append(("word", "".join(word)))
                word = []
                in_word = False
            i += 1
            continue
        if ch in ";&|<>()":
            if in_word:
                if "".join(word).isdigit() and ch in "<>":
                    word = []
                    in_word = False
                else:
                    tokens.append(("word", "".join(word)))
                    word = []
                    in_word = False
            two = line[i:i + 2]
            if two in ("&&", "||", ">>", "<<", ">&", "<&", ">|", "&>", ";;"):
                tokens.append(("op", two))
                i += 2
                continue
            tokens.append(("op", ch))
            i += 1
            continue
        word.append(ch)
        in_word = True
        i += 1
    if in_word:
        tokens.append(("word", "".join(word)))
    return tokens


def parse_segments(tokens: list[tuple[str, str]]):
    """Split tokens into (command words, redirection targets) segments."""
    segments: list[tuple[list[str], list[str]]] = []
    words: list[str] = []
    redirects: list[str] = []
    i, n = 0, len(tokens)
    while i < n:
        kind, value = tokens[i]
        if kind == "word":
            words.append(value)
            i += 1
            continue
        if value in (">", ">>", ">|", "&>", ">&"):
            if i + 1 < n and tokens[i + 1][0] == "word":
                redirects.append(tokens[i + 1][1])
                i += 2
            else:
                i += 1
            continue
        if value in ("<", "<<", "<&"):
            i += 2 if i + 1 < n and tokens[i + 1][0] == "word" else 1
            continue
        segments.append((words, redirects))
        words, redirects = [], []
        i += 1
    segments.append((words, redirects))
    return segments


def unquote(word: str) -> str:
    out: list[str] = []
    quote: str | None = None
    i, n = 0, len(word)
    while i < n:
        ch = word[i]
        if quote:
            if ch == "\\" and quote == '"' and i + 1 < n:
                out.append(word[i + 1])
                i += 2
                continue
            if ch == quote:
                quote = None
                i += 1
                continue
            out.append(ch)
            i += 1
            continue
        if ch in "'\"":
            quote = ch
            i += 1
            continue
        if ch == "\\" and i + 1 < n:
            out.append(word[i + 1])
            i += 2
            continue
        out.append(ch)
        i += 1
    return "".join(out)


def parse_options(args: list[str], short_values: set[str],
                  long_values: set[str] = frozenset()
                  ) -> tuple[list[str], dict[str, list[str]], set[str]]:
    """Return (positionals, option-values, flags) for a simple option list."""
    pos: list[str] = []
    values: dict[str, list[str]] = {}
    flags: set[str] = set()
    i, n = 0, len(args)
    end_options = False
    while i < n:
        raw = args[i]
        a = unquote(raw)
        if end_options:
            pos.append(raw)
            i += 1
            continue
        if a == "--":
            end_options = True
            i += 1
            continue
        if a.startswith("--"):
            name, eq, value = a.partition("=")
            flags.add(name)
            if eq:
                values.setdefault(name, []).append(value)
                i += 1
                continue
            if name in long_values:
                if i + 1 < n:
                    values.setdefault(name, []).append(unquote(args[i + 1]))
                    i += 2
                else:
                    i += 1
                continue
            i += 1
            continue
        if a.startswith("-") and len(a) > 1:
            j = 1
            while j < len(a):
                flag = "-" + a[j]
                flags.add(flag)
                if flag in short_values:
                    rest = a[j + 1:]
                    if rest:
                        values.setdefault(flag, []).append(rest)
                    elif i + 1 < n:
                        values.setdefault(flag, []).append(unquote(args[i + 1]))
                        i += 1
                    break
                j += 1
            i += 1
            continue
        pos.append(raw)
        i += 1
    return pos, values, flags


def is_system_path(value: str) -> bool:
    if value == "/":
        return True
    return any(value == root or value.startswith(root + "/")
               for root in SYSTEM_ROOTS)


def check_target(command: str, target: str, findings: list[tuple[int, str]],
                 state: dict) -> None:
    """Record a mutation target; fail absolute system paths outside $DESTDIR."""
    if not target:
        return
    state["mutates"] = True
    if DESTDIR_RE.match(target):
        state["uses_destdir"] = True
        return
    if is_system_path(target):
        findings.append(
            (state["line"], f"{command} writes outside $DESTDIR: {target}")
        )


def analyze_segment(words: list[str], redirects: list[str],
                    findings: list[tuple[int, str]], state: dict) -> None:
    for raw in redirects:
        target = unquote(raw)
        if not target or target.startswith("&"):
            continue
        if re.fullmatch(r"\d+|-", target):
            continue  # file-descriptor duplication, not a file write
        if target in SAFE_REDIRECT_TARGETS:
            continue
        check_target("redirection", target, findings, state)

    words = list(words)
    while words and re.match(r"^[A-Za-z_][A-Za-z0-9_]*=", unquote(words[0])):
        words.pop(0)
    while words and unquote(words[0]).rsplit("/", 1)[-1] in WRAPPERS:
        words.pop(0)
        while words and (unquote(words[0]).startswith("-")
                         or re.match(r"^[A-Za-z_]\w*=", unquote(words[0]))):
            words.pop(0)
    if not words:
        return
    command = unquote(words[0]).rsplit("/", 1)[-1]
    args = words[1:]

    if command in MUTATE_ALL:
        short_values = {
            "touch": {"-d", "-r", "-t"},
            "mkdir": {"-m"},
            "truncate": {"-s", "-r"},
        }.get(command, set())
        pos, _values, _flags = parse_options(args, short_values)
        for raw in pos:
            check_target(command, unquote(raw), findings, state)
        return

    if command == "mv":
        pos, values, _flags = parse_options(
            args, {"-t", "-S"}, {"--target-directory", "--suffix"}
        )
        for raw in pos:
            check_target(command, unquote(raw), findings, state)
        for value in values.get("-t", []) + values.get("--target-directory", []):
            check_target(command, value, findings, state)
        return

    if command in MUTATE_DEST:
        pos, values, flags = parse_options(
            args,
            {"-t", "-m", "-o", "-g", "-S"},
            {"--target-directory", "--mode", "--owner", "--group", "--suffix"},
        )
        targets = list(values.get("-t", [])) + list(
            values.get("--target-directory", [])
        )
        if command == "install" and ("-d" in flags or "--directory" in flags):
            targets.extend(unquote(raw) for raw in pos)
        elif not targets and len(pos) >= 2:
            targets.append(unquote(pos[-1]))
        for target in targets:
            check_target(command, target, findings, state)
        return

    if command == "sed":
        pos, values, flags = parse_options(
            args, {"-e", "-f", "-l"},
            {"--expression", "--file", "--line-length"},
        )
        in_place = "-i" in flags or "--in-place" in flags
        if not in_place:
            return
        has_script_option = any(
            key in values for key in ("-e", "-f", "--expression", "--file")
        )
        files = pos if has_script_option else pos[1:]
        for raw in files:
            check_target("sed -i", unquote(raw), findings, state)
        return

    if command == "tar":
        _pos, values, flags = parse_options(
            args, {"-C", "-f", "-T", "-X"},
            {"--directory", "--file", "--exclude-from", "--files-from"},
        )
        targets = values.get("-C", []) + values.get("--directory", [])
        extracts = any(
            flag in {"-x", "--extract", "--get"} for flag in flags
        )
        for target in targets:
            check_target("tar", target, findings, state)
        if extracts and not targets:
            state["mutates"] = True
        return

    if command == "unzip":
        _pos, values, _flags = parse_options(
            args, {"-d"}, {"--destination"}
        )
        for target in values.get("-d", []) + values.get("--destination", []):
            check_target("unzip", target, findings, state)
        return

    if command == "dd":
        for raw in args:
            value = unquote(raw)
            if value.startswith("of="):
                check_target("dd", value[3:], findings, state)
        return

    if command in ("cd", "pushd"):
        pos, _values, _flags = parse_options(args, set())
        for raw in pos[:1]:
            check_target(command, unquote(raw), findings, state)
        return


def analyze_script(text: str) -> tuple[list[tuple[int, str]], bool, bool]:
    """Return (findings, mutates, uses_destdir) for one script's text."""
    findings: list[tuple[int, str]] = []
    state = {"line": 0, "mutates": False, "uses_destdir": False}
    for line_no, line in logical_lines(text):
        state["line"] = line_no
        tokens = tokenize_shell(line)
        if not tokens:
            continue
        for words, redirects in parse_segments(tokens):
            analyze_segment(words, redirects, findings, state)
    return findings, state["mutates"], state["uses_destdir"]


# ---------------------------------------------------------------------------
# packaging/ inventory and checks
# ---------------------------------------------------------------------------

def is_script(path: Path) -> bool:
    if path.suffix.lower() in SCRIPT_SUFFIXES or path.name in SCRIPT_NAMES:
        return True
    try:
        with path.open("rb") as handle:
            return handle.read(2) == b"#!"
    except OSError:
        return False


def script_files(base: Path) -> list[Path]:
    out: list[Path] = []
    for path in sorted(base.rglob("*")):
        try:
            if not path.is_file():
                continue
        except OSError:
            continue
        if is_script(path):
            out.append(path)
    return out


def scan_packaging(root: Path) -> dict:
    base = root / "packaging"
    data: dict = {
        "exists": False, "is_dir": False, "error": None,
        "scripts": [], "findings": [], "no_destdir": [],
    }
    if not base.exists() and not base.is_symlink():
        return data
    data["exists"] = True
    if not base.is_dir():
        data["error"] = "packaging exists but is not a directory"
        return data
    data["is_dir"] = True
    scripts = script_files(base)
    data["scripts"] = [str(path.relative_to(root)) for path in scripts]
    for path in scripts:
        rel = str(path.relative_to(root))
        try:
            text = path.read_text(encoding="utf-8")
        except (OSError, UnicodeDecodeError) as exc:
            data["findings"].append((rel, 0, f"unreadable packaging script: {exc}"))
            continue
        findings, mutates, uses_destdir = analyze_script(text)
        for line, message in findings:
            data["findings"].append((rel, line, message))
        if mutates and not uses_destdir:
            data["no_destdir"].append(rel)
    return data


def check_packaging(root: Path, report: Report) -> None:
    data = scan_packaging(root)
    if not data["exists"]:
        report.pass_(
            "REQ-ENG-012", "packaging-absent",
            "packaging/ is absent from the checkout; there are no packaging "
            "scripts, so none can modify files outside $DESTDIR",
        )
        return
    if data["error"]:
        report.fail("REQ-ENG-012", "packaging-scripts", data["error"])
        return

    scripts = data["scripts"]
    findings = data["findings"]
    report.check(
        "REQ-ENG-012", "packaging-no-outside-destdir-writes", not findings,
        f"scanned {len(scripts)} packaging script(s) [{', '.join(scripts) or 'none'}]: "
        f"no creation/removal/move/install/sed -i/dd/tar/unzip/redirection/cd "
        f"writes an absolute /usr, /etc, /opt or other system path outside $DESTDIR",
        f"packaging scripts modify absolute paths outside $DESTDIR: "
        f"scripts={scripts} findings={findings[:12]}",
    )
    no_destdir = data["no_destdir"]
    report.check(
        "REQ-ENG-012", "packaging-destdir-required", not no_destdir,
        f"every mutating packaging script references $DESTDIR on its mutation "
        f"targets ({len(scripts)} script(s) scanned; "
        f"{'none mutate' if not scripts else 'all mutating scripts use $DESTDIR'})",
        f"packaging scripts mutate files without ever using $DESTDIR: "
        f"{no_destdir[:12]}",
    )


# ---------------------------------------------------------------------------
# Self-test negative controls
# ---------------------------------------------------------------------------

def self_tests(report: Report) -> None:
    good = (
        "#!/bin/sh\n"
        "# cp foo /etc/passwd\n"
        'install -Dm644 app.desktop "$DESTDIR/usr/share/applications/app.desktop"\n'
        'rm -rf "${DESTDIR}/opt/old"\n'
        'mkdir -p "$DESTDIR/etc/app"\n'
    )
    good_findings, good_mutates, good_destdir = analyze_script(good)

    bads = {
        "install /usr": ('#!/bin/sh\ninstall -m644 app /usr/bin/app\n', 1),
        "rm /etc": ("#!/bin/sh\nrm -rf /etc/app\n", 1),
        "redirect /etc": ('#!/bin/sh\necho "x" > /etc/app.conf\n', 1),
        "mv out of destdir": ('#!/bin/sh\nmv "$DESTDIR/etc/a" /etc/b\n', 1),
        "cd /opt": ("#!/bin/sh\ncd /opt/app\n", 1),
        "tar -C /usr": ("#!/bin/sh\ntar -xf pkg.tar -C /usr/local\n", 1),
        "sed -i /etc": ("#!/bin/sh\nsed -i 's/a/b/' /etc/app.conf\n", 1),
    }
    bad_ok = True
    detail_bad: dict[str, tuple[int, int]] = {}
    for name, (text, expected) in bads.items():
        found, _mut, _dd = analyze_script(text)
        detail_bad[name] = (len(found), expected)
        if len(found) != expected:
            bad_ok = False

    reads_ok_text = (
        "#!/bin/sh\n"
        'cp /usr/share/app "$DESTDIR/usr/share/app"\n'
        'cp -t "$DESTDIR/opt/bin" app\n'
    )
    reads_findings, reads_mutates, reads_destdir = analyze_script(reads_ok_text)
    reads_ok = (
        not reads_findings and reads_mutates and reads_destdir
    )

    no_destdir_findings, no_destdir_mutates, no_destdir_uses = analyze_script(
        "#!/bin/sh\nmkdir -p build/stage\ntouch build/stage/x\n"
    )
    no_destdir_ok = (
        not no_destdir_findings and no_destdir_mutates and not no_destdir_uses
    )

    report.check(
        "SELF-TEST", "packaging-destdir-oracle",
        not good_findings and good_mutates and good_destdir
        and bad_ok and reads_ok and no_destdir_ok,
        "a DESTDIR-prefixed install/rm/mkdir script with a commented-out /etc "
        "write passes; unprefixed install/rm/redirect/mv/cd/tar/sed absolute "
        "writes are each rejected; /usr reads into a DESTDIR destination pass; "
        "a mutating script with no $DESTDIR use is flagged",
        f"good_findings={good_findings} good_mutates={good_mutates} "
        f"good_destdir={good_destdir} bad={detail_bad} "
        f"reads={reads_findings} no_destdir="
        f"{(no_destdir_findings, no_destdir_mutates, no_destdir_uses)}",
    )


def run(root: Path, report: Report, run_self_test: bool) -> None:
    check_packaging(root, report)
    if run_self_test:
        self_tests(report)


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--root", type=Path,
        default=Path(__file__).resolve().parents[2],
    )
    parser.add_argument("--skip-self-test", action="store_true")
    args = parser.parse_args(argv)
    root = args.root.resolve()
    if not (root / "crates").is_dir() or not (root / "docs").is_dir():
        print(f"not a hics-files checkout: {root}", file=sys.stderr)
        return 2
    report = Report()
    run(root, report, not args.skip_self_test)
    return report.emit()


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
