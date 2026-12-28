"""Extra §13 scenarios, after the common GUI smoke tests."""
import ast
import json
from pathlib import Path
import subprocess
import sys
import xml.etree.ElementTree as ET


def check_open_file(reply):
    try:
        root = ET.fromstring(reply)
    except ET.ParseError as error:
        raise RuntimeError("invalid desktop portal introspection") from error
    methods = root.findall("./interface[@name='org.freedesktop.portal.FileChooser']/method[@name='OpenFile']")
    if root.tag != "node" or len(methods) != 1:
        raise RuntimeError("missing or ambiguous desktop file chooser OpenFile")
    args = [(arg.get("direction", "in"), arg.get("type")) for arg in methods[0].findall("arg")]
    if args != [("in", "s"), ("in", "s"), ("in", "a{sv}"), ("out", "o")]:
        raise RuntimeError("unexpected desktop file chooser OpenFile signature")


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
            "--locale", "ar")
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
        raw = run("gsettings", "gsettings", "get", "org.gnome.desktop.interface", "icon-theme")
        try:
            theme = ast.literal_eval(raw.strip())
        except (ValueError, SyntaxError) as error:
            raise RuntimeError("invalid GNOME icon theme") from error
        if not isinstance(theme, str) or not theme.strip():
            raise RuntimeError("missing GNOME icon theme")
        print("GNOME icon theme", repr(theme), flush=True)
        smoke("HICS_FM_SMOKE_VIEWS")
    if number == 18:
        reply = run("gdbus", "gdbus", "introspect", "--session", "--dest", "org.freedesktop.portal.Desktop",
                    "--object-path", "/org/freedesktop/portal/desktop", "--xml")
        check_open_file(reply)
    if number == 19:
        file = fixtures / "kio.txt"
        file.write_text("KIO fixture")
        if run("kioclient6", "kioclient6", "cat", file.as_uri()) != file.read_text():
            raise RuntimeError("KIO read mismatch")
    if number == 20:
        smoke("HICS_FM_TEST_DROP")
    if number in (21, 22):
        smoke("HICS_FM_SMOKE_MOVE")
