#!/usr/bin/env python3
"""REQ-A11Y-042: run the §5.3 scenario through real Orca in an isolated seat.

The application, AT-SPI2 registry, headless Wayland compositor and the real
Orca process all run in a private D-Bus session with a fresh HOME. Orca uses
the normal python-speechd client interface, but PYTHONPATH points at the
recording stub in qa/a11y/fake_speechd: every utterance Orca would speak is
written to speech.jsonl. Nothing touches the developer's session, audio
device or profile.
"""
from __future__ import annotations

import hashlib
import json
import os
from pathlib import Path
import select
import shutil
import subprocess
import sys
import time
from contextlib import ExitStack
from io import BytesIO
from zipfile import ZipFile

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
from fixture_checks import fixture_check

DEPS = Path("/var/tmp/dpfm/primary-compositor-deps")
RUNTIME = Path(os.environ.get("HICS_AT_QT_RUNTIME",
                              "/var/tmp/dpfm/hics-qt-wayland-v2-6.12.1/runtime"))
APP = Path(sys.argv[1]).resolve()
OUT = Path(sys.argv[2]).resolve()
INSIDE = "--inside" in sys.argv


def stop(process):
    process.terminate()
    try:
        process.wait(timeout=4)
    except subprocess.TimeoutExpired:
        process.kill()
        process.wait()


def until(fn, timeout=20, interval=0.05):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        result = fn()
        if result:
            return result
        time.sleep(interval)
    raise RuntimeError(f"timeout waiting for {fn}")


def fixture(root: Path) -> None:
    root.mkdir(mode=0o700, parents=True, exist_ok=True)
    for name in ("home", "run", "config", "data", "cache", "state"):
        (root / name).mkdir(mode=0o700)
    (root / "config/rc.xml").write_text(
        "<labwc_config><windowRules>"
        '<windowRule identifier="*" serverDecoration="no"/>'
        "</windowRules></labwc_config>", encoding="utf-8")
    home = root / "home"
    docs, dest = home / "Documents", home / "tmp"
    trash = root / "data/Trash"
    files, info = trash / "files", trash / "info"
    for folder in (docs, dest, files, info):
        folder.mkdir(mode=0o700, parents=True, exist_ok=True)

    def document(padding):
        data = BytesIO()
        with ZipFile(data, "w") as archive:
            archive.writestr(
                "[Content_Types].xml",
                '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
                '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
                '<Override PartName="/word/document.xml" ContentType="application/'
                'vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>')
            archive.writestr(
                "_rels/.rels",
                '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
                '<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/'
                '2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>')
            archive.writestr(
                "word/document.xml",
                '<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">'
                "<w:body><w:p/></w:body></w:document>" + " " * padding)
        return data.getvalue()

    report = docs / "Отчёт.docx"
    report.write_bytes(document(1_234_567 - len(document(0))))
    fixture_check(report.stat().st_size, "==", 1_234_567,
                  invariant="Orca fixture report file size")
    now = time.time()
    stamp = now - 86400
    os.utime(report, (stamp, stamp))
    for number in range(1, 42):
        (docs / f"Тест-{number:02}.txt").write_text(f"{number}\n", encoding="utf-8")
    for name in ("control-a.txt", "control-b.txt"):
        (files / name).write_text(name, encoding="utf-8")
        (info / (name + ".trashinfo")).write_text(
            f"[Trash Info]\nPath={home / name}\nDeletionDate=2026-01-01T10:00:00\n",
            encoding="utf-8")
    subprocess.run([sys.executable, "-B", str(ROOT / "scripts/view_profile.py"),
                    str(root / "config")], check=True)
    (root / "config/hics-fm/views.json").write_text(
        '{"version":1,"global":{"mode":"details","sortField":0,'
        '"sortDescending":false},"views":{}}\n', encoding="utf-8")


def build_keyboard(root: Path) -> Path:
    build = root / "seat"
    build.mkdir()
    src = ROOT / "tooling/filename-paste-policy/virtual-keyboard"
    for mode, name in (("client-header", "virtual-keyboard.h"),
                       ("private-code", "virtual-keyboard-protocol.c")):
        subprocess.run(["wayland-scanner", mode, str(src / "virtual-keyboard.xml"),
                        str(build / name)], check=True, timeout=20)
    binary = build / "virtual-keyboard"
    subprocess.run(["cc", "-I", str(build), str(src / "virtual-keyboard-stream.c"),
                    str(build / "virtual-keyboard-protocol.c"), "-o", str(binary),
                    "-lwayland-client", "-lxkbcommon"], check=True, timeout=60)
    return binary


