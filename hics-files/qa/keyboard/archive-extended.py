"""Independent disk oracle for the keyboard archive scenarios. No Qt imports."""
from pathlib import Path
import re
import runpy
import stat
import subprocess
import sys
import tempfile
import zipfile

MODES = ("zip", "tar.zst", "7z", "rar4", "rar5", "cancel", "confirm", "extract", "temporary", "undo", "undo-replaced")
PAYLOAD = bytes(range(256)) + b"\x00archive\xff\n"
MEMBER = "nested/data.bin"


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def contents(path, names):
    require(stat.S_ISDIR(path.lstat().st_mode), f"expected real directory {path}")
    require({p.name for p in path.iterdir()} == set(names), f"wrong entries in {path}")


def regular(path, expected):
    info = path.lstat()
    require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1 and info.st_size == len(expected),
            f"unexpected type, links or length: {path}")
    require(path.read_bytes() == expected, f"bytes changed: {path}")


def prepare(root, archive):
    mode = root.name
    with tempfile.TemporaryDirectory(dir=root.parent) as tmp:
        source = Path(tmp) / MEMBER
        source.parent.mkdir()
        source.write_bytes(PAYLOAD)
        if mode in ("rar4", "rar5"):
            fixtures = Path(__file__).resolve().parents[2] / "crates/hics-fm-testkit/fixtures/archive"
            make_rar = runpy.run_path(str(fixtures / "rar.py"))[mode]
            archive.write_bytes(make_rar(MEMBER.encode(), PAYLOAD))
        elif mode == "tar.zst":
            subprocess.run(["tar", "--zstd", "-cf", archive, MEMBER], cwd=tmp, check=True)
        elif mode in ("7z", "confirm", "cancel"):
            # Disposable fixture only. Do not send a password in the argument vector.
            options = [] if mode == "7z" else ["-tzip", "-mem=ZipCrypto", "-p"]
            subprocess.run(["7z", "a", *options, archive, MEMBER], cwd=tmp, check=True,
                           input=b"keytest\nkeytest\n" if options else b"", stdout=subprocess.DEVNULL)
            if options:
                with zipfile.ZipFile(archive) as z:
                    require(z.getinfo(MEMBER).flag_bits & 1, "unencrypted password fixture")
                    require(z.read(MEMBER, pwd=b"keytest") == PAYLOAD, "invalid password fixture")
        else:
            with zipfile.ZipFile(archive, "x", zipfile.ZIP_DEFLATED) as z:
                z.writestr(MEMBER, PAYLOAD)
    # This file stays outside the application's namespace.
    with (root.parent / (mode + ".original")).open("xb") as out:
        out.write(archive.read_bytes())


def verify(root, archive):
    mode = root.name
    home, storage = root / "home", root / "storage"
    beside = mode in ("extract", "confirm")
    expected = ["bundle"] if beside else []
    if mode == "undo-replaced":
        expected = ["bundle", "saved"]
    contents(home, [archive.name, *expected])
    regular(archive, (root.parent / (mode + ".original")).read_bytes())
    if mode in ("undo", "undo-replaced"):
        regular(root / "before-undo", PAYLOAD)
        contents(storage, [])
        trash = root / "data/Trash"
        if mode == "undo":
            contents(trash / "files", ["bundle"])
            contents(trash / "info", ["bundle.trashinfo"])
            info = trash / "info/bundle.trashinfo"
            require(stat.S_ISREG(info.lstat().st_mode) and info.stat().st_size < 4096,
                    "invalid trash metadata")
            require(re.fullmatch(rb"\[Trash Info\]\nPath=/work/home/bundle\nDeletionDate=[0-9T:-]+\n",
                                 info.read_bytes()), "wrong original trash path")
            target = trash / "files/bundle"
        else:
            contents(home / "bundle", ["keep"])
            regular(home / "bundle/keep", b"replacement")
            target = home / "saved"
            for folder in ("files", "info"):
                try:
                    contents(trash / folder, [])
                except FileNotFoundError:
                    pass
    elif mode == "temporary":
        names = [p.name for p in storage.iterdir()]
        require(len(names) == 1 and re.fullmatch(r"hics-extract-[0-9a-f]{32}", names[0]),
                "missing or unexpected temporary destination")
        target = storage / names[0]
        require(stat.S_IMODE(target.lstat().st_mode) == 0o700, "temporary mode must be 0700")
        regular(root / "opened", ("/var/tmp/" + target.name).encode())
    else:
        contents(storage, [])
        if not beside:
            return
        target = home / "bundle"
    contents(target, ["nested"])
    contents(target / "nested", ["data.bin"])
    regular(target / MEMBER, PAYLOAD)


