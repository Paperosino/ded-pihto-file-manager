"""Optional, single-package libtest routing for one serial acceptance run on Linux.

No installation, disk cache or automatic activation. The caller must own qa.lock,
keep the clean checkout and toolchain immutable, and attest a native host with no configured
runner, wrappers, custom harness or cross-build. Call prepare(root, package, env,
host=verified_host, revision=full_sha) once after package remapping. Pass each
original command to session.run(cmd, log, env, run_stage). The callback is the
existing acceptance.run_stage, including its timeout and process group handling.
Keep acceptance's normal exact_lines and evidence checks in place.

Only default debug tests of plain libraries with standard libtest are eligible.
Cargo enumerates integration targets as well to detect duplicate names. Qt, app,
CLI, packages with binary targets/CARGO_BIN_EXE, nondefault features (including
API unstable), doctests and custom profiles stay on Cargo. Cargo's native runner
is used once to observe cwd and environment, never to execute a test during
discovery. Only a small allowlist of Cargo fields leaves the runner; a digest
checks the entire reconstructed environment. Never persist runner output.
Each exact test gets a fresh process, even on repeated requests. Never retry a
failure or infer success from --list. A build/configuration change requires a
new session. This does not certify anything until integrated and measured.
"""
from __future__ import annotations

import hashlib
import json
import os
from pathlib import Path
import re
import signal
import subprocess
import sys
import tomllib

# Values supplied by native Cargo. Do not copy tokens or arbitrary build-script
# variables into diagnostics. An unknown delta invalidates direct execution.
_FIELDS = set("""
CARGO CARGO_MANIFEST_DIR CARGO_MANIFEST_PATH CARGO_CRATE_NAME CARGO_PKG_NAME
CARGO_PKG_VERSION CARGO_PKG_VERSION_MAJOR CARGO_PKG_VERSION_MINOR
CARGO_PKG_VERSION_PATCH CARGO_PKG_VERSION_PRE CARGO_PKG_AUTHORS
CARGO_PKG_DESCRIPTION CARGO_PKG_HOMEPAGE CARGO_PKG_REPOSITORY CARGO_PKG_LICENSE
CARGO_PKG_LICENSE_FILE CARGO_PKG_RUST_VERSION CARGO_PKG_README
LD_LIBRARY_PATH OUT_DIR CARGO_TARGET_TMPDIR
""".split())
_NAME = re.compile(r"[A-Za-z_][A-Za-z_0-9]*(?:::[A-Za-z_][A-Za-z_0-9]*)*")
_PREFIX = ["cargo", "test", "--locked", "--offline", "-p"]


class Refused(ValueError):
    """Inconsistent evidence: stop the stage instead of rerunning anything."""


class _Unsupported(Exception):
    pass


def _check(condition):
    if not condition:
        raise _Unsupported()


def _digest(env):
    return hashlib.sha256(json.dumps(env, sort_keys=True).encode()).hexdigest()


def _initial_env():
    # Ignore locale adjustments made by the intermediate Python interpreter.
    return dict(os.fsdecode(pair).split("=", 1) for pair in
                Path("/proc/self/environ").read_bytes().split(b"\0") if pair)


def _observe():
    # This runner is called by cargo test --tests ... -- --list. It must not
    # run an unvalidated harness, or propagate variables through the log.
    if len(sys.argv) != 4 or sys.argv[3] != "--list":
        raise SystemExit(2)
    env = _initial_env()
    print(json.dumps(dict(binary=sys.argv[2], cwd=os.getcwd(), digest=_digest(env),
                          fields={key: env[key] for key in _FIELDS if key in env})))


