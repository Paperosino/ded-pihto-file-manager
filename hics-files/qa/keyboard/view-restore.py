"""Independent disk checks between keyboard sessions. Never seed views.json."""
import json
from pathlib import Path
import sys
import tempfile

FILES = {"akeep": b"longest", "drop": b"xx", "zkeep": b"z"}
EXPECTED = {
    "a": dict(mode="details", detailColumns=[True, False], zoom=40, sortField=1,
              sortDescending=False, savedFilter=["keep", 0, False]),
    "b": dict(mode="details", detailColumns=[False, True], zoom=24, sortField=0,
              sortDescending=False, savedFilter=None),
}


def prepare(root):
    for leaf in EXPECTED:
        folder = root / "home" / leaf
        folder.mkdir()
        for name, data in FILES.items():
            (folder / name).write_bytes(data)


def verify(root, document):
    if document["paneSession"]["use_modes"] is not True:
        raise ValueError("folder modes disabled")
    for leaf, expected in EXPECTED.items():
        folder = root / "home" / leaf
        actual = document["views"][f"file:///work/home/{leaf}"]
        for field, value in expected.items():
            if json.dumps(actual[field]) != json.dumps(value):
                raise ValueError(f"{leaf}: wrong {field}: {actual[field]!r}")
        if folder.is_symlink() or set(p.name for p in folder.iterdir()) != set(FILES):
            raise ValueError(f"unexpected directory contents in {leaf}")
        for name, data in FILES.items():
            path = folder / name
            if path.is_symlink() or not path.is_file() or path.read_bytes() != data:
                raise ValueError(f"changed {leaf}/{name}")


def self_test():
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        (root / "home").mkdir()
        prepare(root)
        views = {f"file:///work/home/{k}": v.copy() for k, v in EXPECTED.items()}
        document = {"views": views, "paneSession": {"use_modes": True}}
        verify(root, document)
        for state in views.values():
            for field, value in state.items():
                state[field] = {"mode": "icons", "zoom": 32, "detailColumns": [False, False],
                                "sortField": 2, "sortDescending": True,
                                "savedFilter": ["drop", 0, False]}[field]
                try:
                    verify(root, document)
                except ValueError:
                    state[field] = value
                else:
                    raise AssertionError(f"accepted corrupted {field}")
        (root / "home/a/drop").write_bytes(b"changed")
        try:
            verify(root, document)
        except ValueError:
            print("PASS view-restore disk oracle rejected 12 field mutations and changed input")
        else:
            raise AssertionError("accepted changed file")


if __name__ == "__main__":
    if sys.argv[1:] == ["--self-test"]:
        self_test()
    else:
        phase, directory = sys.argv[1:]
        root = Path(directory)
        if phase == "prepare":
            prepare(root)
        elif phase in ("configure", "restart"):
            path = root / "config/hics-fm/views.json"
            if path.is_symlink() or not path.is_file():
                raise ValueError("views.json missing or indirect")
            raw = path.read_bytes()
            verify(root, json.loads(raw))
            with (root / f"{phase}.json").open("xb") as snapshot:
                snapshot.write(raw)
        else:
            sys.exit("expected prepare, configure or restart")
