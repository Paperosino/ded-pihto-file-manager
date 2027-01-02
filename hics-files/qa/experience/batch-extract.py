"""Generate independent damaged, same-stem and mixed-root archives. Compare the approved paths."""
from pathlib import Path
import io
import json
import sys
import tarfile
import zipfile

base = Path(sys.argv[1])
home = base / "home"
if sys.argv[2] == "setup":
    with tarfile.open(home / "same.tar", "w") as archive:
        data = b"tar bytes"
        entry = tarfile.TarInfo("wrap/note.txt")
        entry.size = len(data)
        archive.addfile(entry, io.BytesIO(data))
    with zipfile.ZipFile(home / "same.zip", "w") as archive:
        archive.writestr("wrap/note.txt", b"zip bytes")
    damaged = home / "partial.zip"
    with zipfile.ZipFile(damaged, "w") as archive:
        archive.writestr("good.txt", b"verified")
        archive.writestr("broken.txt", b"corrupt me")
    damaged.write_bytes(damaged.read_bytes().replace(b"corrupt me", b"changed!!!"))
    with zipfile.ZipFile(home / "mixed.zip", "w") as archive:
        archive.writestr("a", b"first")
        archive.writestr("b", b"second")

else:
    plan = {Path(key).name: rows for key, rows in json.loads((base / "plan.json").read_text()).items()}
    if sys.argv[2] == "unpack-invalid":
        assert not (home / "zzz").exists()
        assert (home / "zzz.zip").read_bytes() == b"not a zip"
    keep = sys.argv[2] == "unpack-keep"
    race = sys.argv[2] == "unpack-race"
    note = "wrap/note.txt" if keep else "note.txt"
    expected = ["wrap/", note] if keep else [note]
    assert plan == {"partial": ["good.txt", "broken.txt"], "same": expected, "same (2)": expected, "mixed": ["a", "b"]}, plan
    assert not (home / "partial").exists()
    stage, = home.glob(".hics-extract-*.partial")
    assert [p.name for p in stage.iterdir()] == ["good.txt"]
    assert (stage / "good.txt").read_bytes() == b"verified"
    assert {(home / folder / note).read_bytes() for folder in ("same", "same (2)")} == {b"tar bytes", b"zip bytes"}
    if race:
        assert (home / "mixed").read_bytes() == b"keep"
    else:
        assert (home / "mixed/a").read_bytes() == b"first"
        assert (home / "mixed/b").read_bytes() == b"second"
    for folder in ("same", "same (2)") if race else ("same", "same (2)", "mixed"):
        root = home / folder
        actual = {str(p.relative_to(root)) + ("/" if p.is_dir() else "") for p in root.rglob("*")}
        assert actual == set(plan[folder]), actual
    print("PASS all planned paths, isolated CRC failure, independent payloads")
