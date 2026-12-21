"""Private Hyprland bind response and independent checks of exported artifacts."""
import json
import re
import socket
import subprocess
import tempfile
import threading
import tomllib
from pathlib import Path
from fixture_checks import fixture_check, expect_equal


def run(command, environment, private, output):
    # The observer's normal fixture directory may exceed sun_path.
    with tempfile.TemporaryDirectory(dir="/var/tmp/dpfm/tmp") as tmp, socket.socket(socket.AF_UNIX) as server:
        signature = "fixture_123_456"
        path = Path(tmp) / "hypr" / signature / ".socket.sock"
        path.parent.mkdir(parents=True)
        server.bind(str(path))
        server.listen(1)
        server.settimeout(8)
        seen = []

        def answer():
            try:
                with server.accept()[0] as peer:
                    peer.settimeout(2)
                    seen.append(peer.recv(128))
                    peer.sendall(b'[{"key":"T","modmask":4},{"key":"F11","modmask":0},'
                                 b'{"key":"L","modmask":4,"submap":"other"}]')
            except OSError:
                return

        responder = threading.Thread(target=answer, daemon=True)
        responder.start()
        env = dict(environment, XDG_RUNTIME_DIR=tmp, HYPRLAND_INSTANCE_SIGNATURE=signature,
                   HICS_FM_TEST_BIND_SOCKET="1")
        result = subprocess.run(command, env=env, capture_output=True, text=True, timeout=25)
        if result.returncode:
            return result
        responder.join(timeout=2)
        expect_equal(seen, [b"j/binds"], case="startup key inventory")
        fixture_check('Desktop shortcut conflict "newTab" "Ctrl+T"', "in", result.stderr)
        fixture_check('Desktop shortcut conflict "address"' not in result.stderr, invariant="inactive submap")
        fixture_check("PASS keyboard profile live shortcuts", "in", result.stderr)
        folder = private / "config/hics-fm"
        exported = json.loads((folder / "shortcuts.json").read_text())
        expect_equal(exported["bindings"]["fullscreen"], ["Ctrl+T"], case="export override")
        expect_equal(exported["bindings"]["newTab"], [], case="export disabled")
        saved = tomllib.loads((folder / "config.toml").read_text())["kbd"]
        expect_equal(saved["scheme"], "dolphin", case="restored scheme")
        expect_equal(saved["bindings"]["fullscreen"], ["Ctrl+T"], case="restored key")
        expect_equal(saved["disabled"]["newTab"], True, case="conflicting key removed")
        pdf = folder / "shortcuts.pdf"
        info = subprocess.check_output(["/usr/bin/pdfinfo", str(pdf)], text=True,
                                       env=dict(env, LC_ALL="C"), timeout=5)
        fixture_check(re.search(r"Pages:\s+1\b", info) and "(A4)" in info, invariant="single A4 page")
        text = subprocess.check_output(["/usr/bin/pdftotext", str(pdf), "-"], text=True, timeout=5)
        for chord in ("Ctrl+T", "Ctrl+Alt+E", "Ctrl+Shift+Tab", "Ctrl+Alt+PgDown"):
            fixture_check(chord, "in", text)
        Path(str(output) + ".pdf").write_bytes(pdf.read_bytes())
        print("PASS keyboard conflict, profile and printable A4")
        return result