def device(process, name: str):
    def send(command=None):
        if command is not None:
            process.stdin.write((command + "\n").encode())
        expected = b"ready\n" if command is None else b"ok\n"
        if not select.select([process.stdout], [], [], 5)[0] or process.stdout.readline() != expected:
            raise RuntimeError((name, command, "private seat did not acknowledge"))
    send()
    return send


def speech_events(path: Path) -> list[dict]:
    if not path.is_file():
        return []
    rows = []
    for line in path.read_text(encoding="utf-8", errors="replace").splitlines():
        if line.strip():
            try:
                rows.append(json.loads(line))
            except json.JSONDecodeError:
                continue
    return rows


def app_root(pid: int):
    from gi.repository import Atspi
    desktop = Atspi.get_desktop(0)
    for index in range(desktop.get_child_count()):
        candidate = desktop.get_child_at_index(index)
        if candidate and candidate.get_process_id() == pid:
            return candidate
    return None


def walk(node, depth=0):
    if node is None or depth > 14:
        return
    yield node
    try:
        count = min(node.get_child_count(), 4000)
    except Exception:
        return
    for index in range(count):
        try:
            child = node.get_child_at_index(index)
        except Exception:
            continue
        yield from walk(child, depth + 1)


def table_root(application):
    from gi.repository import Atspi
    for node in walk(application):
        try:
            if node.get_role() == Atspi.Role.TABLE and node.get_child_count() > 0:
                return node
        except Exception:
            continue
    return None


def focused_editable(application):
    from gi.repository import Atspi
    for node in walk(application):
        try:
            if (node.get_role() in (Atspi.Role.TEXT, Atspi.Role.ENTRY)
                    and node.get_state_set().contains(Atspi.StateType.FOCUSED)
                    and node.get_state_set().contains(Atspi.StateType.SHOWING)):
                return node
        except Exception:
            continue
    return None


def labels_containing(application, role, text):
    result = []
    for node in walk(application):
        try:
            if node.get_role() == role and text.casefold() in (node.get_name() or "").casefold():
                result.append(node)
        except Exception:
            continue
    return result


def plain_name(node):
    return (node.get_name() or "").replace("\u2068", "").replace("\u2069", "").strip()


def places_focused(application):
    """Whether the keyboard focus currently belongs to the places sidebar."""
    from gi.repository import Atspi
    for node in walk(application):
        try:
            states = node.get_state_set()
            if (node.get_role() == Atspi.Role.LIST
                    and plain_name(node) in ("Места", "Places")
                    and states.contains(Atspi.StateType.SHOWING)
                    and states.contains(Atspi.StateType.FOCUSED)):
                return True
        except Exception:
            continue
    return False


