"""Guest side of nightly.py. Requires a dedicated, logged-in desktop session."""

import locale
import os
from pathlib import Path
import platform
import re
import subprocess
import sys

from nightly import ROWS
from nightly_targets import targets


LOCALES = dict(ru="ru_RU", en="en_US", ja="ja_JP", ar="ar_SA", tr="tr_TR")


def output(*args):
    return subprocess.check_output(args, text=True).strip()


def require(ok, detail):
    if not ok:
        raise RuntimeError(detail)


def check_profile(profile, kernel, release, machine, distro, desktop, root_fs):
    version = re.match(r"^(\d+)\.(\d+)(?:[.-]|$)", release)
    require(version and tuple(map(int, version.groups())) >= tuple(map(int, kernel.split("."))),
            f"kernel {release}, expected >= {kernel}")
    expected = "aarch64" if profile == "arm" else "x86_64"
    require(machine == expected, f"CPU {machine}, expected {expected}")
    desktop = desktop.lower().split(":")
    if profile in ("gnome", "kde", "sway"):
        require(profile in desktop, f"desktop {desktop}, expected {profile}")
        return
    if profile in ("btrfs", "xfs"):
        require(root_fs == profile, f"root {root_fs}, expected {profile}")
    if profile.startswith("ubuntu-"):
        expected = "ubuntu"
        if profile == "ubuntu-lts":
            require("LTS" in distro["VERSION"], "Ubuntu LTS required")
        else:
            require(tuple(map(int, distro["VERSION_ID"].split("."))) >= (25, 10), "Ubuntu >=25.10 required")
    elif profile == "trixie":
        expected = "debian"
        require(int(distro["VERSION_ID"].split(".")[0]) >= 13, "Debian >=13 required")
    elif profile in ("fedora", "debian", "arch", "opensuse-tumbleweed"):
        expected = profile
    else:
        expected = "hics"
    require(distro["ID"] == expected, f"distro {distro['ID']}, expected {expected}")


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
    check_profile(profile, kernel, release, machine, distro, desktop, root_fs)
    qt = output("pkg-config", "--modversion", "Qt6Quick")
    require(tuple(map(int, qt.split(".")[:2])) >= (6, 9), f"unsupported Qt {qt}")
    print("Qt", qt, "scale", scale, "language", language, flush=True)
    if profile in ("btrfs", "xfs"):
        require(output("findmnt", "-n", "-T", ".", "-o", "FSTYPE") == profile,
                "fixture filesystem does not match root")
    if profile == "hyprland":
        require(re.search(r"\b0\.56\.2\b", output("hyprctl", "version")), "expected Hyprland 0.56.2")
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

    def smoke(flag, value="1"):
        print(flag, value, flush=True)
        result = subprocess.run([sys.executable, "-B", "scripts/gui-smoke.py", "--binary", launcher,
                                 "--cli-binary", cli, "--output", fixtures / (flag + ".png")],
                                env={**os.environ, flag: value, "HICS_FM_SMOKE_VERBOSE": "1"},
                                stdout=subprocess.PIPE, text=True)
        print(result.stdout, flush=True)
        result.check_returncode()
        if flag == "HICS_FM_SMOKE_ROW_FOCUS":
            validate_scale(result.stdout, scale)

    for flag in ("HICS_FM_TEST_NAVIGATION", "HICS_FM_SMOKE_COPY_JOB", "HICS_FM_SMOKE_TRASH"):
        smoke(flag)
    subprocess.run([sys.executable, "-B", "scripts/batch-rename-smoke.py", "--binary", launcher,
                    "--output", fixtures / "search", "--flow", "search", "--search-cold-only",
                    "--locale", "ru" if language == "ru" else "en"], check=True)
    smoke("HICS_FM_SMOKE_ROW_FOCUS")
    targets(number, language, cli, launcher, fixtures, smoke)
    return 0


def validate_scale(log, scale):
    matches = re.findall(r"focused border [0-9.,]+ DPR ([0-9.,]+)", log)
    require(len(matches) == 1 and float(matches[0].replace(",", ".")) == float(scale),
            f"unexpected DPR {matches}, expected {scale}")


if __name__ == "__main__":
    sys.exit(main(int(sys.argv[1])))
