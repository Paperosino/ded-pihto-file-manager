"""Extra §13 scenarios, after the common GUI smoke tests."""
import json
from pathlib import Path
import subprocess
import sys


def targets(number, language, cli, launcher, fixtures, smoke, completed):

    def run(name, *argv):
        print("target", *argv, flush=True)
        output = subprocess.run(argv, check=True, text=True, stdout=subprocess.PIPE).stdout
        completed.append(name)
        return output

    if language in ("ru", "en"):
        smoke("HICS_FM_SMOKE_LANGUAGE", language)
    if number in (1, 2, 3, 8, 10, 11, 12, 13, 14, 15, 16, 23):
        smoke("HICS_FM_SMOKE_HEADER_GEOMETRY")
    if number in (4, 9):
        run("stat-batch", sys.executable, "-B", "scripts/test-stat-batch.py", cli)
    if number == 4:
        run("volume-table", "bash", "scripts/test-volume-table.sh")
        run("media-preview", sys.executable, "-B", "scripts/test-media-preview.py", cli)
    if language == "ar":
        run("direction", sys.executable, "-B", "scripts/visual/direction.py", launcher, fixtures / "direction",
            "--locale", "en")
    if language in ("ja", "tr"):
        names = {"東京.txt", "かな.txt", "カナ.txt"} if language == "ja" else {"i", "İ", "I", "ı"}
        folder = fixtures / "names"
        folder.mkdir()
        for name in names:
            (folder / name).write_text(name)
        rows = json.loads(run("names", cli, "list", folder, "--details", "--json"))
        if sorted(row["name"] for row in rows) != sorted(names):
            raise RuntimeError("locale-specific names lost or merged")
    if number == 17:
        run("gsettings", "gsettings", "get", "org.gnome.desktop.interface", "icon-theme")
        smoke("HICS_FM_SMOKE_VIEWS")
    if number == 18:
        reply = run("gdbus", "gdbus", "introspect", "--session", "--dest", "org.freedesktop.portal.Desktop",
                    "--object-path", "/org/freedesktop/portal/desktop")
        if "org.freedesktop.portal.FileChooser" not in reply:
            raise RuntimeError("missing desktop file chooser portal")
    if number == 19:
        file = fixtures / "kio.txt"
        file.write_text("KIO fixture")
        if run("kioclient6", "kioclient6", "cat", file.as_uri()) != file.read_text():
            raise RuntimeError("KIO read mismatch")
    if number == 20:
        smoke("HICS_FM_TEST_DROP")
    if number in (21, 22):
        smoke("HICS_FM_SMOKE_MOVE")
