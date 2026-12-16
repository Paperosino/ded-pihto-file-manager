#!/usr/bin/env python3
"""Real Return key and visible QML diagnostics with a private disconnected session."""
import os
from pathlib import Path
import subprocess
import sys
import tempfile

binary = Path(sys.argv[1]).resolve(strict=True)
out = Path(sys.argv[2]).resolve()
if not out.is_relative_to("/var/tmp/dpfm") or os.geteuid() == 0:
    raise SystemExit("use a new disk fixture under /var/tmp/dpfm as an ordinary user")
out.mkdir(mode=0o700, parents=True)
if subprocess.check_output(["findmnt", "-n", "-o", "FSTYPE", "-T", out], text=True).strip() in ("tmpfs", "ramfs"):
    raise SystemExit("requires a disk-backed fixture")
messages = {
    "cycle": ("Cannot open this item. A symbolic link forms a loop.", "Не удалось открыть объект. Обнаружена циклическая ссылка."),
    "broken": ("The item or its link target no longer exists.", "Объект или цель ссылки больше не существует."),
    "denied": ("You do not have permission to open this item.", "Недостаточно прав для открытия этого объекта."),
}
for case, translations in messages.items():
    for lang, expected in zip(("en", "ru"), translations, strict=True):
        with tempfile.TemporaryDirectory(dir=out) as work:
            root = Path(work)
            home = root / "home"
            (home / "folder").mkdir(parents=True)
            selected, other = home / "file2.txt", home / "file10.txt"
            if case == "cycle":
                selected.symlink_to(other.name)
                other.symlink_to(selected.name)
            elif case == "broken":
                selected.symlink_to("missing")
                other.symlink_to("also-missing")
            else:
                selected.touch(mode=0)
                other.touch(mode=0)
            before = {p.name: p.lstat().st_ino for p in home.iterdir()}
            image = out / f"{case}-{lang}.png"
            env = {k: v for k, v in os.environ.items() if not k.startswith("HICS_FM_")}
            env.update(HOME=str(home), TMPDIR=work, XDG_CONFIG_HOME=str(root / "config"),
                       XDG_CACHE_HOME=str(root / "cache"), XDG_DATA_HOME=str(root / "data"),
                       XDG_STATE_HOME=str(root / "state"), XDG_RUNTIME_DIR=work,
                       DBUS_SESSION_BUS_ADDRESS="unix:path=" + str(root / "no-bus"),
                       QT_QPA_PLATFORM="offscreen", QT_QUICK_BACKEND="software",
                       HICS_FM_UI_LANGUAGE=lang, HICS_FM_SMOKE_OUTPUT=str(image),
                       HICS_FM_EXPECTED_ROWS="3", HICS_FM_SMOKE_ACTIVATE="1",
                       HICS_FM_TEST_OPEN_ERROR=expected, QT_FORCE_STDERR_LOGGING="1")
            env["LANGUAGE"] = lang
            env["LC_ALL"] = env["LANG"] = {"ru": "ru_RU.UTF-8", "en": "en_US.UTF-8"}[lang]
            result = subprocess.run([binary, "--smoke-test"], env=env, capture_output=True, timeout=30)
            log = result.stderr + result.stdout
            assert result.returncode == 0 and b"PASS visible localized activation error" in log, (case, lang, log[-2000:])
            assert not any(token in log for token in (b"TypeError:", b"ReferenceError:", b"QObject::connect:")), log[-2000:]
            assert image.read_bytes().startswith(b"\x89PNG\r\n\x1a\n"), image
            assert before == {p.name: p.lstat().st_ino for p in home.iterdir()}, (case, lang)
            print("PASS", case, lang, expected, flush=True)
