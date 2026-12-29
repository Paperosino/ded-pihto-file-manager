"""Fresh KVM evidence for the unified runner. The caller owns qa.lock."""
import hashlib
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

MODES = {"policy": "", "accounts": "--accounts", "revoke": "--revoke",
         "file": "--gui", "partial": "--gui-partial", "cancel": "--gui-cancel"}


def artifacts(mode):
    if mode == "cancel":
        return ("log", "pending.png", "png", "payload", "stat")
    return ("log", "png") if mode in ("file", "partial") else ("log",)


def main(mode, app, output):
    flag = MODES[mode]
    if os.geteuid() == 0 or not app.is_file():
        raise SystemExit("Require an unprivileged runner and the candidate application")
    output.mkdir(mode=0o700)
    # Share only compilation across modes in this fresh acceptance directory.
    build = output.parent / "ownership-native"
    subprocess.run(["cmake", "-S", ".", "-B", build, "-G", "Ninja",
                    "-DHICS_BUILD_OWNERSHIP=ON"], check=True)
    subprocess.run(["cmake", "--build", build, "-j1", "--target",
                    "ownership-guest-client", "hics-fm-helper", "ownership-wire-test",
                    "ownership-auth-test", "ownership-walk-test", "hics-copy-owner"], check=True)
    with tempfile.TemporaryDirectory(prefix="ownership-", dir="/var/tmp/dpfm") as folder:
        base = Path(folder)
        tmp = base / "tmp"
        tmp.mkdir(mode=0o700)
        env = dict(PATH="/usr/bin:/bin", LANG="C.UTF-8", HOME=folder, TMPDIR=str(tmp),
                   HICS_OWNERSHIP_BUILD=folder,
                   HICS_FM_TEST_GUEST_RELEASE=os.environ.get("HICS_FM_TEST_GUEST_RELEASE", ""))
        if mode in ("policy", "file"):
            pattern = "^ownership-" if mode == "policy" else "^ownership-(boundary|copy-fd)$"
            subprocess.run(["ctest", "--test-dir", build, "-R", pattern,
                            "--output-on-failure", "--no-tests=error"], env=env, check=True)
        native = base / "native/native/ownership"
        native.mkdir(parents=True)
        if mode == "policy":
            shutil.copy2(build / "hics-copy-owner", base / "native/hics-copy-owner")
        for name in ("ownership-guest-client", "hics-fm-helper"):
            shutil.copy2(build / "native/ownership" / name, native / name)
        if flag.startswith("--gui"):
            (base / "debug").mkdir()
            shutil.copy2(app, base / "debug/hics-fm-app")
        subprocess.run(["bash", "scripts/test-ownership-guest.sh", *([flag] if flag else [])],
                       env=env, check=True)
        stem = "guest" + flag[1:]
        for ext in artifacts(mode):
            path = base / (stem + "." + ext)
            if path.is_symlink() or not path.is_file() or not path.stat().st_size:
                raise ValueError(f"missing fresh {path.name}")
            shutil.copyfile(path, output / path.name)
            print(hashlib.sha256(path.read_bytes()).hexdigest(), path.name)
    print("PASS live ownership KVM", mode)


if __name__ == "__main__":
    main(sys.argv[1], Path(sys.argv[2]), Path(sys.argv[3]))
