"""Fresh KVM evidence for the unified runner. The caller owns qa.lock."""
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

MODES = {"system-copy": "--system-copy",
         "devices": "--devices", "policy": "", "accounts": "--accounts", "revoke": "--revoke",
         "file": "--gui", "partial": "--gui-partial", "cancel": "--gui-cancel"}


def artifacts(mode):
    if mode == "system-copy":
        return ("log", "denied.jsonl", "allowed.jsonl", "revoked.jsonl", "payload")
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
                    "ownership-guest-client", "hics-fm-helper", "hics-fm-admin-copy", "ownership-wire-test",
                    "ownership-auth-test", "ownership-walk-test", "hics-copy-owner"], check=True)
    scratch = os.environ.get("HICS_KVM_SCRATCH")
    if scratch:
        root = Path(scratch)
        if (not root.is_absolute() or root.resolve(strict=True) != root or
                root.stat().st_uid != os.geteuid() or root.stat().st_mode & 0o7777 != 0o700 or
                subprocess.check_output(["findmnt", "-no", "FSTYPE", "-T", root], text=True).strip() != "ext4"):
            raise ValueError("KVM scratch must be a private ext4 directory")
    with tempfile.TemporaryDirectory(prefix="ownership-", dir=scratch or "/var/tmp/dpfm") as folder:
        base = Path(folder)
        tmp = base / "tmp"
        tmp.mkdir(mode=0o700)
        env = dict(PATH="/usr/bin:/bin", LANG="C.UTF-8", HOME=folder, TMPDIR=str(tmp),
                   HICS_OWNERSHIP_BUILD=folder,
                   HICS_FM_TEST_GUEST_RELEASE=os.environ.get("HICS_FM_TEST_GUEST_RELEASE", ""))
        if scratch:
            env["HICS_KVM_SCRATCH"] = scratch
        if mode in ("policy", "file"):
            pattern = "^ownership-" if mode == "policy" else "^ownership-(boundary|copy-fd)$"
            # These small identity probes require real supplementary groups
            # and a canonical /var/tmp path. Keep VM images on the QA disk.
            with tempfile.TemporaryDirectory(dir="/var/tmp/dpfm/tmp", prefix="owner-ctest-") as local:
                subprocess.run(["ctest", "--test-dir", build, "-R", pattern,
                                "--output-on-failure", "--no-tests=error"],
                               env=dict(env, TMPDIR=local), check=True)
        native = base / "native/native/ownership"
        native.mkdir(parents=True)
        if mode == "policy":
            shutil.copy2(build / "hics-copy-owner", base / "native/hics-copy-owner")
        for name in ("ownership-guest-client", "hics-fm-helper"):
            shutil.copy2(build / "native/ownership" / name, native / name)
        if mode == "system-copy":
            shutil.copy2(build / "native/ownership/hics-fm-admin-copy", native)
            subprocess.run([sys.executable, "-B", "scripts/ownership-guest/test_system_copy_verify.py"],
                           check=True)
            (base / "debug").mkdir()
            shutil.copy2(app.with_name("hics-fm-cli"), base / "debug/hics-fm-cli")
        if mode == "devices":
            subprocess.run([sys.executable, "-B", "scripts/ownership-guest/test_devices_verify.py"],
                           check=True)
            result = subprocess.run(["cargo", "build", "--locked", "--offline", "-j1",
                                     "--message-format=json", "-p", "hics-fm-storage",
                                     "--example", "ownership_device"], stdout=subprocess.PIPE,
                                    text=True, check=True)
            paths = [row["executable"] for row in map(json.loads, result.stdout.splitlines())
                     if row.get("executable") and row["target"]["name"] == "ownership_device"]
            if len(paths) != 1:
                raise ValueError("expected one UDisks2 client")
            (base / "debug/examples").mkdir(parents=True)
            shutil.copy2(paths[0], base / "debug/examples/ownership_device")
        if flag.startswith("--gui"):
            (base / "debug").mkdir()
            shutil.copy2(app, base / "debug/hics-fm-app")
        subprocess.run(["bash", "scripts/test-ownership-guest.sh", *([flag] if flag else [])],
                       env=env, check=True)
        stem = "guest" + flag[1:]
        for ext in artifacts(mode):
            separator = "-" if mode == "system-copy" and ext != "log" else "."
            path = base / (stem + separator + ext)
            if path.is_symlink() or not path.is_file() or not path.stat().st_size:
                raise ValueError(f"missing fresh {path.name}")
            saved = output / (stem + "." + ext)
            shutil.copyfile(path, saved)
            print(hashlib.sha256(saved.read_bytes()).hexdigest(), saved.name)
    print("PASS live ownership KVM", mode)


if __name__ == "__main__":
    main(sys.argv[1], Path(sys.argv[2]), Path(sys.argv[3]))
