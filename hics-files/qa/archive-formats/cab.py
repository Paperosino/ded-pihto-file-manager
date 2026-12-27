"""CAB is isolated, while native archives and malformed headers bypass libarchive."""
from pathlib import Path
import json
import os
import subprocess
import sys
import tarfile

app = Path(sys.argv[1]).resolve(strict=True)
cli = app.with_name("hics-fm-cli")
root = Path(sys.argv[2]).resolve()
root.mkdir(mode=0o700)
env = dict(os.environ, HOME=str(root), XDG_STATE_HOME=str(root / "state"),
           XDG_DATA_HOME=str(root / "data"), XDG_CACHE_HOME=str(root / "cache"))
archive = root / "content.cab"
item = root / "MSCF-native.txt"
item.write_bytes(b"fixture\0payload")
subprocess.run(["gcab", "-cz", archive, item.name], cwd=root, check=True)


def trace(name, reject=False):
    prefix = root / name
    result = subprocess.run(["strace", "-ff", "-s", "512", "-o", prefix, cli, "list",
                             "archive://" + str(archive) + "!/", "--json"], env=env,
                            capture_output=True, timeout=30)
    traces = [p.read_text(errors="replace") for p in root.glob(name + ".[0-9]*")]
    if not traces:
        raise AssertionError("strace produced no evidence")
    if reject:
        if result.returncode <= 0 or result.stdout:
            raise AssertionError("invalid CAB exposed a listing")
    else:
        result.check_returncode()
        rows = json.loads(result.stdout)
        if [row["name"] for row in rows] != [item.name]:
            raise AssertionError(rows)
        if subprocess.check_output([cli, "read", rows[0]["uri"]], env=env) != item.read_bytes():
            raise AssertionError("member mismatch")
    return traces


logs = trace("cab")
helpers = [log for log in logs if 'execve("/usr/bin/bsdtar"' in log]
if len(helpers) != 1 or not any('execve("/usr/bin/bwrap"' in log and
                                '"--unshare-all"' in log for log in logs):
    raise AssertionError("missing sandbox")
helper = helpers[0].split('execve("/usr/bin/bsdtar"')[0]
for call in ("prctl(PR_SET_SECCOMP, SECCOMP_MODE_FILTER", "landlock_restrict_self("):
    if not any(call in line and line.endswith("= 0") for line in helper.splitlines()):
        raise AssertionError(call)
if any("libarchive.so" in log for log in logs if log not in helpers):
    raise AssertionError("libarchive outside sandbox")
dest = root / "out"
subprocess.run([cli, "--op", "extract", archive, dest, "--json"], env=env,
               stdout=subprocess.DEVNULL, check=True, timeout=30)
if (dest / item.name).read_bytes() != item.read_bytes():
    raise AssertionError("extraction mismatch")
print("PASS isolated CAB list read extract")
archive.write_bytes(archive.read_bytes()[:-2])
bad = trace("short", True)
with tarfile.open(archive, "w", format=tarfile.USTAR_FORMAT) as tar:
    tar.add(item, arcname=item.name)
native = trace("native")
if any('execve("/usr/bin/bwrap"' in log or 'execve("/decoder"' in log for log in bad):
    raise AssertionError("truncated CAB started a decoder")
if any('execve("/usr/bin/bsdtar"' in log or "libarchive.so" in log for log in bad + native):
    raise AssertionError("libarchive fallback ran for native format or inconsistent CAB length")
launches = [line for log in native for line in log.splitlines() if line.startswith("execve(")]
workers = [line for line in launches if line.startswith('execve("/decoder"')]
sandboxes = [line for line in launches if line.startswith('execve("/usr/bin/bwrap"')]
if (len(workers) != 1 or len(sandboxes) != 1 or '"--unshare-all"' not in sandboxes[0]
        or '"--internal-hics-archive-snapshot", "tar-index"]' not in workers[0]
        or not all(line.endswith("= 0") for line in workers + sandboxes)):
    raise AssertionError("expected only the native TAR index sandbox")
print("PASS native priority and truncated CAB")
subprocess.run(["bash", "qa/archive-formats/run.sh", app, root / "gui", "cab"], check=True)