def run_inside() -> int:
    root = OUT / "root"
    speech = OUT / "speech.jsonl"
    env = dict(os.environ)
    env.update({
        "HOME": str(root / "home"), "PATH": os.environ["PATH"],
        "XDG_RUNTIME_DIR": str(root / "run"), "XDG_CONFIG_HOME": str(root / "config"),
        "XDG_DATA_HOME": str(root / "data"), "XDG_STATE_HOME": str(root / "state"),
        "XDG_CACHE_HOME": str(root / "cache"), "TMPDIR": str(root / "run"),
        "LANG": "ru_RU.UTF-8", "LC_ALL": "ru_RU.UTF-8", "GIO_USE_VFS": "local",
        "PYTHONPATH": str(ROOT / "qa/a11y/fake_speechd"),
        "HICS_ORCA_SPEECH_LOG": str(speech),
        "NO_AT_BRIDGE": "0",
    })
    (root / "logs").mkdir(exist_ok=True)

    def log(name):
        return (root / "logs" / name).open("wb")

    with ExitStack() as stack:
        registry = subprocess.Popen(["/usr/lib/at-spi2-registryd"],
                                    env=env, stdout=log("registry.log"),
                                    stderr=subprocess.STDOUT)
        stack.callback(stop, registry)
        lab = subprocess.Popen([str(DEPS / "labwc-build/labwc"), "-C", str(root / "config"),
                                "-c", str(root / "config/rc.xml")],
                               env=dict(env, WLR_BACKENDS="headless", WLR_HEADLESS_OUTPUTS="1",
                                        WLR_RENDERER="gles2", LIBGL_ALWAYS_SOFTWARE="1",
                                        LD_LIBRARY_PATH=str(DEPS / "root/usr/lib")),
                               stdout=log("labwc.log"), stderr=subprocess.STDOUT)
        stack.callback(stop, lab)
        until(lambda: (root / "run/wayland-0").is_socket(), timeout=20)
        Path("/var/tmp/dpfm/tmp").mkdir(parents=True, exist_ok=True)
        keyboard_process = subprocess.Popen(
            [str(build_keyboard(root))],
            env=dict(env, WAYLAND_DISPLAY="wayland-0", TMPDIR="/var/tmp/dpfm/tmp"),
            stdin=subprocess.PIPE, stdout=subprocess.PIPE,
            stderr=log("keyboard.log"), bufsize=0)
        stack.callback(stop, keyboard_process)
        keyboard = device(keyboard_process, "virtual-keyboard")

        orca_command = ["orca"]
        if os.environ.get("HICS_ORCA_DEBUG") == "1":
            orca_command += ["--debug-file", str(root / "logs/orca-debug.out")]
        orca = subprocess.Popen(orca_command,
                                env=dict(env, WAYLAND_DISPLAY="wayland-0",
                                         GDK_BACKEND="wayland", GTK_A11Y="atspi",
                                         XDG_SESSION_TYPE="wayland",
                                         GSETTINGS_BACKEND="memory"),
                                stdout=log("orca.log"), stderr=subprocess.STDOUT)
        stack.callback(stop, orca)

        app_env = dict(env, WAYLAND_DISPLAY="wayland-0", QT_QPA_PLATFORM="wayland",
                       QT_QUICK_BACKEND="software", QT_ACCESSIBILITY="1",
                       QT_LINUX_ACCESSIBILITY_ALWAYS_ON="1", HICS_FM_UI_LANGUAGE="ru")
        if (RUNTIME / "manifest.json").is_file():
            sys.path.insert(0, str(ROOT / "tooling/qt-wayland-runtime"))
            from runtime_validation import validate_runtime
            runtime = validate_runtime(RUNTIME)
            app_env["LD_LIBRARY_PATH"] = runtime.library_path
            app_env["QT_QPA_PLATFORM_PLUGIN_PATH"] = str(runtime.qpa_platform_plugin_path)
        places = json.loads(subprocess.check_output(
            [str(APP), "--places", "--json"], env=env, text=True, timeout=15))
        # Fresh profile: Recent section + action, Locations section, places rows, Trash.
        trash_index = 3 + len(places)
        app = subprocess.Popen([str(APP)], env=app_env,
                               stdout=log("app.log"), stderr=subprocess.STDOUT)
        stack.callback(stop, app)

        from gi.repository import Atspi
        application = until(lambda: app_root(app.pid), timeout=30)
        table = until(lambda: table_root(application), timeout=30)
        deadline = time.monotonic() + 25
        while not speech_events(speech):
            if orca.poll() is not None:
                raise RuntimeError(f"orca exited early with code {orca.returncode}")
            if time.monotonic() >= deadline:
                raise RuntimeError("no speech from Orca within 25s")
            time.sleep(0.1)

        import html
        import re

        def clean(value):
            value = re.sub(r"<[^>]+>", "", value or "")
            value = html.unescape(value).replace("\u2068", "").replace("\u2069", "")
            return re.sub(r"\s+", " ", value).strip()

        def key(code, *modifiers):
            for modifier in modifiers:
                keyboard(f"key {modifier} 1")
            try:
                keyboard(f"key {code} 1")
                keyboard(f"key {code} 0")
            finally:
                for modifier in reversed(modifiers):
                    keyboard(f"key {modifier} 0")

        def mark():
            return len(speech_events(speech))

        def spoken_since(index):
            rows = speech_events(speech)[index:]
            return [clean(row.get("text", "")) for row in rows if row.get("kind") == "speak"]

        def wait_speech(index, predicate, timeout=10):
            end = time.monotonic() + timeout
            while True:
                spoken = spoken_since(index)
                if predicate(spoken):
                    return spoken, True
                if time.monotonic() >= end:
                    return spoken, False
                time.sleep(0.1)

        def step_rows():
            try:
                return table.get_child_count()
            except Exception:
                return -1

        def type_into_focused(value):
            entry = until(lambda: focused_editable(application), timeout=5)
            if not entry.set_text_contents(value):
                raise RuntimeError("AT-SPI editable rejected input")
            until(lambda: Atspi.Text.get_text(entry, 0, -1) == value, timeout=5)

        def wait_rows(count, timeout=15):
            until(lambda: step_rows() == count, timeout=timeout)

        def selected_count():
            total = 0
            try:
                for index in range(table.get_child_count()):
                    item = table.get_child_at_index(index)
                    if item and item.get_state_set().contains(Atspi.StateType.SELECTED):
                        total += 1
            except Exception:
                return -1
            return total

        steps = []

        def record(number, keys, index, spoken, ok, state):
            steps.append({"step": number, "keys": keys, "speech": spoken,
                          "state": state, "verdict": "PASS" if ok else "FAIL",
                          "elapsed": round(time.monotonic() - started, 2)})
            print(f"{'PASS' if ok else 'FAIL'} step {number} [{time.monotonic()-started:.1f}s]: {spoken}",
                  flush=True)
            return ok

        started = time.monotonic()

        results = []

        # Step 1: launch, Orca announced the application window.
        index = 0

        def title_spoken(text):
            folded = text.casefold()
            return (any(token in folded for token in ("дед пихто", "ded pikhto", "hics"))
                    and any(word in folded for word in ("файлы", "files")))

        spoken, _ = wait_speech(index, lambda s: any(title_spoken(text) for text in s), timeout=10)
        results.append(record(1, "launch", index, spoken,
                              any(title_spoken(text) for text in spoken),
                              {"process": app.pid, "table": table.get_name(),
                               "note": "product window title is localized «Дед Пихто — Файлы»"}))

        # Step 2: Ctrl+L, ~/Documents, Enter.
        index = mark()
        key(38, 29)
        type_into_focused("~/Documents")
        key(28)
        wait_rows(42)
        until(lambda: focused_editable(application) is None, timeout=10)
        spoken, ok = wait_speech(index, lambda s: any(
            ("documents" in text.casefold() or "документ" in text.casefold())
            and "42" in text for text in s))
        results.append(record(2, "Ctrl+L, ~/Documents, Enter", index, spoken,
                              ok and step_rows() == 42,
                              {"rows": step_rows()}))

        # Step 3: one Down announces the second file with type, size and position 2 of 42.
        index = mark()
        key(108)
        spoken, ok = wait_speech(index, lambda s: any(
            "тест-01.txt" in text.casefold() and "2 из 42" in text
            and "текстовый документ" in text.casefold()
            and ("2 б" in text.casefold() or "2 байт" in text.casefold())
            and ("только что" in text.casefold() or "изменён" in text.casefold())
            for text in s))
        results.append(record(3, "Down", index, spoken,
                              ok and selected_count() == 1,
                              {"rows": step_rows(), "selected": selected_count(),
                               "speech_count": len(spoken)}))

        # Step 4: three rapid Downs coalesce into at most one announcement.
        index = mark()
        for _ in range(3):
            key(108)
        spoken, ok = wait_speech(index, lambda s: any("тест-04.txt" in text.casefold() for text in s))
        time.sleep(0.3)
        spoken = spoken_since(index)
        results.append(record(4, "Down x3", index, spoken,
                              ok and len(spoken) == 1
                              and any("5 из 42" in text for text in spoken)
                              and selected_count() == 1,
                              {"rows": step_rows(), "selected": selected_count(),
                               "note": "не более одного озвучивания на три быстрых шага"}))

        # Step 5: clear selection, then Ctrl+Space selects the current row.
        index = mark()
        key(57, 29, 42)
        key(57, 29)
        spoken, ok = wait_speech(index, lambda s: any(
            "1 из 42" in text and ("выделен" in text.casefold() or "selected" in text.casefold())
            for text in s))
        results.append(record(5, "Ctrl+Shift+Space, Ctrl+Space", index, spoken,
                              ok and selected_count() == 1,
                              {"rows": step_rows(), "selected": selected_count()}))

        # Step 6: Shift+Down extends to two selected rows.
        index = mark()
        key(108, 42)
        spoken, ok = wait_speech(index, lambda s: any(
            "2 из 42" in text and ("выделен" in text.casefold() or "selected" in text.casefold())
            for text in s))
        results.append(record(6, "Shift+Down", index, spoken,
                              ok and selected_count() == 2,
                              {"rows": step_rows(), "selected": selected_count()}))

        # Step 7: Ctrl+C copies the pair.
        index = mark()
        key(46, 29)
        spoken, ok = wait_speech(index, lambda s: any(
            "2" in text and ("буфер" in text.casefold() or "clipboard" in text.casefold()
                             or "скопир" in text.casefold() or "copied" in text.casefold())
            for text in s))
        results.append(record(7, "Ctrl+C", index, spoken, ok,
                              {"selected": selected_count()}))

        # Steps 8-9: navigate to ~/tmp, paste and wait for completion.
        index = mark()
        key(38, 29)
        type_into_focused("~/tmp")
        key(28)
        wait_rows(0)
        until(lambda: focused_editable(application) is None, timeout=10)
        time.sleep(0.1)
        key(47, 29)
        until(lambda: len(list((root / "home/tmp").iterdir())) == 2, timeout=15)
        expected_copy = {"Тест-04.txt": "4\n", "Тест-05.txt": "5\n"}
        spoken, ok_done = wait_speech(index, lambda s: any(
            "2" in text and ("заверш" in text.casefold() or "finished" in text.casefold()
                             or "готов" in text.casefold())
            for text in s), timeout=12)
        actual_copy = {p.name: p.read_text(encoding="utf-8")
                       for p in (root / "home/tmp").iterdir() if p.is_file()}
        ok8 = record(8, "Ctrl+L, ~/tmp, Enter, Ctrl+V", index, spoken,
                     any("2" in text and ("начат" in text.casefold() or "start" in text.casefold())
                         for text in spoken),
                     {"rows": step_rows(), "tmp": sorted(p.name for p in (root / "home/tmp").iterdir())})
        results.append(ok8)
        ok9 = record(9, "wait for completion", index, spoken,
                     ok_done and actual_copy == expected_copy,
                     {"tmp": actual_copy})
        results.append(ok9)

        # Step 10: Delete moves the pasted pair to Trash.
        index = mark()
        selected_before = selected_count()
        key(111)
        until(lambda: not any((root / "home/tmp").iterdir()), timeout=15)
        spoken, ok = wait_speech(index, lambda s: any(
            ("корзин" in text.casefold() or "trash" in text.casefold())
            and ("ctrl+z" in text.casefold() or "undo" in text.casefold()) for text in s))
        trash_files = sorted(p.name for p in (root / "data/Trash/files").iterdir())
        results.append(record(10, "Delete", index, spoken,
                              ok and selected_before == 2 and len(trash_files) == 4,
                              {"selected_before": selected_before, "trash": trash_files}))

        # Step 11: Ctrl+Z restores both items.
        index = mark()
        key(44, 29)
        until(lambda: len(list((root / "home/tmp").iterdir())) == 2, timeout=15)
        spoken, ok = wait_speech(index, lambda s: any(
            "2" in text and ("отмен" in text.casefold() or "restor" in text.casefold()
                             or "восстанов" in text.casefold())
            for text in s), timeout=20)
        restored = {p.name: p.read_text(encoding="utf-8")
                    for p in (root / "home/tmp").iterdir() if p.is_file()}
        results.append(record(11, "Ctrl+Z", index, spoken,
                              ok and restored == expected_copy,
                              {"tmp": restored,
                               "trash": sorted(p.name for p in (root / "data/Trash/files").iterdir())}))

        # Step 12: F6 to the places panel, Home, Down to Trash, Enter.
        index = mark()
        key(64)
        until(lambda: places_focused(application), timeout=5)
        key(102)  # Home, so the row index is independent of the previous folder.
        time.sleep(0.2)
        for _ in range(trash_index):
            key(108)  # Down, through the same rows in keyboard order.
        key(28)  # Return opens Trash.

        def trash_spoken(text):
            folded = text.casefold()
            return (("корзин" in folded or "trash" in folded)
                    and ("2 запис" in folded or "2 элемент" in folded or "2 entr" in folded)
                    and "восстанов" not in folded and "restor" not in folded)

        spoken, ok = wait_speech(index, lambda s: any(trash_spoken(text) for text in s),
                                 timeout=15)
        time.sleep(0.2)
        spoken = spoken_since(index)
        trash_files = sorted(p.name for p in (root / "data/Trash/files").iterdir())
        trash_info = sorted(p.name for p in (root / "data/Trash/info").iterdir())
        documents = sorted(p.name for p in (root / "home/Documents").iterdir())
        originals = (len(documents) == 42
                     and (root / "home/Documents/Отчёт.docx").stat().st_size == 1_234_567
                     and all((root / "home/Documents" / f"Тест-{number:02}.txt").read_text(
                         encoding="utf-8") == f"{number}\n" for number in range(1, 42)))
        results.append(record(12, "F6, Down to Trash, Enter", index, spoken,
                              ok and any(trash_spoken(text) for text in spoken)
                              and trash_files == ["control-a.txt", "control-b.txt"]
                              and trash_info == ["control-a.txt.trashinfo",
                                                 "control-b.txt.trashinfo"]
                              and originals,
                              {"places": len(places), "trash_index": trash_index,
                               "trash_files": trash_files, "trash_info": trash_info,
                               "documents": len(documents), "originals": originals}))

        dialog = {
            "binary": str(APP),
            "sha256": hashlib.sha256(APP.read_bytes()).hexdigest(),
            "qt": subprocess.check_output(["pkg-config", "--modversion", "Qt6Core"],
                                          text=True).strip(),
            "orca": subprocess.check_output(["orca", "--version"], text=True,
                                            stderr=subprocess.STDOUT).strip().splitlines()[-1],
            "locale": "ru_RU.UTF-8",
            "compositor": "labwc headless (isolated)",
            "backend": "real Orca + real AT-SPI2; speech recorded by fake speechd client",
            "steps": steps,
        }
        app_log = (root / "logs/app.log").read_text(encoding="utf-8", errors="replace")
        qml_errors = [line for line in app_log.splitlines()
                      if re.search(r"hics-fm-qml:|TypeError|ReferenceError|Ambiguous shortcut",
                                   line)]
        if qml_errors:
            print("FAIL application log:", *qml_errors[:5], flush=True)
            results.append(False)
        if len(steps) != 12 or any(row["verdict"] != "PASS" for row in steps):
            print("FAIL Orca protocol does not contain 12 passing steps", flush=True)
            results.append(False)
        dialog["review"] = {"steps": len(steps), "passing": sum(
            row["verdict"] == "PASS" for row in steps), "qml_errors": qml_errors}
        (OUT / "protocol.json").write_text(json.dumps(dialog, ensure_ascii=False, indent=2) + "\n",
                                           encoding="utf-8")
        passed = len(results) == 12 and all(results)
        print("PASS §5.3 Orca scenario" if passed else "FAIL §5.3 Orca scenario", flush=True)
        return 0 if passed else 1


