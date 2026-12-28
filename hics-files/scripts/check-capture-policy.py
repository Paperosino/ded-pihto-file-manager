#!/usr/bin/env python3
"""REQ-INT-125. Reject direct capture and require review of new portal flows."""
from pathlib import Path
import re
import sys

from fixture_checks import expect_equal

ROOT = Path(__file__).resolve().parents[1]
APP = Path("crates/hics-fm-qt/cpp/application.cpp")
EXTENSIONS = {".rs", ".cpp", ".c", ".cc", ".cxx", ".h", ".hpp", ".inc", ".qml",
              ".js", ".mjs", ".py", ".sh", ".toml", ".cmake", ".desktop", ".in",
              ".hh", ".hxx", ".ipp", ".qmltypes", ".xml", ".portal", ".service"}
CHECK = re.compile(r"^void SmokeProbe::check\(\) \{.*?^}$", re.M | re.S)
INCLUDE = re.compile(r'^[ \t]*#[ \t]*include[ \t]*["<](?:[^">\n]*/)?(smoke_\w+\.inc)[">]', re.M)
LOCAL_INCLUDE = re.compile(r'^[ \t]*#[ \t]*include[ \t]*"(?:\./)?(smoke_\w+\.inc)"', re.M)
LOCAL = re.compile(r"\b(?:window->grabWindow|(?:contentItem\(\)|fixture|target)->grabToImage)\(\)")
DIRECT = re.compile(
    r"grabWindow|grabToImage|grabFramebuffer|\b(?:Screen|Window)Capture\s*\{|"
    r"QScreenCapture|QWindowCapture|ImageGrab\s*\.\s*grab|"
    r"gdk_pixbuf_get_from_window|gdk_pixbuf_get_from_drawable|xcb_composite_name_window_pixmap|"
    r"X(?:Shm)?Get(?:Sub)?Image|xcb_(?:shm_)?get_image|XCompositeNameWindowPixmap|"
    r"screencopy|image[_-]copy[_-]capture|export[_-]dmabuf|x11grab|ximagesrc|kmsgrab|"
    r"org\.gnome\.Shell\.Screenshot|org\.kde\.KWin\.ScreenShot|"
    r"\b(?:grim|grimshot|scrot|xwd|flameshot|spectacle|gnome-screenshot|wf-recorder)\b",
    re.I,
)
REVIEW = re.compile(
    r"org\.freedesktop\.portal\.Screenshot|xdp_portal_take_screenshot|"
    r"screen_?cast|pipewire|take_?screenshot|share_?screen|screen_?share|"
    r"\bscreenshot\s*(?:\(|::)|ashpd::desktop::screenshot|"
    r"\b(?:xcap|screenshots|scrap)\s*(?:::|=)|\b(?:capture_screen|screen_capture)\b|"
    r"\bpw_stream_connect\b", re.I,
)


def violations(path, source, smoke=False):
    if smoke:
        source = LOCAL.sub("", source)
    for pattern, reason in [(DIRECT, "direct capture forbidden"),
                            (REVIEW, "new capture flow requires portal review")]:
        for match in pattern.finditer(source):
            line = source.count("\n", 0, match.start()) + 1
            yield f"{path}:{line}: {reason} ({match.group()})"


def audit(files):
    app = files[APP]
    body = CHECK.search(app)
    if not body:
        yield "SmokeProbe::check scope changed, review test exceptions"
        return
    pending = LOCAL_INCLUDE.findall(body.group())
    smoke = set()
    while pending:
        path = APP.parent / pending.pop()
        if path not in files:
            yield f"{path}: missing SmokeProbe include"
            continue
        if path not in smoke:
            smoke.add(path)
            pending.extend(LOCAL_INCLUDE.findall(files[path]))

    for path, source in files.items():
        if path == APP:
            source = CHECK.sub(lambda m: LOCAL.sub("", m.group()), source, count=1)
        if path not in smoke:
            for name in INCLUDE.findall(CHECK.sub("", source, count=1) if path == APP else source):
                if APP.parent / name in smoke:
                    yield f"{path}: {name} reused outside SmokeProbe"
        yield from violations(path, source, path in smoke)


def fixtures():
    snippet = APP.parent / "smoke_sample.inc"
    body = 'void SmokeProbe::check() {\n#include "smoke_sample.inc"\nwindow->grabWindow();\n}\n'
    files = {APP: body, snippet: "target->grabToImage();"}
    expect_equal(list(audit(files)), [], case="own smoke window")
    nested = APP.parent / "smoke_nested.inc"
    chain = {**files, snippet: '# include "./smoke_nested.inc"', nested: files[snippet]}
    expect_equal(list(audit(chain)), [], case="nested smoke include")
    for path in (APP, APP.parent / "other.cpp"):
        reused = chain.get(path, "") + '#include<cpp/smoke_nested.inc>'
        expect_equal(list(audit({**chain, path: reused})),
                     [f"{path}: smoke_nested.inc reused outside SmokeProbe"], case=str(path))
    expect_equal(list(audit({APP: body})), [f"{snippet}: missing SmokeProbe include"],
                 case="missing smoke include")
    for path, code in [
        (APP, "window->grabWindow();"),
        (snippet, "screen->grabWindow(0);"),
        (snippet, "XShmGetImage(display, id);"),
        (APP.parent / "smoke_other.inc", "target->grabToImage();"),
        (Path("Panel.qml"), "item.grabToImage(callback)"),
        (Path("Panel.qml"), "ScreenCapture { active: true }"),
        (Path("Panel.qml"), "WindowCapture { active: true }"),
        (Path("capture.py"), "ImageGrab.grab()"),
        (Path("capture.c"), "gdk_pixbuf_get_from_window(root,0,0,w,h);"),
        (Path("capture.c"), "xcb_composite_name_window_pixmap(c,w,p);"),
        (Path("Cargo.toml"), 'xcap = "1"'),
        (Path("capture.rs"), "use screenshots::Screen;"),
        (Path("capture.c"), "pw_stream_connect(stream);"),
        (Path("interface.xml"), '<method name="OpenPipeWireRemote"/>'),
        (Path("capture.rs"), 'Command::new("/usr/bin/grim")'),
        (APP, "zwlr_screencopy_manager_v1_capture_output();"),
        (APP, "shareScreen();"),
        (APP, '"org.freedesktop.portal.ScreenCast"'),
        (APP, '"org.freedesktop.portal.Screenshot"; XGetImage();'),
    ]:
        errors = list(audit({**files, path: files.get(path, "") + code}))
        expect_equal(len(errors), 2 if "XGetImage" in code else 1, case=code)


def main():
    fixtures()
    paths = [ROOT / "Cargo.toml", ROOT / "CMakeLists.txt"]
    for directory in ("crates", "native", "qml", "data"):
        folder = ROOT / directory
        if not folder.is_dir():
            sys.exit(f"missing source directory: {directory}")
        paths.extend(p for p in sorted(folder.rglob("*"))
                     if (p.suffix.lower() in EXTENSIONS or p.name == "CMakeLists.txt")
                     and p.is_file())
    errors = list(audit({p.relative_to(ROOT): p.read_text(encoding="utf-8") for p in paths}))
    if errors:
        sys.exit("\n".join(errors))
    print(f"REQ-INT-125: {len(paths)} files checked, no unreviewed capture markers")


if __name__ == "__main__":
    main()