def run(stage, root):
    mode = root.name
    require(mode in MODES and stage in ("prepare", "verify"), "invalid archive case")
    ext = {"rar4": "rar", "rar5": "rar", "7z": "7z", "tar.zst": "tar.zst"}.get(mode, "zip")
    archive = root / "home" / ("bundle." + ext)
    (prepare if stage == "prepare" else verify)(root, archive)


def selftest():
    from unittest import TestCase
    check = TestCase()
    with tempfile.TemporaryDirectory() as tmp:
        for mode in MODES:
            root = Path(tmp) / mode
            home = root / "home"
            home.mkdir(parents=True)
            storage = root / "storage"
            storage.mkdir()
            run("prepare", root)
            if mode in ("extract", "confirm", "temporary"):
                with check.assertRaises(ValueError):
                    run("verify", root)
                target = storage / ("hics-extract-" + "a"*32) if mode == "temporary" else home / "bundle"
                target.mkdir(mode=0o700)
                if mode == "temporary":
                    (root / "opened").write_text("/var/tmp/" + target.name)
                (target / "nested").mkdir()
                member = target / MEMBER
                member.write_bytes(PAYLOAD[::-1])
                with check.assertRaises(ValueError):
                    run("verify", root)
                member.unlink()
                member.symlink_to(home / "bundle.zip")
                with check.assertRaises(ValueError):
                    run("verify", root)
                member.unlink()
                member.write_bytes(PAYLOAD)
                if mode == "temporary":
                    target.chmod(0o755)
                    with check.assertRaises(ValueError):
                        run("verify", root)
                    target.chmod(0o700)
                    (root / "opened").write_text("/var/tmp/hics-extract-" + "b"*32)
                    with check.assertRaises(ValueError):
                        run("verify", root)
                    (root / "opened").write_text("/var/tmp/" + target.name)
            if mode in ("undo", "undo-replaced"):
                if mode == "undo":
                    target = root / "data/Trash/files/bundle"
                    info = root / "data/Trash/info/bundle.trashinfo"
                    info.parent.mkdir(parents=True)
                    info.write_bytes(b"[Trash Info]\nPath=/work/home/bundle\nDeletionDate=2026-12-29T05:30:00\n")
                else:
                    target = home / "saved"
                    (home / "bundle").mkdir()
                    (home / "bundle/keep").write_bytes(b"replacement")
                (target / "nested").mkdir(parents=True)
                (target / MEMBER).write_bytes(PAYLOAD)
                (root / "before-undo").write_bytes(PAYLOAD[::-1])
                with check.assertRaises(ValueError):
                    run("verify", root)
                (root / "before-undo").write_bytes(PAYLOAD)
                (target / MEMBER).write_bytes(PAYLOAD[::-1])
                with check.assertRaises(ValueError):
                    run("verify", root)
                (target / MEMBER).write_bytes(PAYLOAD)
            run("verify", root)
            (home / ".leftover.partial").touch()
            with check.assertRaises(ValueError):
                run("verify", root)
            (home / ".leftover.partial").unlink()
            next(home.glob("bundle.*")).write_bytes(b"damaged")
            with check.assertRaises(ValueError):
                run("verify", root)
    print("PASS archive oracle fixtures and mutations", len(MODES))


if __name__ == "__main__":
    if sys.argv[1:] == ["--selftest"]:
        selftest()
    else:
        run(sys.argv[1], Path(sys.argv[2]).absolute())
