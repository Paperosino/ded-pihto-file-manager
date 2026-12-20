#!/usr/bin/env python3
"""Check exact, chronological CHANGELOG identities and tagged release inventories."""
from __future__ import annotations

import json
from pathlib import Path
import re
import subprocess
import sys
import tomllib

VERSION = r"(?:0|[1-9]\d*)(?:\.(?:0|[1-9]\d*)){1,2}"
SNAPSHOT = "docs/release-surface.json"


def number(version):
    major, minor, *patch = map(int, version.split("."))
    return major, minor, patch[0] if patch else 0


def parse(text, problems):
    """Oldest first. Keep namespace punctuation inside the full identifier."""
    releases = {}
    current = section = None
    last = None
    for n, line in enumerate(text.splitlines(), 1):
        title = re.fullmatch(r"##\s+(.+?)\s*", line)
        if title:
            name = title[1]
            current = section = None
            if name in ("Unreleased", "Deprecation policy (REQ-API-126)"):
                continue
            if not re.fullmatch(VERSION, name):
                problems.append(f"line {n}: unsupported version {name!r}")
                continue
            if last is not None and number(name) <= last:
                problems.append(f"{name}: duplicate or out-of-order release")
            last = number(name)
            current = releases.setdefault(name, {})
        elif re.match(r"^###\s", line):
            section = line[3:].strip()
            if section.lower() in ("deprecated", "removed") and section not in ("Deprecated", "Removed"):
                problems.append(f"line {n}: use Deprecated or Removed")
        elif current is not None and section in ("Deprecated", "Removed") and line.strip():
            item = re.fullmatch(r"\s*[-*+]\s+(?:`([^`]+)`|([^\s`]+?))(?:(?:\s+—\s+|:\s+)(.+))?\s*", line)
            if not item:
                problems.append(f"line {n}: malformed {section} entry")
                continue
            key = item[1] or item[2]
            entries = current.setdefault(section, {})
            if key in entries or not key.strip() or key != key.strip():
                problems.append(f"line {n}: duplicate or invalid identifier {key!r}")
            entries[key] = (item[3] or "").strip()
    return releases


def errors(text: str) -> list[str]:
    problems = []
    history = {}
    for version, changes in parse(text, problems).items():
        for key in changes.get("Removed", {}):
            count = history.pop(key, 0)
            if count < 2:
                problems.append(f"{version}: {key!r} removed after {count} warning releases (need 2)")
        for key in changes.get("Deprecated", {}):
            if key in changes.get("Removed", {}):
                problems.append(f"{version}: {key!r} also removed")
            history[key] = history.get(key, 0) + 1
    return problems


def unique(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError(f"duplicate JSON key {key!r}")
        result[key] = value
    return result


def surface(raw, version):
    data = json.loads(raw, object_pairs_hook=unique)
    if not isinstance(data, dict) or data.get("version") != version:
        raise ValueError(f"{version}: wrong inventory version")
    items = data.get("features")
    if not isinstance(items, dict) or not items:
        raise ValueError(f"{version}: missing feature inventory")
    for key, proof in items.items():
        if not key.strip() or key != key.strip() or any(c in key for c in "`\r\n"):
            raise ValueError(f"{version}: invalid key {key!r}")
        if proof is None:
            continue
        if (not isinstance(proof, dict) or set(proof) != {"warning", "report"}
                or not isinstance(proof["warning"], str) or not proof["warning"].strip()
                or not isinstance(proof["report"], str)
                or not re.fullmatch(r"https://[^/\s]+/\S+", proof["report"])):
            raise ValueError(f"{version}: missing warning text or report for {key}")
    return items


def release_errors(root, sha):
    """Do not trust the candidate to describe the history of earlier releases."""
    def git(*args):
        return subprocess.check_output(["git", "-C", root, *args], text=True, encoding="utf-8").strip()

    try:
        if git("rev-parse", "HEAD") != sha or git("rev-parse", "--is-shallow-repository") != "false":
            return ["release check requires the selected HEAD and complete history"]
        prefix = git("rev-parse", "--show-prefix")

        def read(ref, path):
            return git("show", f"{ref}:{prefix}{path}")

        version = tomllib.loads(read(sha, "Cargo.toml"))["workspace"]["package"]["version"]
        if not isinstance(version, str) or not re.fullmatch(VERSION, version):
            return ["invalid release version"]
        tags = {}
        for tag in git("tag", "--list").splitlines():
            match = re.fullmatch(r"(?:hics-files-)?v?(" + VERSION + ")", tag)
            if match:
                if match[1] in tags:
                    return [f"ambiguous release tags for {match[1]}"]
                tags[match[1]] = "refs/tags/" + tag
        text = read(sha, "CHANGELOG.md")
        problems = errors(text)
        if problems:
            return problems
        releases = parse(text, problems)
        expected = sorted(tags, key=number) + [version]
        if list(releases) != expected:
            return [f"CHANGELOG versions must equal published tags plus candidate {expected}"]
        previous = {}
        for v, changes in releases.items():
            ref = tags.get(v, sha)
            if v in tags and parse(read(ref, "CHANGELOG.md"), problems).get(v) != changes:
                problems.append(f"{v}: published warning/removal record was rewritten")
            features = surface(read(ref, SNAPSHOT), v)
            for section, keys in (("Removed", previous.keys() - features.keys()),
                                  ("Deprecated", {k for k, p in features.items() if p is not None})):
                notes = changes.get(section, {})
                if keys != notes.keys():
                    problems.append(f"{v}: {section} inventory mismatch {sorted(keys ^ notes.keys())}")
                for key, note in notes.items():
                    if not note:
                        problems.append(f"{v}: missing migration note for {key}")
            previous = features
        return problems
    except (OSError, ValueError, KeyError, TypeError, subprocess.CalledProcessError) as exc:
        return [f"cannot validate release history: {exc}"]


def main(argv):
    path = Path(argv[1]) if len(argv) > 1 else Path("CHANGELOG.md")
    try:
        problems = errors(path.read_text(encoding="utf-8"))
    except (OSError, UnicodeError) as exc:
        problems = [str(exc)]
    for problem in problems:
        print(problem, file=sys.stderr)
    print("BLOCKED deprecation history" if problems else "PASS deprecation history")
    return int(bool(problems))


if __name__ == "__main__":
    sys.exit(main(sys.argv))
