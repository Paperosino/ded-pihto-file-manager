"""Private desktop registry and executable peers for the offscreen chooser."""
import json
import os
from pathlib import Path
import subprocess
from fixture_checks import expect_equal, fixture_check


def install(private, env):
    apps=private/"data/applications"
    apps.mkdir(parents=True,exist_ok=True)
    (private/"config").mkdir(exist_ok=True)
    system=private/"desktop-data"
    system.mkdir()
    (system/"mime").symlink_to("/usr/share/mime")
    tools=private/"tools"
    tools.mkdir()
    env.update(XDG_DATA_DIRS=str(system),XDG_CONFIG_DIRS=str(system),
               PATH=str(tools)+":/usr/bin:/bin",HICS_FM_HANDLER_RECEIPT=str(private/"received"))
    for name in ("hics-launch","xdg-terminal-exec","qa-editor"):
        path=tools/name
        path.write_text("""#!/usr/bin/python3
import json, os, sys
from pathlib import Path
root=Path(__file__).parent.parent/"received"
if "HICS_FM_HANDLER_RECEIPT" in os.environ: sys.exit(22)
tool=Path(sys.argv[0]).name
(root.parent/tool).write_text(json.dumps(sys.argv[1:]))
if tool=="qa-editor":
    root.touch()
else:
    start=2 if tool=="hics-launch" else 1
    os.execv(sys.argv[start],sys.argv[start:])
""")
        path.chmod(0o700)
    if env.get("HICS_FM_TEST_ROUTE")=="NATIVE":
        (tools/"hics-launch").unlink()
        # The visual observer uses /usr/bin/env bash. Keep the system launcher off PATH.
        (tools/"bash").symlink_to("/usr/bin/bash")
        env["PATH"]=str(tools)
        env["DBUS_SESSION_BUS_ADDRESS"]="unix:path="+str(private/"absent")
    for name in ("unsafe","viewer","terminal","wrong","missing","removed"):
        kind="image/png" if name=="wrong" else "text/plain"
        check="qa-never-installed" if name=="missing" else "qa-editor"
        title="Terminal Editor" if name=="terminal" else "Text Viewer"
        (apps/f"qa-{name}.desktop").write_text(f"""[Desktop Entry]
Type=Application
Name={title}
TryExec={check}
MimeType={kind};
Exec=qa-editor "two words" %i %c %k %f
Terminal={'true' if name=='terminal' else 'false'}
Icon=qa-icon
""")
    (apps/"qa-unsafe.desktop").chmod(0o664)
    with (apps/"qa-viewer.desktop").open("a") as out:
        out.write("Actions=Inspect;\n[Desktop Action Inspect]\nName=Inspect\nExec=qa-editor inspect %u\n")
    subprocess.run(["update-desktop-database",str(apps)],check=True)
    config="[Added Associations]\ntext/plain=qa-terminal.desktop;\n[Removed Associations]\ntext/plain=qa-removed.desktop;\n"
    if env.get("HICS_FM_TEST_FALLBACK")=="1":
        config="[Removed Associations]\ntext/plain=qa-removed.desktop;\n"
    else:
        (system/"mimeapps.list").write_text("[Default Applications]\ntext/plain=qa-terminal.desktop;\n")
        config+="[Default Applications]\ntext/plain=qa-viewer.desktop;\n"
    (private/"config/mimeapps.list").write_text(config)


def verify(private,home,stderr,route):
    fixture_check("PASS handler selection and launch","in",stderr)
    import xml.etree.ElementTree as ET
    import sqlite3
    database=private/"cache/hics-fm/meta.sqlite"
    file_info=(home/"file2.txt").stat()
    with sqlite3.connect(database.as_uri()+"?mode=ro", uri=True) as db:
        counters=db.execute("SELECT dev,ino,value FROM own_attr WHERE field='local.opened'").fetchall()
    expect_equal(counters, [(file_info.st_dev,file_info.st_ino,"1")],case="private successful launch count")
    expect_equal(os.getxattr(home/"file2.txt","user.hics.opened"),b"1",case="portable opened count after launch")
    fixture_check(os.getxattr(home/"file2.txt","user.hics.opened-at-ns").decode(), "!=", "", invariant="portable open timestamp after launch")
    recent=private/"data/recently-used.xbel"
    from gi.repository import GLib
    reader=GLib.BookmarkFile.new()
    reader.load_from_file(str(recent))
    expect_equal(reader.get_uris(),[(home/"file2.txt").as_uri()],case="GLib recent URI")
    expect_equal(reader.get_applications((home/"file2.txt").as_uri()),["HICS Files"],case="GLib recent application")
    entries=ET.parse(recent).getroot().findall("bookmark")
    expect_equal([v.attrib["href"] for v in entries],[(home/"file2.txt").as_uri()],case="recent successful dispatch")
    expect_equal(recent.stat().st_mode & 0o777,0o600,case="private desktop history")
    tools=private/"tools"
    expected=["two words","--icon","qa-icon","Terminal Editor",str(private/"data/applications/qa-terminal.desktop"),str(home/"file2.txt")]
    if route:
        expected[3:5]=["Text Viewer",str(private/"data/applications/qa-viewer.desktop")]
        if route=="ACTION":
            expected=["inspect",(home/"file2.txt").as_uri()]
        expect_equal(json.loads((private/"qa-editor").read_text()),expected,case=route)
        expect_equal((private/"hics-launch").exists(),route!="NATIVE",case="launcher")
        return
    for name,prefix in [("qa-editor",[]),("xdg-terminal-exec",[str(tools/"qa-editor")]),
                        ("hics-launch",["--",str(tools/"xdg-terminal-exec"),str(tools/"qa-editor")])]:
        expect_equal(json.loads((private/name).read_text()),prefix+expected,case=name)
    import configparser
    config=configparser.ConfigParser(interpolation=None)
    config.read(private/"config/mimeapps.list")
    expect_equal(config["Default Applications"]["text/plain"].split(";")[0],"qa-terminal.desktop",case="persisted MIME choice")
    print("PASS handler argv terminal and association")
