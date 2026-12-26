#!/usr/bin/env python3
"""Restore guest settings after smoke fixtures override the platform and locale."""
import os
from pathlib import Path
import sys


def command(env, args):
    env.pop("HICS_FM_UI_LANGUAGE", None)
    env.update(QT_QPA_PLATFORM="wayland", LANG=env["NIGHTLY_LOCALE"],
               LC_ALL=env["NIGHTLY_LOCALE"], LANGUAGE=env["NIGHTLY_LANGUAGE"])
    if "NIGHTLY_FLATPAK" not in env:
        return [env["NIGHTLY_APP"], *args]

    # Flatpak changes HOME and XDG directories. Restore only fixture variables
    # inside the sandbox and use the isolated installation for the host client.
    base = Path(env["NIGHTLY_FLATPAK"])
    fixture = Path(env["HOME"]).resolve().parent
    output = Path(env["HICS_FM_SMOKE_OUTPUT"]).resolve().parent
    if not all(p.is_relative_to(base.parent / "fixtures") for p in (fixture, output)):
        raise ValueError("unexpected Flatpak fixture path")
    private = ("HOME", "XDG_DATA_HOME", "XDG_CACHE_HOME", "XDG_CONFIG_HOME", "XDG_STATE_HOME")
    variables = [f"{key}={value}" for key, value in env.items()
                 if key in private or key.startswith(("HICS_FM_", "HICS_SEARCH_"))]
    env.update(HOME=str(base / "home"), FLATPAK_USER_DIR=str(base / "user"),
               XDG_RUNTIME_DIR=env["NIGHTLY_RUNTIME"], WAYLAND_DISPLAY=Path(env["WAYLAND_DISPLAY"]).name,
               DBUS_SESSION_BUS_ADDRESS=env["NIGHTLY_BUS"])
    for key in private[1:]:
        env.pop(key, None)
    return ["flatpak", "run", "--user", "--socket=wayland", f"--filesystem={fixture}",
            f"--filesystem={output}", "--command=/usr/bin/env", "org.hics.Files",
            *variables, "QT_PLUGIN_PATH=/app/plugins", "QML_IMPORT_PATH=/app/qml",
            "QT_QPA_PLATFORM=wayland", "QT_QUICK_BACKEND=software",
            f"TMPDIR={fixture}", "/app/bin/hics-fm-app", *args]


if __name__ == "__main__":
    argv = command(os.environ, sys.argv[1:])
    os.execvp(argv[0], argv)
