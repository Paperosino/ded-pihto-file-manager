"""Drive the real first-run and settings controls. Reopen committed profiles."""
import os
from pathlib import Path
import subprocess
import tomllib

from network_oracle import TRACE, hits


def verify_consent(binary, out, locale=None):
    out.mkdir(mode=0o700)
    home = out / "home"
    home.mkdir()
    (out / "preferences-fixture").touch()
    (home / "folder").mkdir()
    for name in ("file2.txt", "file10.txt"):
        (home / name).touch()
    config = out / "config/hics-fm/config.toml"
    config.parent.mkdir(parents=True)
    reports = out / "state/hics-fm/crashes"
    reports.mkdir(parents=True, mode=0o700)
    record = reports / "last-native.json"
    original = b'{"schema":1,"version":"1.0.2","signal":"SIGABRT"}'
    record.write_bytes(original)
    record.chmod(0o600)

    def exercise(label, action, lang, narrow=False, **extra):
        phase = "consent-" + action
        frame = out / (label + ".png")
        trace = out / (label + ".trace")
        before = config.read_bytes() if config.exists() else None
        env = dict(PATH="/usr/bin", HOME=str(home), TMPDIR=str(out),
                   XDG_CONFIG_HOME=str(out / "config"), XDG_CACHE_HOME=str(out / "cache"),
                   XDG_STATE_HOME=str(out / "state"), XDG_DATA_HOME=str(out / "data"),
                   DBUS_SESSION_BUS_ADDRESS="unix:path=" + str(out / "absent"),
                   QT_QPA_PLATFORM="offscreen", QT_QUICK_BACKEND="software",
                   LANG="ru_RU.UTF-8" if lang == "ru" else "en_US.UTF-8", LANGUAGE=lang,
                   HICS_FM_EXPECTED_ROWS="3", HICS_FM_SMOKE_PREFERENCES=phase,
                   HICS_FM_SMOKE_NARROW=str(int(narrow)), HICS_FM_SMOKE_OUTPUT=str(frame),
                   **extra)
        if locale:
            for name in ("HICS_VISUAL_DIR", "HICS_VISUAL_APP"):
                env[name] = os.environ[name]
        result = subprocess.run([*TRACE, "-o", trace, binary, "--smoke-test"],
                                env=env, capture_output=True, timeout=30)
        log = result.stdout + result.stderr
        (out / (label + ".log")).write_bytes(log)
        if (result.returncode or log.splitlines().count(b"PASS private " + phase.encode()) != 1
                or b"hics-fm-qml:" in log or b"ReferenceError:" in log or not frame.is_file()
                or not Path(str(frame) + ".end.png").is_file()):
            raise RuntimeError(f"consent controls failed at {label} ({result.returncode})")
        if hits(trace) or b"connect(" not in trace.read_bytes() or record.read_bytes() != original:
            raise RuntimeError(f"network activity, missing trace or changed report at {label}")
        trace.unlink()
        if action in ("cancel", "read", "denied"):
            if before != (config.read_bytes() if config.exists() else None):
                raise RuntimeError(f"cancel changed preferences at {label}")
        else:
            section = tomllib.loads(config.read_text())["telemetry"]
            expected = {"enabled": True, "consent_version": 1} if action in ("accept", "enable") else {"enabled": False}
            if section != expected or section["enabled"] is not expected["enabled"]:
                raise RuntimeError(f"incorrect consent on disk at {label}")

    if locale:
        exercise("first-" + locale, "accept", locale)
        exercise("revoke-" + locale, "revoke", locale)
        return
    exercise("first-ru", "cancel", "ru")
    exercise("first-en", "cancel", "en")
    # A valid file at the read limit cannot grow by a telemetry table.
    # Startup can restore private directory permissions, so chmod is not a reliable failure.
    config.write_bytes(b"version=1\n#".ljust(1024 * 1024, b"x"))
    exercise("denied", "denied", "en")
    config.unlink()
    exercise("decline-en", "decline", "en", True)
    exercise("declined-ru", "read", "ru")
    exercise("enable-en", "enable", "en")
    exercise("withdraw-ru", "revoke", "ru")
    config.unlink()
    exercise("accept-ru", "accept", "ru", True)
    exercise("revoke-en", "revoke", "en")
    exercise("revoked-en", "read", "en")
    for value in ("enabled=true", "enabled=true\nconsent_version=2"):
        config.write_text("version=1\n[telemetry]\n" + value + "\n")
        exercise("legacy" if "version" not in value else "unknown", "cancel", "en",
                 HICS_FM_REDUCED_MOTION="1")
    config.write_text("version=1\n[a11y]\nui_scale=200\ntheme_mode=1\n")
    exercise("large-ru", "cancel", "ru", True, HICS_FM_HIGH_CONTRAST="1")
    config.write_text("version=1\n[a11y]\ntheme_mode=2\n")
    exercise("rtl", "cancel", "en", True, HICS_FM_FORCE_RTL="1",
             HICS_FM_PSEUDOLOCALE=str(Path("i18n/hics-files_qps-ploc.qm").resolve()))
    print("PASS local consent, cancel, refusal, restart and withdrawal without IP")