def _capture(argv, cwd, env):
    with subprocess.Popen(argv, cwd=cwd, env=env, stdout=subprocess.PIPE,
                          stderr=subprocess.PIPE, start_new_session=True) as proc:
        try:
            stdout, _ = proc.communicate(timeout=2400)
        except BaseException:
            try:
                os.killpg(proc.pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
            proc.wait()
            raise
        _check(proc.returncode == 0)
        return stdout.decode("utf-8")


def _stamp(path):
    stat = path.stat()
    return stat.st_dev, stat.st_ino, stat.st_size, stat.st_mtime_ns, stat.st_ctime_ns


def _artifacts(output, package, target):
    records = [json.loads(line) for line in output.splitlines()]
    _check(records and records[-1] == {"reason": "build-finished", "success": True})
    binaries = set()
    package_ids = set()
    for row in records[:-1]:
        if row["reason"] != "compiler-artifact" or not row["profile"]["test"]:
            continue
        path = Path(row["executable"])
        kind = row["target"]["kind"]
        package_ids.add(row["package_id"])
        _check(row["manifest_path"] == str(package / "Cargo.toml")
               and kind in (["lib"], ["test"]) and row["target"]["test"] is True
               and path.is_absolute() and path.resolve(strict=True) == path
               and path.parent == target / "debug/deps" and path.is_file()
               and os.access(path, os.X_OK) and path not in binaries)
        binaries.add(path)
    _check(binaries and len(package_ids) == 1)
    return binaries


def _listed(output):
    lines = [line for line in output.splitlines() if line]
    _check(lines)
    names = []
    benches = 0
    for line in lines[:-1]:
        name, sep, kind = line.rpartition(": ")
        _check(sep and name and kind in ("test", "benchmark"))
        if kind == "test":
            names.append(name)
        else:
            benches += 1
    _check(re.fullmatch(rf"{len(names)} tests?, {benches} benchmarks?", lines[-1]))
    if len(names) != len(set(names)):
        raise Refused("duplicate names within one harness")
    return set(names)


def _inventory(output, binaries, package, env, capture):
    seen, index, excluded = set(), {}, set()
    for line in output.splitlines():
        record = json.loads(line)
        path = Path(record["binary"])
        _check(path in binaries and path not in seen and record["cwd"] == str(package))
        seen.add(path)
        fields = record["fields"]
        _check(fields.keys() <= _FIELDS and all(isinstance(v, str) for v in fields.values()))
        runtime = {**env, **fields}
        _check(_digest(runtime) == record["digest"]
               and runtime.get("CARGO_MANIFEST_DIR") == str(package))
        names = _listed(capture([str(path), "--list"], package, runtime))
        ignored = _listed(capture([str(path), "--list", "--ignored"], package, runtime))
        _check(ignored <= names)
        for name in names:
            if name in index or name in ignored:
                excluded.add(name)
            index[name] = (path, runtime)
    _check(seen == binaries)
    return index, excluded


class Package:
    def __init__(self, root, package, env, revision, capture):
        self.root, self.package = root, root / "crates" / package
        self.env, self.revision, self.capture = dict(env), revision, capture
        self.prefix = _PREFIX + [package]
        self.index, self.excluded, self.stamps = {}, set(), {}
        self.reason = "not prepared"
        self.sha256 = {}

    def _verify(self):
        try:
            head = self.capture(["git", "rev-parse", "HEAD"], self.root, self.env).strip()
            if head != self.revision:
                raise Refused("Git revision changed")
            for path, stamp in self.stamps.items():
                if _stamp(path) != stamp:
                    raise Refused(f"libtest artifact changed: {path.name}")
        except (OSError, _Unsupported) as error:
            raise Refused("cannot verify Git revision or artifact") from error

    def _prepare(self, host):
        name = self.prefix[-1]
        _check(sys.platform == "linux" and re.fullmatch(r"hics-fm-[a-z0-9-]+", name)
               and name not in ("hics-fm-qt", "hics-fm-app", "hics-fm-cli", "hics-fm-hics")
               and re.fullmatch(r"[a-z0-9_]+-unknown-linux-gnu", host)
               and re.fullmatch(r"[0-9a-f]{40}", self.revision))
        _check(not any(k.startswith(("CARGO_BIN_EXE_", "CARGO_PROFILE_", "CARGO_TARGET_", "RUSTC_"))
                       and k != "CARGO_TARGET_DIR" for k in self.env)
               and "CARGO_BUILD_TARGET" not in self.env)
        manifest = tomllib.loads((self.package / "Cargo.toml").read_text())
        _check(manifest["package"]["name"] == name and not manifest.get("bin")
               and not (self.package / "src/main.rs").exists()
               and not (self.package / "src/bin").exists()
               and manifest.get("lib", {}).get("harness", True)
               and all(t.get("harness", True) for t in manifest.get("test", [])))
        target = (self.root / self.env.get("CARGO_TARGET_DIR", "target")).resolve()
        self._verify()
        records = self.capture(self.prefix + ["--no-run", "--message-format=json"],
                               self.root, self.env)
        binaries = _artifacts(records, self.package, target)
        self.stamps = {p: _stamp(p) for p in binaries}
        runner = [sys.executable, "-I", "-B", "-S", str(Path(__file__).resolve()), "_observe"]
        config = f"target.{host}.runner=" + json.dumps(runner)
        output = self.capture(self.prefix + ["--tests", "--config", config, "--", "--list"],
                              self.root, self.env)
        self._verify()
        self.index, self.excluded = _inventory(output, binaries, self.package, self.env, self.capture)
        self._verify()
        self.reason = None

    def run(self, cmd, log, env, run_stage):
        """Route one unchanged acceptance command. Return the actual stage exit code."""
        self._verify()
        same_command = (len(cmd) == len(self.prefix) + 3 and cmd[:-3] == self.prefix
                        and cmd[-2:] == ["--", "--exact"])
        name = cmd[-3] if same_command else ""
        if self.reason is None and name in self.excluded:
            raise Refused(f"ignored or ambiguous libtest case: {name}")
        if (self.reason is not None or env != self.env or not _NAME.fullmatch(name)
                or name not in self.index):
            code = run_stage(cmd, log, env)
            self._verify()
            return code
        binary, runtime = self.index[name]
        # Hash each used harness once. Same-session inode, size, mtime and
        # ctime checks on every stage reject replacement even at the same path.
        if binary not in self.sha256:
            with binary.open("rb") as stream:
                self.sha256[binary] = hashlib.file_digest(stream, "sha256").hexdigest()
            self._verify()
        # Replace this shim with the harness in the very same process group.
        argv = [sys.executable, "-I", "-B", "-S", str(Path(__file__).resolve()),
                "_exec", str(self.package), str(binary), name, "--exact"]
        code = run_stage(argv, log, dict(runtime))
        self._verify()
        if code == 0:
            text = log.read_text(errors="replace")
            results = re.findall(r"^test result: (.+)$", text, re.M)
            if (f"test {name} ... ok" not in text.splitlines() or not results
                    or not results[-1].startswith("ok. 1 passed; 0 failed; 0 ignored;")
                    or any("FAILED" in result for result in results)):
                raise Refused("missing successful exact test evidence")
        return code


def prepare(root, package, env, *, host, revision, capture=_capture):
    """One native package. Unsupported discovery falls back before any test runs."""
    session = Package(Path(root).resolve(), package, env, revision, capture)
    try:
        session._prepare(host)
    except Refused:
        raise
    except (_Unsupported, OSError, TypeError, KeyError, ValueError, AttributeError) as error:
        session.reason = type(error).__name__
        session.index.clear()
        session.stamps.clear()
    return session


if __name__ == "__main__":
    if sys.argv[1:2] == ["_observe"]:
        _observe()
    elif len(sys.argv) == 6 and sys.argv[1] == "_exec" and sys.argv[5] == "--exact":
        os.chdir(sys.argv[2])
        os.execve(sys.argv[3], sys.argv[3:], _initial_env())
    else:
        raise SystemExit("import acceptance_libtest.prepare from the acceptance coordinator")