def cleanup_leftovers(out: Path) -> None:
    """Stop user-owned helper processes spawned in this private stand."""
    marker = str(out).encode()
    for entry in Path("/proc").iterdir():
        if not entry.name.isdigit() or int(entry.name) == os.getpid():
            continue
        try:
            env = (entry / "environ").read_bytes()
        except OSError:
            continue
        if marker in env:
            try:
                os.kill(int(entry.name), 15)
            except OSError:
                pass


def main() -> int:
    if not INSIDE:
        if OUT.exists():
            raise SystemExit(f"output directory exists: {OUT}")
        OUT.mkdir(parents=True, mode=0o700)
        fixture(OUT / "root")
        env = dict(os.environ)
        env.update({
            "HOME": str(OUT / "root/home"),
            "XDG_RUNTIME_DIR": str(OUT / "root/run"),
            "XDG_CONFIG_HOME": str(OUT / "root/config"),
            "XDG_DATA_HOME": str(OUT / "root/data"),
            "XDG_STATE_HOME": str(OUT / "root/state"),
            "XDG_CACHE_HOME": str(OUT / "root/cache"),
            "TMPDIR": str(OUT / "root/run"),
        })
        try:
            return subprocess.call(["dbus-run-session", "--", sys.executable, "-B",
                                    str(Path(__file__).resolve()), str(APP), str(OUT), "--inside"],
                                   env=env)
        finally:
            cleanup_leftovers(OUT / "root")
    return run_inside()


if __name__ == "__main__":
    sys.exit(main())
