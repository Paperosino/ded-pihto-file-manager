"""Guest side of nightly.py. Requires a dedicated, logged-in desktop session."""

import json
import locale
import os
from pathlib import Path
import platform
import re
import subprocess
import sys

from nightly import LOCALES, ROWS, check_profile, require
from nightly_targets import targets
import nightly_rtl


def output(*args):
    return subprocess.check_output(args, text=True).strip()


def main(number):
    require(1 <= number <= len(ROWS), "invalid guest ID")
    profile, kernel, scale, language = ROWS[number - 1].split()
    session = dict(line.split("=", 1) for line in output("systemctl", "--user", "show-environment").splitlines()
                   if "=" in line)
    for key in ("XDG_RUNTIME_DIR", "WAYLAND_DISPLAY", "XDG_CURRENT_DESKTOP",
                "HYPRLAND_INSTANCE_SIGNATURE", "DBUS_SESSION_BUS_ADDRESS"):
        if key in session:
            os.environ[key] = session[key]
    socket = Path(os.environ["XDG_RUNTIME_DIR"]) / os.environ["WAYLAND_DISPLAY"]
    require(socket.is_socket(), "missing Wayland socket")
    os.environ.update(WAYLAND_DISPLAY=str(socket), XDG_SESSION_TYPE="wayland")
    release = output("uname", "-r")
    distro = platform.freedesktop_os_release()
    desktop = os.environ.get("XDG_CURRENT_DESKTOP", "")
    machine = output("uname", "-m")
    root_fs = output("findmnt", "-n", "-T", "/", "-o", "FSTYPE")
    print(number, release, distro["PRETTY_NAME"], machine, desktop, root_fs, flush=True)
    system = dict(release=release, machine=machine, desktop=desktop, root_fs=root_fs,
                  distro={key: distro[key] for key in ("ID", "VERSION", "VERSION_ID") if key in distro})
    check_profile(profile, kernel, **system)
    qt = output("pkg-config", "--modversion", "Qt6Quick")
    require(tuple(map(int, qt.split(".")[:2])) >= (6, 9), f"unsupported Qt {qt}")
    print("Qt", qt, "scale", scale, "language", language, flush=True)
    fixture_fs = hyprland = None
    if profile in ("btrfs", "xfs"):
        fixture_fs = output("findmnt", "-n", "-T", ".", "-o", "FSTYPE")
        require(fixture_fs == profile,
                "fixture filesystem does not match root")
    if profile == "hyprland":
        match = re.search(r"(?m)^Hyprland\s+v?(\d+\.\d+\.\d+)\b", output("hyprctl", "version"))
        require(match and match[1] == "0.56.2", "expected Hyprland 0.56.2")
        hyprland = match[1]
    name = LOCALES[language] + ".UTF-8"
    try:
        locale.setlocale(locale.LC_ALL, name)
    except locale.Error:
        print("SKIP missing locale", name)
        return 77
    os.environ.update(LANG=name, LC_ALL=name, LANGUAGE=language, QT_SCALE_FACTOR=scale,
                      QT_QPA_PLATFORM="wayland", NIGHTLY_LOCALE=name, NIGHTLY_LANGUAGE=language)
    subprocess.run(["cargo", "build", "--locked", "--offline", "-p", "hics-fm-app",
                    "-p", "hics-fm-cli"], check=True)
    binaries = Path(os.environ["CARGO_TARGET_DIR"]) / "debug"
    app = binaries / "hics-fm-app"
    require(app.is_file() and os.access(app, os.X_OK), f"missing app {app}")
    fixtures = Path.cwd() / "fixtures"
    fixtures.mkdir(mode=0o700)
    os.environ.update(NIGHTLY_APP=str(app), TMPDIR=str(fixtures))
    if profile == "flatpak":
        base = Path.cwd() / "flatpak"
        (base / "home").mkdir(parents=True)
        qa = Path.cwd() / "qa/portal"
        subprocess.run(["bash", qa / "package-test.sh", app, qa, "nightly"], cwd=base,
                       env={**os.environ, "HOME": str(base / "home"),
                            "FLATPAK_USER_DIR": str(base / "user")}, check=True)
        os.environ.update(NIGHTLY_FLATPAK=str(base), NIGHTLY_RUNTIME=str(socket.parent),
                          NIGHTLY_BUS=os.environ["DBUS_SESSION_BUS_ADDRESS"])
    launcher = binaries / "nightly-launch"
    launcher.write_bytes(Path("scripts/nightly_launch.py").read_bytes())
    launcher.chmod(0o700)
    cli = binaries / "hics-fm-cli"

    completed = []

    # gui-smoke already prints stderr on success. Verbose mode repeats the DPR line.
    def smoke(flag, value="1"):
        print(flag, value, flush=True)
        result = subprocess.run([sys.executable, "-B", "scripts/gui-smoke.py", "--binary", launcher,
                                 "--cli-binary", cli, "--output", fixtures / (flag + ".png")],
                                env={**os.environ, flag: value, "HICS_FM_SMOKE_VERBOSE": "0"},
                                stdout=subprocess.PIPE, text=True)
        print(result.stdout, flush=True)
        result.check_returncode()
        completed.append(flag.removeprefix("HICS_FM_"))
        if flag == "HICS_FM_SMOKE_ROW_FOCUS":
            return validate_scale(result.stdout, scale)

    for flag in ("HICS_FM_TEST_NAVIGATION", "HICS_FM_SMOKE_COPY_JOB", "HICS_FM_SMOKE_TRASH"):
        smoke(flag)
    subprocess.run([sys.executable, "-B", "scripts/batch-rename-smoke.py", "--binary", launcher,
                    "--output", fixtures / "search", "--flow", "search", "--search-cold-only",
                    "--locale", "ru" if language == "ru" else "en"], check=True)
    completed.append("search")
    dpr = smoke("HICS_FM_SMOKE_ROW_FOCUS")
    targets(number, language, cli, launcher, fixtures, smoke, completed)
    receipt = dict(number=number, revision=os.environ["NIGHTLY_REVISION"], completed=completed, system=system, qt=qt, locale=name, dpr=dpr,
                   request=os.environ["NIGHTLY_REQUEST"], platform=os.environ["QT_QPA_PLATFORM"],
                   hyprland=hyprland, fixture_fs=fixture_fs,
                   launch="flatpak" if "NIGHTLY_FLATPAK" in os.environ else "native")
    if language == "ar":
        receipt["rtl"] = nightly_rtl.collect(fixtures / "direction", app)
    Path("receipt.json").write_text(json.dumps(receipt))
    return 0


def validate_scale(log, scale):
    matches = re.findall(r"focused border [0-9.,]+ DPR ([0-9.,]+)", log)
    require(len(matches) == 1 and float(matches[0].replace(",", ".")) == float(scale),
            f"unexpected DPR {matches}, expected {scale}")
    return float(matches[0].replace(",", "."))


if __name__ == "__main__":
    sys.exit(main(int(sys.argv[1])))
