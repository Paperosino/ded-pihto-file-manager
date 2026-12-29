"""Independent checks for NAV-104 and NAV-107. No access to application objects."""
import json
from pathlib import Path
import re
import sys
import tempfile
import tomllib

PAYLOAD = bytes(range(256)) + b"\x00orthodox\xff\n"
SENTINEL = b"existing destination file\n"
LEAVES = "abc"
HOME = "/work/home"


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def prepare(root):
    if root.name == "orthodox":
        for name in "ab":
            (root / "home" / name).mkdir()
        (root / "home/a/payload.bin").write_bytes(PAYLOAD)
        (root / "home/b/sentinel").write_bytes(SENTINEL)
    elif root.name == "spatial":
        for name in LEAVES:
            path = root / "home" / name
            path.mkdir()
            (path / f"{name}.txt").write_bytes(name.encode())
    else:
        raise ValueError("unknown fixture")


def files(root, expected):
    for directory, contents in expected.items():
        path = root / "home" / directory
        require(not path.is_symlink() and {p.name for p in path.iterdir()} == set(contents),
                f"unexpected directory contents {directory}")
        for name, value in contents.items():
            item = path / name
            require(not item.is_symlink() and item.is_file() and item.read_bytes() == value,
                    f"unexpected file {item}")


def verify(root):
    config = tomllib.loads((root / "config/hics-fm/config.toml").read_text())
    if root.name == "orthodox":
        keys = config["kbd"]
        require(keys["scheme"] == "orthodox" and not keys.get("bindings") and not keys.get("disabled"),
                "expected the unmodified Orthodox preset")
        files(root, {"a": {"payload.bin": PAYLOAD}, "b": {"sentinel": SENTINEL, "payload.bin": PAYLOAD}})
        require(not (root / "home/a/payload.bin").samefile(root / "home/b/payload.bin"),
                "destination is a hard link")
        return
    require(root.name == "spatial", "unknown fixture")
    files(root, {name: {f"{name}.txt": name.encode()} for name in LEAVES})
    observations = {p.name: json.loads(p.read_bytes()) for p in (root / "proof").iterdir()}
    require(set(observations) == {"recheck", "release"} | {
        f"{leaf}.{stage}" for leaf in LEAVES for stage in ("ready", "held", "done")
    }, "missing or extra observations")
    parent = observations["recheck"]
    require(parent["path"] == HOME and parent["entry"] == HOME + "/a" and parent["session"] == "",
            "parent navigated while spatial")
    require(observations["release"] == dict(parent, path=HOME + "/a", entry=HOME + "/a/a.txt"),
            "ordinary navigation did not resume in the parent")
    pids = {parent["pid"]}
    sessions = set()
    for leaf in LEAVES:
        obs = observations[f"{leaf}.ready"]
        require(obs == observations[f"{leaf}.held"] == observations[f"{leaf}.done"],
                "child changed or closed during rendezvous")
        require(obs["path"] == f"{HOME}/{leaf}" and obs["entry"] == f"{HOME}/{leaf}/{leaf}.txt",
                "wrong folder or wrong row")
        require(re.fullmatch(r"views-[0-9a-f]{32}\.json", obs["session"]), "wrong child session")
        pids.add(obs["pid"])
        sessions.add(obs["session"])
    require(len(pids) == 4 and all(type(pid) is int and pid > 0 for pid in pids), "reused PID")
    require(len(sessions) == 3, "reused window session")


def self_test():
    def reject(root):
        try:
            verify(root)
        except ValueError:
            return
        raise AssertionError("corrupt evidence accepted")

    with tempfile.TemporaryDirectory() as tmp:
        for mode in ("orthodox", "spatial"):
            root = Path(tmp) / mode
            (root / "home").mkdir(parents=True)
            (root / "config/hics-fm").mkdir(parents=True)
            proof = root / "proof"
            proof.mkdir()
            config = root / "config/hics-fm/config.toml"
            config.write_text('version=1\n[kbd]\nscheme="orthodox"\n' if mode == "orthodox" else "version=1\n")
            prepare(root)
            if mode == "orthodox":
                copy = root / "home/b/payload.bin"
                copy.write_bytes(PAYLOAD)
                verify(root)
                config.write_text('[kbd]\nscheme="default"\n')
                reject(root)
                config.write_text('[kbd]\nscheme="orthodox"\n')
                copy.write_bytes(b"bad")
                reject(root)
                copy.unlink()
                copy.hardlink_to(root / "home/a/payload.bin")
                reject(root)
                continue
            parent = dict(pid=1, session="", path=HOME, entry=HOME + "/a")
            (proof / "recheck").write_text(json.dumps(parent))
            (proof / "release").write_text(json.dumps(dict(parent, path=HOME + "/a", entry=HOME + "/a/a.txt")))
            for pid, leaf in enumerate(LEAVES, 2):
                child = dict(pid=pid, session=f"views-{pid:032x}.json", path=f"{HOME}/{leaf}",
                             entry=f"{HOME}/{leaf}/{leaf}.txt")
                for stage in ("ready", "held", "done"):
                    (proof / f"{leaf}.{stage}").write_text(json.dumps(child))
            verify(root)
            (proof / "release").write_text(json.dumps(parent))
            reject(root)
            (proof / "release").write_text(json.dumps(dict(parent, path=HOME + "/a", entry=HOME + "/a/a.txt")))
            for change in (dict(pid=2), dict(session=f"views-{2:032x}.json"), dict(entry=HOME + "/b/b.txt")):
                for stage in ("ready", "held", "done"):
                    (proof / f"c.{stage}").write_text(json.dumps(child | change))
                reject(root)
            for stage in ("ready", "held", "done"):
                (proof / f"c.{stage}").write_text(json.dumps(child))
            (proof / "c.held").unlink()
            reject(root)
    print("PASS layout-keys synthetic evidence checks")


if __name__ == "__main__":
    if sys.argv[1:] == ["--self-test"]:
        self_test()
    else:
        operation, base = sys.argv[1:]
        {"prepare": prepare, "verify": verify}[operation](Path(base))
