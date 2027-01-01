#!/usr/bin/env python3
"""Run the compiled real QML root against a private fixture home, never the host UI."""
from fixture_checks import fixture_check
import argparse
from fixture_checks import expect_equal
import json
import os
import shutil
import stat
import struct
import zlib
from pathlib import Path
import subprocess
import tempfile
import time
import signal
import sys

root = Path(__file__).resolve().parents[1]
parser = argparse.ArgumentParser()
parser.add_argument("--binary", type=Path, default=root / "target/debug/hics-fm-app")
parser.add_argument("--output", type=Path, required=True)
parser.add_argument("--journal-fixture", choices=("pending", "corrupt", "reviewed", "gui-reviewed", "gui-copy-reviewed", "warnings"))
parser.add_argument("--cli-binary", type=Path, default=root / "target/debug/hics-fm-cli")
parser.add_argument("--live-times", action="store_true", help="separate real 30s clock/activation acceptance (up to 60s)")
parser.add_argument("--weston-prefix", type=Path, help="Private native Weston prefix; use with --live-times or --standalone")
parser.add_argument("--standalone", action="store_true", help="Native Wayland folder sort without shell, X11 or portal services")
parser.add_argument("--shared-delete", choices=("hardlink", "reflink"))
parser.add_argument("--copy-reflink", choices=("true", "false"))
parser.add_argument("--report-toolbar", action="store_true",
                    help="exercise direct report controls in a dedicated two-action toolbar profile")
args = parser.parse_args()
if args.copy_reflink and os.environ.get("HICS_FM_SMOKE_COPY_JOB") != "1":
    parser.error("--copy-reflink requires COPY_JOB")
if args.standalone:
    if not args.weston_prefix or args.live_times or args.journal_fixture or any(
            key.startswith("HICS_FM_SMOKE_") for key in os.environ):
        parser.error("--standalone requires a private Weston prefix and an isolated scenario")
    os.environ["HICS_FM_SMOKE_SORT"] = "1"
if args.weston_prefix and not (args.standalone or args.live_times or os.environ.get("HICS_FM_SMOKE_LIVE_TIMES") == "1"):
    parser.error("--weston-prefix requires --live-times or --standalone")
output = args.output.resolve()
output.parent.mkdir(parents=True, exist_ok=True)
def object_identity(metadata):
    return {"device_major": os.major(metadata.st_dev), "device_minor": os.minor(metadata.st_dev), "inode": metadata.st_ino, "birth": None}

def directory_metadata_policy(source, target, allow_warnings=False):
    def stamp(value):
        return [value // 1_000_000_000, value % 1_000_000_000]
    return {"expected_target": object_identity(target), "expected_target_mount": None, "expected_source_mount": None,
        "source_ctime": stamp(source.st_ctime_ns), "mode": source.st_mode & 0o7777,
        "atime": stamp(source.st_atime_ns), "mtime": stamp(source.st_mtime_ns), "preserve_xattrs": True,
        "preserve_acl": False, "allow_metadata_warnings": allow_warnings, "strict_durability": True}

def symlink_copy_policy(source, parent, allow_warnings=False):
    def stamp(value):
        return [value // 1_000_000_000, value % 1_000_000_000]
    return {"expected_parent": object_identity(parent), "expected_parent_mount": None, "expected_source_mount": None,
        "source_ctime": stamp(source.st_ctime_ns), "atime": stamp(source.st_atime_ns), "mtime": stamp(source.st_mtime_ns),
        "preserve_xattrs": True, "allow_metadata_warnings": allow_warnings, "sync_parent": True}

def write_bmp(path, rgb):
    width, height = 640, 480
    pixels = bytes(reversed(rgb)) * (width * height)
    path.write_bytes(b"BM" + struct.pack("<IHHI", 54 + len(pixels), 0, 0, 54)
        + struct.pack("<IiiHHIIiiII", 40, width, height, 1, 24, 0, len(pixels), 0, 0, 0, 0) + pixels)

def write_png(path, fields=()):
    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data) & 0xffffffff)
    pixels = (b"\x00" + b"\xff\x00\x00" * 32) * 24
    path.write_bytes(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", 32, 24, 8, 2, 0, 0, 0))
        + b"".join(chunk(b"tEXt", field) for field in fields)
        + chunk(b"IDAT", zlib.compress(pixels)) + chunk(b"IEND", b""))

from contextlib import ExitStack
with ExitStack() as link_stack, tempfile.TemporaryDirectory(prefix="hics-fm-smoke-") as directory:
    private = Path(directory)
    home = private / "home"
    home.mkdir()
    selection_context_probe = os.environ.get("HICS_FM_SMOKE_SELECTION_CONTEXT") == "1"
    selection_mixed_probe = os.environ.get("HICS_FM_SMOKE_SELECTION_MIXED") == "1"
    selection_hidden_band_probe = os.environ.get("HICS_FM_SMOKE_SELECTION_HIDDEN_BAND") == "1"
    active_pane_probe = os.environ.get("HICS_FM_SMOKE_ACTIVE_PANE") == "1"
    active_pane_copy = os.environ.get("HICS_FM_SMOKE_ACTIVE_PANE_COPY") == "1"
    if active_pane_copy and not active_pane_probe:
        raise SystemExit("active-pane copy requires the active-pane fixture")
    shared_selection_probe = selection_context_probe or selection_mixed_probe or selection_hidden_band_probe or active_pane_probe
    if shared_selection_probe:
        (private / "selection-context-fixture").write_text("private shared selection acceptance\n")
        (home / ".private").write_bytes(b"hidden selection fixture")
    if active_pane_probe:
        (private / "active-pane-fixture").write_text("private active pane acceptance\n")
    if os.environ.get("HICS_FM_SMOKE_PENDING_OPEN") == "1":
        (private / "pending-open-fixture").write_text("hics-pending-open-fixture\n")
    (home / "file2.txt").write_text("second file")
    if os.environ.get("HICS_FM_TEST_ARCHIVE_FOLDER") == "1":
        import tarfile, io
        with tarfile.open(home / "sample.tar", "w", format=tarfile.USTAR_FORMAT) as tar:
            for leaf in ("docs/item.txt", "a.txt", "z.txt"):
                info = tarfile.TarInfo(leaf)
                info.mtime = 1700000000
                info.size = 3
                tar.addfile(info, io.BytesIO(b"abc"))
        archive_original = (home / "sample.tar").read_bytes()
    list_batches = os.environ.get("HICS_FM_TEST_LIST_BATCHES") == "1"
    large_prefix = os.environ.get("HICS_FM_TEST_PREFIX_10K") == "1"
    if large_prefix or list_batches:
        for i in range(9997 if large_prefix else 2302):
            (home / f"z{i}.txt").touch()
    if os.environ.get("HICS_FM_SMOKE_PROPERTIES_EXACT") == "1":
        with (home / "file2.txt").open("r+b") as source:
            source.truncate(1234567)
    if os.environ.get("HICS_FM_TEST_EXTENDED_PROPERTIES") == "1":
        os.setxattr(home / "file2.txt", b"user.test-\xff", b"private-content")
        if os.environ.get("HICS_FM_TEST_MANY_ATTRIBUTES") == "1":
            for index in range(202):
                os.setxattr(home / "file2.txt", f"user.zz-fixture-attribute-{index:03}", b"x")
    (home / "file10.txt").write_text("#!/bin/sh\n")
    if os.environ.get("HICS_FM_TEST_MENU") == "1":
        for i in range(997):
            (home / f"menu-{i:04}.txt").touch()
    if os.environ.get("HICS_FM_TEST_HOVER") == "1":
        (home / "file10.txt").write_text("hover text")
    if os.environ.get("HICS_FM_SMOKE_HEADER") == "1":
        (home / "file10.txt").write_bytes(b"same length")
        expect_equal((home / "file2.txt").stat().st_size, (home / "file10.txt").stat().st_size, case=args.output.name)
    # REQ-META-004: the sparse probe needs a file whose holes make it far bigger than it
    # occupies. `truncate` creates one without writing a gigabyte of zeros.
    # REQ-META-001: a name that is not valid UTF-8 must still render and keep its bytes.
    if os.environ.get("HICS_FM_SMOKE_MALFORMED") == "1":
        with open(os.path.join(str(home).encode(), b"bad\xffname.txt"), "wb") as handle:
            handle.write(b"x")
    if os.environ.get("HICS_FM_SMOKE_SPARSE") == "1":
        with open(home / "sparse.img", "wb") as handle:
            handle.write(b"allocated extent")
            handle.truncate(1024 * 1024 * 1024)
            handle.flush()
            os.fsync(handle.fileno())
    blob_probe = os.environ.get("HICS_FM_SMOKE_BLOB") == "1"
    gpu_probe = os.environ.get("HICS_FM_SMOKE_GPU") == "1"
    long_copy = os.environ.get("HICS_FM_SMOKE_COPY_LONG") == "1"
    copy_pause_probe = os.environ.get("HICS_FM_TEST_COPY_PAUSE") == "1"
    copy_cancel_probe = os.environ.get("HICS_FM_TEST_COPY_CANCEL") == "1"
    copy_progress_probe = os.environ.get("HICS_FM_TEST_COPY_PROGRESS_ONLY") == "1"
    if long_copy:
        if not all(os.environ.get("HICS_FM_SMOKE_" + flag) == "1" for flag in ("COPY_JOB", "COPY_BACKGROUND")):
            parser.error("long copy requires COPY_JOB and COPY_BACKGROUND")
        payload_count = int(os.environ.get("HICS_FM_LONG_COPY_FILES", "512"))
        if not 512 <= payload_count <= 1024:
            parser.error("long copy requires 512 to 1024 extra files")
        (home / ".navigation").mkdir()
        for index in range(payload_count):
            (home / f"payload-{index:04}.bin").write_bytes(index.to_bytes(2, "big") * 8192)
    trash_probe = os.environ.get("HICS_FM_SMOKE_TRASH") == "1"
    if args.shared_delete:
        if not trash_probe or os.environ.get("HICS_FM_TEST_TRASH_UNDO") == "1":
            parser.error("--shared-delete requires the permanent deletion scenario")
        victim = home / "file10.txt"
        survivor = private / "retained-file"
        original_data = bytes(range(256)) * 1024
        victim.write_bytes(original_data)
        if args.shared_delete == "hardlink":
            os.link(victim, survivor)
            expect_equal(victim.stat().st_nlink, 2, case="hardlink setup")
        else:
            subprocess.run(["cp", "--reflink=always", "--", victim, survivor], check=True, timeout=10)
            fixture_check(not victim.samefile(survivor), invariant="clone must have its own inode")
    undo_move = os.environ.get("HICS_FM_TEST_MOVE_UNDO", "")
    move_probe = os.environ.get("HICS_FM_SMOKE_MOVE") == "1"
    report_probe = os.environ.get("HICS_FM_SMOKE_COPY_REPORT") == "1"
    if report_probe and os.environ.get("HICS_FM_SMOKE_COPY_JOB") != "1":
        raise SystemExit("copy report probe requires a real COPY_JOB fixture")
    owner_copy_probe = os.environ.get("HICS_FM_SMOKE_COPY_OWNER") == "1"
    owner_copy_source = Path("/usr/bin/passwd")
    owner_source_before = None
    if owner_copy_probe:
        if not report_probe:
            raise SystemExit("the owner-warning probe requires HICS_FM_SMOKE_COPY_REPORT=1")
        source_stat = owner_copy_source.stat()
        if (source_stat.st_uid != 0 or not stat.S_ISREG(source_stat.st_mode)
                or not source_stat.st_mode & stat.S_ISUID or not os.access(owner_copy_source, os.R_OK)):
            raise SystemExit("the owner-warning probe needs a readable root-owned setuid regular file at /usr/bin/passwd")
        owner_source_before = (source_stat.st_mode, source_stat.st_uid, source_stat.st_gid,
                               source_stat.st_size, owner_copy_source.read_bytes())
        captured = {"uri": owner_copy_source.as_uri(), "identity": {
            "deviceMajor": os.major(source_stat.st_dev), "deviceMinor": os.minor(source_stat.st_dev),
            "inode": str(source_stat.st_ino), "mount": None, "birth": None}}
        os.environ["HICS_FM_TEST_COPY_OWNER_SOURCE"] = json.dumps(captured)
    export_errors = os.environ.get("HICS_FM_SMOKE_ERROR_EXPORT") == "1"
    if export_errors and (not report_probe or os.environ.get("HICS_FM_SMOKE_COPY_RENAME") == "1"):
        raise SystemExit("error export requires COPY_REPORT with unresolved conflicts")
    report_pages_probe = os.environ.get("HICS_FM_SMOKE_REPORT_PAGES") == "1"
    if report_pages_probe:
        if not report_probe or os.environ.get("HICS_FM_SMOKE_COPY_RENAME") != "1":
            raise SystemExit("report pages requires real COPY_REPORT and COPY_RENAME fixture")
        for index in range(100):
            fixture = home / f"report-{index:04}.txt"
            fixture.write_text(f"report fixture {index}")
            # Results follow processing order. Put sparse files on every page
            # so the first two pages exercise the QML detail formatter.
            if args.copy_reflink == "false":
                with fixture.open("ab") as sparse:
                    sparse.truncate((8 << 20) if index == 0 else (64 << 10))
        sparse_fixture = home / "report-0000.txt"
    poll_probe = os.environ.get("HICS_FM_SMOKE_POLL") == "1"
    watch_probe = os.environ.get("HICS_FM_SMOKE_WATCH") == "1" or poll_probe
    refresh_probe = os.environ.get("HICS_FM_SMOKE_REFRESH") == "1" or watch_probe
    if refresh_probe:
        for i in range(120):
            (home / f"item-{i:04}.txt").write_bytes(b"refresh item")
    raw_destination = os.environ.get("HICS_FM_SMOKE_RAW_DESTINATION") == "1"
    # REQ-META-118: the properties probe checks both answers of the ACL question. Without
    # the flag the row must show no `+`; with it a real named-user ACL is set by `setfacl`
    # itself, so the application's marker is compared against the filesystem's answer and
    # not against a value the probe wrote.
    acl_probe = os.environ.get("HICS_FM_SMOKE_ACL") == "1"
    acl_edit_probe = os.environ.get("HICS_FM_SMOKE_ACL_EDIT") == "1"
    acl_default_probe = os.environ.get("HICS_FM_SMOKE_ACL_DEFAULT") == "1"
    capability_probe = os.environ.get("HICS_FM_SMOKE_CAPABILITY") == "1"
    detect_type_probe = os.environ.get("HICS_FM_SMOKE_DETECT_TYPE") == "1"
    if (acl_edit_probe or acl_default_probe) and not acl_probe:
        raise SystemExit("the ACL editor probe extends the ACL fixture: set HICS_FM_SMOKE_ACL=1")
    if acl_probe:
        if os.environ.get("HICS_FM_SMOKE_PROPERTIES") != "1":
            raise SystemExit("the ACL probe extends the properties probe: set HICS_FM_SMOKE_PROPERTIES=1")
        applied = subprocess.run(["setfacl", "-m", "u:nobody:r", str(home / "file2.txt")],
            stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        if applied.returncode:
            raise SystemExit(f"setfacl could not add the fixture ACL: {applied.stderr.strip()}")
        listing = subprocess.run(["getfacl", "-p", str(home / "file2.txt")],
            stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        if listing.returncode or "user:nobody:r--" not in listing.stdout:
            raise SystemExit("getfacl does not confirm the fixture ACL")
    if detect_type_probe:
        if os.environ.get("HICS_FM_SMOKE_PROPERTIES") != "1":
            raise SystemExit("the Detect type probe extends the properties fixture: set HICS_FM_SMOKE_PROPERTIES=1")
        write_png(home / "hdr")
    if capability_probe:
        if os.environ.get("HICS_FM_SMOKE_PROPERTIES") != "1":
            raise SystemExit("the real-capability probe extends the properties probe: set HICS_FM_SMOKE_PROPERTIES=1")
        if os.environ.get("HICS_FM_TEST_SYNTHETIC_CAPABILITY") == "1":
            raise SystemExit("real V3 capability and synthetic LD_PRELOAD capability cannot share a run")
        if shutil.which("unshare") is None or shutil.which("setcap") is None:
            raise SystemExit("real V3 capability requires unshare and setcap")
        fixture = home / "file2.txt"
        applied = subprocess.run(
            ["unshare", "-Ur", "setcap", "cap_setuid,cap_net_bind_service+ep", str(fixture)],
            stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        if applied.returncode:
            raise SystemExit(f"rootless setcap could not create the V3 fixture: {applied.stderr.strip()}")
        raw = os.getxattr(fixture, "security.capability")
        magic = int.from_bytes(raw[:4], "little")
        capability_root = fixture.stat().st_uid
        if ((magic >> 24) & 0xFF) != 3 or len(raw) != 24:
            raise SystemExit(f"fixture is not a V3 capability: len={len(raw)} magic={magic:#x}")
        if int.from_bytes(raw[20:24], "little") != capability_root:
            raise SystemExit("V3 capability root id does not match the fixture owner")
        oracle = subprocess.run(["getcap", str(fixture)],
            stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        if oracle.returncode or "cap_setuid,cap_net_bind_service=ep" not in oracle.stdout:
            raise SystemExit("getcap does not confirm the real V3 fixture: " + oracle.stdout + oracle.stderr)
    # REQ-META-005: changing permissions from the dialog is a mutation, so it runs in its own
    # fixture. `file10.txt` carries every special bit the probe must prove survives: set-user-ID
    # is kept through a grid change and dropped only by the explicit action, and the link to it
    # must stay refused without touching the target.
    permissions_probe = os.environ.get("HICS_FM_SMOKE_PERMISSIONS") == "1"
    if permissions_probe:
        if os.environ.get("HICS_FM_SMOKE_PROPERTIES") == "1" or os.environ.get("HICS_FM_SMOKE_ACL") == "1":
            raise SystemExit("the permissions probe replaces the read-only properties fixture")
        (home / "file10.txt").chmod(0o4755)
        (home / "link.txt").symlink_to("file10.txt")
    if raw_destination and os.environ.get("HICS_FM_SMOKE_COPY_MKDIR") == "1":
        raise SystemExit("raw destination uses an existing directory; mkdir editing has its own fixture")
    folder_name = os.fsdecode(b"folder-\xff\n") if raw_destination else "folder"
    (home / folder_name).mkdir()
    navigation = os.environ.get("HICS_FM_TEST_NAVIGATION")
    if navigation in ("1", "2", "6"):
        deep = home / folder_name / "a/b"
        deep.mkdir(parents=True)
        (deep / "leaf").write_bytes(b"keep")
        config_file = private / "config/hics-fm/config.toml"
        config_file.parent.mkdir(parents=True, exist_ok=True)
        delay = 600 if navigation == "1" else 900
        if navigation != "6":
            config_file.write_text(f"version=1\n[interaction]\ndrag_open_folder_ms={delay}\n")
    drop_fixture = os.environ.get("HICS_FM_TEST_DROP")
    if drop_fixture:
        (home / folder_name / "drop.txt").write_bytes(b"second file")
        if drop_fixture == "6":
            drop_bookmarks = private / "config/hics-fm/bookmarks.toml"
            drop_bookmarks.parent.mkdir(parents=True, exist_ok=True)
            drop_data = ('version = 1\n[[bookmark]]\nid = "fixture-drop"\nuri = ' + json.dumps((home / folder_name).as_uri())
                         + '\nlabel = "Drop fixture"\nicon = "folder"\norder = 1\n')
            drop_bookmarks.write_text(drop_data)
    if os.environ.get("HICS_FM_SMOKE_PICKER") == "1":
        import zipfile
        (home.parent / "picker.hicsquery").write_text(
            '[[search]]\nid="picker"\nname="Picker"\nquery="sample"\n'
            f'scope="subtree:{home / folder_name}"\nicon="search"\nshow_in_places=false\n')
        with zipfile.ZipFile(home / folder_name / "sample.zip", "w") as archive:
            archive.writestr("docs/a !.txt", b"first")
            archive.writestr("docs/b.txt", b"second")
    if acl_default_probe:
        applied = subprocess.run(["setfacl", "-d", "-m", "u:nobody:r,m::r", str(home / folder_name)],
            stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        if applied.returncode:
            raise SystemExit(f"setfacl could not add the default fixture ACL: {applied.stderr.strip()}")
        listing = subprocess.run(["getfacl", "-d", "-p", str(home / folder_name)],
            stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        if listing.returncode or "user:nobody:r--" not in listing.stdout:
            raise SystemExit("getfacl does not confirm the default fixture ACL")
    if os.environ.get("HICS_FM_SMOKE_PROPERTIES") == "1":
        (home / folder_name / "sub").mkdir()
        payload = home / folder_name / "plain"
        with payload.open("wb") as stream:
            stream.write(os.urandom(65536))
            os.fsync(stream.fileno())
        os.link(payload, home / folder_name / "sub" / "alias")
        (home / folder_name / ".hidden").touch()
        (home / folder_name / "broken").symlink_to("missing")
    if active_pane_probe:
        (home / folder_name / "left-note.txt").write_bytes(b"left pane data")
        right = home / folder_name / "right"
        (right / "nested").mkdir(parents=True)
        (right / "right-note.txt").write_bytes(b"right pane data")
        (right / "nested" / "leaf.txt").write_bytes(b"nested pane data")
    if selection_mixed_probe:
        for branch, payload in (('one', b'first nested source'), ('two', b'second nested source')):
            parent = home / folder_name / branch
            parent.mkdir()
            (parent / 'target.txt').write_bytes(payload)
    if os.environ.get("HICS_FM_SMOKE_FILTER_RETAIN") == "1":
        (home.parent / "filter-retention-fixture").write_text("owned filter fixture")
    # The tree probe opens this folder and expects a real child from disk: an empty folder
    # listing zero children is correct behaviour and would prove the opposite of the intent.
    if os.environ.get("HICS_FM_SMOKE_TREEREAL") == "1":
        (home / folder_name / "inner.txt").write_text("inner")
        nested = home / folder_name / os.fsdecode(b"nested-\xff\n")
        nested.mkdir()
        (nested / "deep.txt").write_text("deep child")
    if os.environ.get("HICS_FM_SMOKE_HEADER_GEOMETRY") == "1":
        (home / folder_name / "header-child.txt").write_text("header child fixture")
    if os.environ.get("HICS_FM_SMOKE_SELECTION_HANDOFF") == "1":
        (home / folder_name / "nested").mkdir()
        far = os.environ.get("HICS_FM_SMOKE_SELECTION_FAR") == "1"
        (home / folder_name / ("z-file10.txt" if far else "file10.txt")).write_text("child identity, distinct from root file10.txt")
        if far:
            for index in range(100):
                item = home / folder_name / f"a{index:03d}.txt"
                item.write_text("scroll fixture")
                # End uses display order. Keep the sentinel last under mtime and name sorting.
                os.utime(item, (1600000000 + index, 1600000000 + index))
    if os.environ.get("HICS_FM_SMOKE_COLUMNS") == "1" or os.environ.get("HICS_FM_SMOKE_VIEWMODES") == "1":
        # The view-mode probe opens this folder as a second Columns column and selects a
        # file row in it to get a preview. An empty folder is correct behaviour and would
        # prove the opposite of the intent, so the folder needs real children.
        (home / folder_name / "nested").mkdir()
        (home / folder_name / "note.txt").write_text("column note")
        (home / folder_name / "nested/leaf.txt").write_text("column leaf")
    band_probe = os.environ.get("HICS_FM_SMOKE_BAND") == "1"
    if band_probe:
        # REQ-SEL-038 proves that the band starts only from empty background, so `folder`
        # needs rows to cross and a strip of background under them.
        (home / folder_name / "alpha.txt").write_text("band fixture alpha")
        (home / folder_name / "beta.txt").write_text("band fixture beta")
        (home / folder_name / "gamma.txt").write_text("band fixture gamma")
    gallery_probe = os.environ.get("HICS_FM_SMOKE_GALLERY") == "1"
    columns_stress = os.environ.get("HICS_FM_SMOKE_COLUMNS_STRESS") == "1"
    tree_copy_probe = os.environ.get("HICS_FM_SMOKE_TREE_COPY") == "1"
    if sum((gallery_probe, columns_stress, tree_copy_probe)) > 1:
        raise SystemExit("Gallery, column stress and tree-copy fixtures run separately")
    mime_probe = os.environ.get("HICS_FM_SMOKE_MIME") == "1"
    if mime_probe:
        # REQ-META-026: a PNG whose name has no extension at all. The name lookup gives no
        # answer, so the shown type can only come from the content. A plain text file is
        # present too, so a probe that always reports one type fails.
        write_png(home / "hdr")
        write_png(home / "named.png")
        (home / "notes.txt").write_text("plain text contents\n")
        # A rare subtype whose exact icon is absent in the Material table but whose
        # sub-class-of parent (application/pdf) is present. The GUI must use that parent.
        (home / "rare.wwf").write_bytes(b"\x00\x01\x02\x03binary wwf payload")
    if gallery_probe:
        write_bmp(home / "image-a.bmp", (255, 0, 0))
        write_bmp(home / "image-b.bmp", (0, 0, 255))
    if columns_stress:
        level = home / folder_name
        for depth in range(64):
            for index in range(80):
                (level / f"entry-{index:03}.txt").write_text(f"columns stress {depth}:{index}")
            write_png(level / "preview.png")
            if depth < 63:
                level = level / f"level-{depth + 1:02}"
                level.mkdir()
    if tree_copy_probe:
        if os.environ.get("HICS_FM_SMOKE_TREEREAL") != "1":
            raise SystemExit("TREE_COPY requires TREEREAL")
        (home / "z-target").mkdir()
    hardlink_move = os.environ.get("HICS_FM_MOVE_HARDLINKS") == "1"
    if hardlink_move:
        # A tree with a hardlink pair: the move must land it as one object, not two copies.
        (home / folder_name / "sub").mkdir()
        (home / folder_name / "original.txt").write_bytes(b"shared body")
        os.link(home / folder_name / "original.txt", home / folder_name / "sub" / "alias.txt")
        original = (home / folder_name / "original.txt").stat()
        (home / "destination").mkdir()
    space_warning = os.environ.get("HICS_FM_SMOKE_SPACE_WARNING") == "1"
    if space_warning:
        if os.environ.get("HICS_FM_SMOKE_COPY_JOB") == "1" or args.journal_fixture:
            raise SystemExit("space-warning fixture must run separately from copy/history fixtures")
        space = os.statvfs(home)
        # Sparse logical length exceeds available storage; this allocates no file data.
        space_source_size = space.f_bavail * space.f_frsize + 4 * 1024**3
        with (home / "file2.txt").open("r+b") as source:
            source.truncate(space_source_size)

    if os.getenv("HICS_FM_SMOKE_A11Y") == "1" or os.getenv("HICS_FM_SMOKE_SPEECH") == "1":
        # A tiny file cannot distinguish exact-byte feedback from rounded sizes.
        (home / "file10.txt").write_bytes(b"a" * 1_234_567)

    conflict_images = os.environ.get("HICS_FM_CONFLICT_IMAGES") == "1"
    if conflict_images:
        if not all(os.environ.get(key) == "1" for key in ("HICS_FM_TEST_CONFLICTS", "HICS_FM_SMOKE_COPY_RENAME", "HICS_FM_SMOKE_COPY_JOB")):
            raise SystemExit("image comparison requires the copy conflict acceptance path")
        write_bmp(home / "file2.txt", (0, 255, 0))
        write_bmp(home / "file10.txt", (0, 255, 0))
        image_fixture = (home / "file2.txt").read_bytes()
    os.utime(home / "file2.txt", ns=(1_700_000_000_000_000_100, 1_700_000_000_000_000_100))
    os.utime(home / "file10.txt", ns=(1_700_000_000_000_000_200, 1_700_000_000_000_000_200))
    if os.getenv("HICS_FM_TEST_DETAILS") == "1":
        (home / "file10.txt").unlink()
        (home / "file10.txt").symlink_to("../missing-detail-target")
    (home / ".private").write_text("hidden file")
    # Default mtime sort: put the hidden fixture before the selected file for
    # HIDDEN and after both files for the reverse-order SORT probe.
    private_time = 1_600_000_000 if os.getenv("HICS_FM_SMOKE_HIDDEN") == "1" else 1_800_000_000
    os.utime(home / ".private", (private_time, private_time))
    raw_clipboard = os.environ.get("HICS_FM_SMOKE_RAW_CLIPBOARD") == "1"
    if raw_clipboard:
        os.close(os.open(os.fsencode(home) + b"/raw-\xff.txt", os.O_CREAT | os.O_WRONLY, 0o600))
        (home / "line\nbreak.txt").write_text("newline name")
    copy_guard_probe = os.environ.get("HICS_FM_SMOKE_COPY_GUARD") == "1"
    if copy_guard_probe and (args.journal_fixture or any(os.environ.get("HICS_FM_SMOKE_"+flag)=="1" for flag in ["MKDIR","RENAME","RAW_RENAME","COPY_JOB","REFRESH","POLL","WATCH","RENAME_GUARD"])):
        raise SystemExit("copy guard uses a separate isolated journal fixture")
    transfer_figure = os.environ.get("HICS_FM_SMOKE_TRANSFER_FIGURE") == "1"
    if transfer_figure and (args.journal_fixture or any(os.environ.get("HICS_FM_SMOKE_"+flag)=="1" for flag in ["MKDIR","RENAME","COPY_JOB","REFRESH","POLL","WATCH","RENAME_GUARD","COPY_GUARD"])):
        raise SystemExit("synthetic transfer rendering uses an isolated nonmutating fixture")
    guard_probe = os.environ.get("HICS_FM_SMOKE_RENAME_GUARD") == "1"
    if guard_probe and any(os.environ.get("HICS_FM_SMOKE_"+flag)=="1" for flag in ["MKDIR","RENAME","RAW_RENAME","COPY_JOB","REFRESH","POLL","WATCH"]):
        raise SystemExit("rename guard uses a separate nonmutating journal fixture")
    raw_rename = os.environ.get("HICS_FM_SMOKE_RAW_RENAME") == "1"
    if raw_rename and (not raw_clipboard or os.environ.get("HICS_FM_SMOKE_COPY_JOB") == "1"):
        raise SystemExit("raw rename requires raw clipboard fixture and runs separately from fixed copy filenames")
    if raw_rename:
        with open(os.fsencode(home) + b"/raw-\xff.txt", "wb") as source:
            source.write(b"raw rename contents")
    restore_probe = os.environ.get("HICS_FM_SMOKE_RESTORE") == "1"
    if restore_probe:
        trash = private / "data/Trash"
        for sub in (trash, trash / "files", trash / "info"):
            sub.mkdir(mode=0o700, parents=True)
        (trash / "files/file2.txt").write_bytes(b"recovered bytes")
        (trash / "info/file2.txt.trashinfo").write_text(
            f"[Trash Info]\nPath={home}/file2.txt\nDeletionDate=2026-01-01T10:00:00\n")
    environment = dict(os.environ)
    environment.pop("HICS_FM_LINK_TEST_TARGET", None)
    link_other = os.environ.get("HICS_FM_SMOKE_LINK_VOLUME") == "1"
    link_directory = os.environ.get("HICS_FM_SMOKE_LINK_DIRECTORY") == "1"
    if link_other:
        volume = Path(os.environ["HICS_FM_TEST_SECOND_FS"])
        fixture_check(volume.stat().st_dev != home.stat().st_dev, invariant="second volume required")
        fs_type = subprocess.check_output(["findmnt", "-n", "-T", volume, "-o", "FSTYPE"], text=True).strip()
        fixture_check(fs_type not in ("tmpfs", "ramfs", ""), invariant="second disk required")
        other = link_stack.enter_context(tempfile.TemporaryDirectory(dir=volume))
        environment["HICS_FM_LINK_TEST_TARGET"] = other
    if args.shared_delete == "hardlink":
        environment["HICS_FM_TEST_HARDLINK_DELETE"] = "1"
    if os.environ.get("HICS_FM_TEST_OWN_META") == "1":
        cfg = private / "config/hics-fm"
        cfg.mkdir(parents=True, exist_ok=True)
        (cfg / "tags.toml").write_text('[tags]\n"work" = { color = "blue" }\n')
        item = home / "file2.txt"
        os.setxattr(item, "user.xdg.tags", b"Work,Archive")
        os.setxattr(item, "user.hics.rating", b"4")
        os.setxattr(item, "user.hics.comment", b"Local note")
        subprocess.run([args.binary.resolve().with_name("hics-fm-cli"), "--meta", item],
                       env=dict(environment, XDG_CACHE_HOME=str(private / "cache")), check=True)
        os.removexattr(item, "user.hics.comment")
    if os.environ.get("HICS_FM_TEST_SYNTHETIC_LABEL") == "1":
        if os.environ.get("HICS_FM_TEST_EXTENDED_PROPERTIES") != "1":
            raise SystemExit("Synthetic label requires the extended properties fixture")
        library = private / "properties-label.so"
        subprocess.run(["cc", "-shared", "-fPIC", "-Wall", "-Wextra", "-Werror",
                        str(root / "tests/properties-label.c"), "-o", str(library)], check=True)
        subprocess.run(["chattr", "+d", str(home / "file2.txt")], check=True)
        environment["LD_PRELOAD"] = str(library)
    if os.environ.get("HICS_FM_TEST_SYNTHETIC_CAPABILITY") == "1":
        if os.environ.get("HICS_FM_SMOKE_PROPERTIES") != "1":
            raise SystemExit("Synthetic capability requires HICS_FM_SMOKE_PROPERTIES=1")
        # The LD_PRELOAD fixture only rewrites the attribute when this disposable marker
        # is present. It does not need the extended-sparse-properties fixture.
        if "user.test-\xff" not in os.listxattr(home / "file2.txt"):
            os.setxattr(home / "file2.txt", b"user.test-\xff", b"capability-fixture")
        library = private / "properties-capability.so"
        subprocess.run(["cc", "-shared", "-fPIC", "-Wall", "-Wextra", "-Werror",
                        str(root / "tests/properties-capability.c"), "-o", str(library)], check=True)
        preload = environment.get("LD_PRELOAD")
        environment["LD_PRELOAD"] = f"{library}:{preload}" if preload else str(library)
    if os.environ.get("HICS_FM_TEST_PROPERTIES_ERRORS") == "1":
        denied = private / "denied"
        denied.mkdir(mode=0)
        environment["HICS_FM_TEST_DENIED_URI"] = (denied / "child").as_uri()
        environment["HICS_FM_TEST_MISSING_URI"] = (private / "missing").as_uri()
    if os.environ.get("HICS_FM_PALETTE_ROUTES") == "1":
        cfg = private / "config/hics-fm"
        cfg.mkdir(parents=True, exist_ok=True)
        (cfg / "config.toml").write_text('version = 1\n[kbd.bindings]\n"view.new_file" = ["Ctrl+Alt+F11"]\n')

    if environment.get("HICS_FM_SMOKE_PROPERTIES") == "1":
        import grp
        import pwd
        stat = (home / "file2.txt").stat()
        try:
            owner = pwd.getpwuid(stat.st_uid).pw_name
        except KeyError:
            owner = str(stat.st_uid)
        try:
            group = grp.getgrgid(stat.st_gid).gr_name
        except KeyError:
            group = str(stat.st_gid)
        environment["HICS_FM_EXPECT_OWNER"] = f"{owner}:{group}"
        environment["HICS_FM_EXPECT_MODIFIED"] = str(stat.st_mtime_ns)
        if environment.get("HICS_FM_SMOKE_PARTIAL_USAGE") == "1":
            (home / folder_name / "sub" / "unavailable").mkdir(mode=0)
        usage = sum(item.lstat().st_blocks * 512 for item in (home / folder_name).iterdir())
        if environment.get("HICS_FM_SMOKE_PARTIAL_USAGE") == "1":
            usage += (home / folder_name / "sub" / "unavailable").lstat().st_blocks * 512
        fixture_check(payload.stat().st_blocks, '>', 0)
        environment["HICS_FM_EXPECT_USAGE"] = str(usage)
    live_times = args.live_times or environment.get("HICS_FM_SMOKE_LIVE_TIMES") == "1"
    if live_times:
        incompatible = [key for key, value in environment.items()
            if key.startswith("HICS_FM_SMOKE_") and value == "1"
            and key not in ("HICS_FM_SMOKE_LIVE_TIMES", "HICS_FM_SMOKE_VERBOSE", "HICS_FM_SMOKE_NARROW")]
        if incompatible or args.journal_fixture:
            raise SystemExit("live times requires a separate fixture: " + str(incompatible))
        for index in range(100):
            (home / f"time-{index:04}.txt").write_text("clock acceptance")
        # Two real immutable mtimes cross the 60s boundary at +15s/+40s.
        # File metadata is created once, before the application starts.
        now = time.time_ns() // 1_000_000_000
        for index, age in ((40, 45), (41, 20)):
            stamp = (now - age) * 1_000_000_000 + 123456789
            os.utime(home / f"time-{index:04}.txt", ns=(stamp, stamp))
        environment["HICS_FM_SMOKE_LIVE_TIMES"] = "1"
        environment["HICS_FM_TEST_TIME_START"] = str(now)
        environment["TZ"] = "UTC"
    if permissions_probe:
        # The application proves the change happened through its own controller; this is the
        # outside view of the same file, taken once the process that made the change is gone.
        listed = subprocess.run(["stat", "-c", "%a", str(home / "file10.txt")],
            stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        if listed.returncode:
            raise SystemExit(f"stat could not read the fixture: {listed.stderr.strip()}")
        print("PASS: stat -c %a before the application started: " + listed.stdout.strip())
    # Pointer/keyboard input assertions extend the selection scenario. Running only
    # INPUT used to skip setup and wait forever at the clipboard stage.
    if environment.get("HICS_FM_SMOKE_INPUT") == "1":
        environment["HICS_FM_SMOKE_SELECTION"] = "1"
    if watch_probe:
        environment["HICS_FM_SMOKE_REFRESH"] = "1"
        environment["HICS_FM_SMOKE_WATCH"] = "1"
    if poll_probe:
        environment["HICS_FM_WATCH_MODE"] = "poll"
    language_probe = bool(os.environ.get("HICS_FM_SMOKE_LANGUAGE", "").strip())
    # REQ-A11Y-008/011/016: the probe reads the accessibility tree of the real view, so it
    # needs the folder it will open and a view that is definitely built (the default list).
    a11y_probe = os.environ.get("HICS_FM_SMOKE_A11Y") == "1"
    keys_probe = os.environ.get("HICS_FM_SMOKE_KEYS") == "1" or os.environ.get("HICS_FM_SMOKE_FILTER") == "1"
    # Multi-step probes that need more than the default wall clock.
    structure_probe = os.environ.get("HICS_FM_SMOKE_TREE") == "1"
    view_probes = any(os.environ.get(name) == "1" for name in (
        "HICS_FM_SMOKE_VIEW_MENU",
        "HICS_FM_SMOKE_HEADER_GEOMETRY",
        "HICS_FM_SMOKE_SELECTION_HANDOFF",
        "HICS_FM_SMOKE_FILTER_RETAIN",
        "HICS_FM_SMOKE_PATTERN",
        "HICS_FM_SMOKE_SELECTION_CONTEXT",
        "HICS_FM_SMOKE_SELECTION_MIXED",
        "HICS_FM_SMOKE_SELECTION_HIDDEN_BAND",
        "HICS_FM_SMOKE_ACTIVE_PANE",
        "HICS_FM_SMOKE_RETAINED_HISTORY", "HICS_FM_SMOKE_FILE_TYPES", "HICS_FM_SMOKE_RECOVERY_NAV", "HICS_FM_SMOKE_HEADER", "HICS_FM_SMOKE_COLUMNW", "HICS_FM_SMOKE_GLOBALVIEW",
        "HICS_FM_SMOKE_CAPTION", "HICS_FM_SMOKE_VIEWSTATE", "HICS_FM_SMOKE_QUICKVIEW",
        "HICS_FM_SMOKE_SPLIT", "HICS_FM_SMOKE_TREE", "HICS_FM_SMOKE_ESCAPE",
        "HICS_FM_SMOKE_ROW_FOCUS", "HICS_FM_SMOKE_MODALFOCUS", "HICS_FM_SMOKE_VIEWKEEP", "HICS_FM_SMOKE_TREEREAL", "HICS_FM_SMOKE_COLUMNS", "HICS_FM_SMOKE_VIEWMODES", "HICS_FM_SMOKE_BAND", "HICS_FM_SMOKE_FORMAT", "HICS_FM_SMOKE_GALLERY", "HICS_FM_SMOKE_MIME", "HICS_FM_SMOKE_COLUMNS_STRESS", "HICS_FM_SMOKE_TREE_COPY",
    ))
    ui_language = os.environ.get("HICS_FM_UI_LANGUAGE", "").strip()
    if transfer_figure and not ui_language:
        ui_language = "ru"
        environment["HICS_FM_UI_LANGUAGE"] = ui_language
    if ui_language:
        # Pin both translations and numeric/date categories; inherited LC_ALL=C
        # otherwise overrides LANG and silently tests a mixed locale.
        environment["LANGUAGE"] = ui_language
        environment["LANG"] = {"ru": "ru_RU.UTF-8", "en": "en_US.UTF-8", "ar": "ar_SA.UTF-8"}.get(ui_language, "en_US.UTF-8")
        environment["LC_ALL"] = environment["LANG"]
    environment.update(
        HOME=str(home),
        XDG_CONFIG_HOME=str(private / "config"),
        XDG_CACHE_HOME=str(private / "cache"),
        # CUDA may create ~/.nv/ComputeCache during Qt multimedia startup.
        CUDA_CACHE_PATH=str(private / "compute-cache"),
        XDG_DATA_HOME=str(private / "data"),
        XDG_STATE_HOME=str(private / "state"),
        QT_QPA_PLATFORM="offscreen",
        # Scene-graph shaders need a GPU-capable RHI: with the software rasterizer the
        # membrane can only fall back to plain rectangles. The blob probe therefore asks
        # for the OpenGL backend (surfaceless EGL below); everything else stays software.
        QT_QUICK_BACKEND="opengl" if blob_probe or gpu_probe else "software",
        # Surfaceless EGL gives the offscreen window a real driver context without a
        # DRM master, so the membrane shader is compiled by the actual GPU driver.
        **({"EGL_PLATFORM": "surfaceless"} if blob_probe or gpu_probe else {}),
        QT_FORCE_STDERR_LOGGING="1",
        DBUS_SESSION_BUS_ADDRESS="unix:path=/nonexistent-hics-fm-test-bus",
        HICS_FM_SMOKE_OUTPUT=str(output),
        HICS_FM_EXPECTED_ROWS=(
            "10000" if large_prefix else "2305" if list_batches else str(payload_count + 3) if long_copy else "4" if detect_type_probe else "7" if mime_probe
            else "103" if live_times else "5" if gallery_probe else "4" if tree_copy_probe else "103" if report_pages_probe else "123" if refresh_probe
            # The permission fixture adds a symlink beside the usual three entries.
            else "4" if permissions_probe
            # The hardlink fixture adds `destination` to the usual three entries.
            else "4" if os.environ.get("HICS_FM_SMOKE_SPARSE") == "1"
            or os.environ.get("HICS_FM_SMOKE_MALFORMED") == "1"
            else "5" if raw_clipboard else "4" if hardlink_move else "3"
        ),
        HICS_FM_TEST_MOVE_TARGET=(
            "file://" + home.joinpath("destination").as_posix()
            if hardlink_move
            else "file://" + str(home / folder_name)
        ),
        HICS_FM_TEST_DESTINATION_URI=(home / folder_name).as_uri() if raw_destination else "",
    )
    if long_copy and os.environ.get("HICS_FM_PROGRESS_TEST_BUS"):
        bus_path = Path(os.environ["HICS_FM_PROGRESS_TEST_BUS"])
        fixture_check(bus_path.parent.parent == Path(tempfile.gettempdir()) and bus_path.is_socket())
        environment["DBUS_SESSION_BUS_ADDRESS"] = "unix:path=" + str(bus_path)
    if undo_move:
        fixture_check(move_probe and undo_move in ("key", "pointer", "conflict"))
        environment["HICS_FM_TEST_MOVE_SOURCE"] = "file2.txt"
        original_move_inode = (home / "file2.txt").stat().st_ino
    if a11y_probe:
        environment["HICS_FM_SMOKE_A11Y_HOME"] = str(home)
        # Names and roles are translated, so the probe runs under a catalog and the tree
        # must carry that catalog's strings. It used to pin the language here regardless of
        # HICS_FM_UI_LANGUAGE, so "run it in en" quietly measured the Russian tree; the
        # language comes from the caller and defaults to `ru`.
        a11y_language = os.environ.get("HICS_FM_UI_LANGUAGE", "").strip() or "ru"
        a11y_locale = {"ru": "ru_RU.UTF-8", "en": "en_US.UTF-8"}.get(a11y_language, "ru_RU.UTF-8")
        environment["LANGUAGE"] = a11y_language
        environment["LC_ALL"] = a11y_locale
        environment["LANG"] = a11y_locale
    if acl_edit_probe:
        environment["HICS_FM_TEST_ACL_EDIT"] = "1"
    if acl_default_probe:
        environment["HICS_FM_TEST_ACL_DEFAULT"] = "1"
    if detect_type_probe:
        environment["HICS_FM_TEST_DETECT_TYPE"] = "1"
        import mime_progress
        environment["HICS_FM_TEST_HDR_CRC"] = mime_progress.crc32c((home / "hdr").read_bytes())
    if capability_probe:
        environment["HICS_FM_TEST_REAL_CAPABILITY"] = "1"
        environment["HICS_FM_TEST_CAPABILITY_PERMITTED"] = "cap_setuid,cap_net_bind_service"
        environment["HICS_FM_TEST_CAPABILITY_INHERITABLE"] = ""
        environment["HICS_FM_TEST_CAPABILITY_EFFECTIVE"] = "1"
        environment["HICS_FM_TEST_CAPABILITY_ROOT"] = str(capability_root)
    if mime_probe:
        environment["HICS_FM_TEST_MIME_NAME"] = "hdr"
        environment["HICS_FM_TEST_MIME_EXPECT"] = "image/png"
        environment["HICS_FM_TEST_MIME_RARE_NAME"] = "rare.wwf"
        environment["HICS_FM_TEST_MIME_RARE_TYPE"] = "application/x-wwf"
        environment["HICS_FM_TEST_MIME_RARE_ICON"] = "description"
    if hardlink_move:
        environment["HICS_FM_TEST_MOVE_DIRECTORY"] = "1"
        environment["HICS_FM_TEST_MOVE_SOURCE"] = folder_name
    if report_probe:
        environment["HICS_FM_TEST_REPORT_DIRECTORY"] = str(private / "state/hics-fm/reports")
    tree_probe = environment.get("HICS_FM_SMOKE_COPY_TREE") == "1"
    if tree_probe:
        if environment.get("HICS_FM_SMOKE_COPY_JOB") != "1" or any(environment.get(flag) == "1" for flag in ("HICS_FM_SMOKE_COPY_RENAME", "HICS_FM_SMOKE_COPY_MKDIR")):
            raise SystemExit("tree probe requires COPY_JOB, separately from COPY_RENAME/COPY_MKDIR")
        tree_source = private / "tree-source"
        (tree_source / "sub").mkdir(parents=True)
        (tree_source / "a").write_bytes(b"tree payload")
        # Keep a large hole between two real extents, including through the second name.
        with (tree_source / "a").open("r+b") as payload:
            payload.seek(8 * 1024 * 1024)
            payload.write(b"end")
        (tree_source / "a").chmod(0o640)
        os.setxattr(tree_source / "a", b"user.hics.fixture", b"raw-\xff")
        subprocess.run(["setfacl", "-m", "u:65534:r--", str(tree_source / "a")], check=True)
        os.utime(tree_source / "a", ns=(1_700_000_000_000_000_100,) * 2)
        os.link(tree_source / "a", tree_source / "sub/b")
        (tree_source / "sub/link").symlink_to("../missing")
        tree_link = private / "literal-link"
        tree_link.symlink_to("missing-referent")
        def captured(path):
            m = path.lstat()
            return {"uri": path.as_uri(), "identity": {"deviceMajor": os.major(m.st_dev), "deviceMinor": os.minor(m.st_dev), "inode": str(m.st_ino), "mount": None, "birth": None}}
        environment["HICS_FM_TEST_TREE_SOURCES"] = json.dumps([captured(tree_source), captured(tree_link)])
    thumbnail_gate = gallery_probe and os.environ.get("HICS_FM_TEST_THUMBNAILS") == "1"
    if thumbnail_gate:
        import hashlib
        # The gate checks both shared classes; enable the documented opt-in explicitly
        # because the product default is large-only (REQ-THM-151).
        config = private / "config/hics-fm/config.toml"
        config.parent.mkdir(parents=True, exist_ok=True)
        config.write_text('"org.hics.files.thumbs.write_all_classes" = true\n')
        rejected = home / "file10.txt"
        environment["HICS_FM_TEST_THUMB_URI"] = rejected.as_uri()
        def cache_name(path):
            return hashlib.md5(path.as_uri().encode(), usedforsecurity=False).hexdigest() + ".png"
        shared = private / "cache/thumbnails"
        foreign = shared / "fail/peer" / cache_name(rejected)
        foreign.parent.mkdir(parents=True)
        write_png(foreign, [b"Thumb::URI\0" + rejected.as_uri().encode(),
                            b"Thumb::MTime\0" + str(int(rejected.stat().st_mtime)).encode()])
        foreign.chmod(0o600)
        original_failure = foreign.read_bytes()
        # The gallery rewrites red to green. Shared TMS is no-clobber,
        # whereas the private entry must describe the new generation.
        original_image = (home / "image-a.bmp").stat()
    if environment.get("HICS_FM_SMOKE_QUICKVIEW") == "1":
        import preview_fixture
        preview_image = preview_fixture.make_image(private, environment)
        environment["HICS_FM_TEST_PREVIEW_IMAGE_URI"] = preview_image.as_uri()
        bad = preview_image.with_name("truncated.mp4")
        bad.write_bytes(b"\x00\x00\x00\x20ftypisom")
        environment["HICS_FM_TEST_PREVIEW_BAD_URI"] = bad.as_uri()
    retained_probe = environment.get("HICS_FM_SMOKE_RETAINED_HISTORY") == "1"
    if retained_probe:
        allowed = {"HICS_FM_SMOKE_RETAINED_HISTORY", "HICS_FM_SMOKE_VERBOSE", "HICS_FM_SMOKE_NARROW"}
        incompatible = [key for key, value in environment.items() if key.startswith("HICS_FM_SMOKE_") and value == "1" and key not in allowed]
        if args.journal_fixture != "pending" or incompatible:
            raise SystemExit("retained history requires separate pending synthetic journal fixture: " + str(incompatible))
    journal_before = None
    directory_metadata_probe = environment.get("HICS_FM_SMOKE_DIRECTORY_METADATA") == "1"
    symlink_probe = environment.get("HICS_FM_SMOKE_SYMLINK_COPY") == "1"
    if symlink_probe:
        if directory_metadata_probe or args.journal_fixture not in ("gui-reviewed", "warnings"):
            raise SystemExit("symlink probe requires separate gui-reviewed or warnings fixture")
        symlink_victim = private / "symlink-victim"
        symlink_victim.write_bytes(b"untouched symlink referent")
        symlink_victim.chmod(0o600)
        victim_before = symlink_victim.stat()
        symlink_source = private / "source-link"
        symlink_target = private / "copied-link"
        symlink_source.symlink_to(symlink_victim)
        if args.journal_fixture == "warnings":
            symlink_target.symlink_to(symlink_victim)
    if directory_metadata_probe and args.journal_fixture not in ("gui-reviewed", "warnings"):
        raise SystemExit("directory metadata probe requires gui-reviewed or warnings fixture")
    if args.journal_fixture:
        mutation_probe = environment.get("HICS_FM_SMOKE_MKDIR") == "1" or environment.get("HICS_FM_SMOKE_RENAME") == "1" or environment.get("HICS_FM_SMOKE_COPY_JOB") == "1"
        if args.journal_fixture in ("reviewed", "gui-reviewed", "gui-copy-reviewed", "warnings") and not mutation_probe:
            raise SystemExit("reviewed fixture requires a mutation probe")
        if args.journal_fixture not in ("reviewed", "gui-reviewed", "gui-copy-reviewed", "warnings") and mutation_probe:
            raise SystemExit("journal failure fixture cannot run success mutation probes")
        journal_path = private / "state/hics-fm/undo.jsonl"
        journal_path.parent.mkdir(parents=True, mode=0o700)
        if args.journal_fixture in ("pending", "reviewed", "gui-reviewed", "gui-copy-reviewed", "warnings"):
            journal_path.write_text(json.dumps({"v": 1, "op": "01D39ZY06FGSCTVN4T2V9PKHFZ", "ts": "2026-11-27T00:00:00.000Z", "k": "op.begin", "kind": "mkdir", "source": None, "target": (home / "must-not-exist").as_uri()}) + "\n")
        else:
            journal_path.write_text("{broken}\n")
        if environment.get("HICS_FM_TEST_HISTORY_TITLE"):
            if args.journal_fixture != "gui-reviewed":
                raise SystemExit("metadata review requires gui-reviewed")
            annotation_file = home / "file2.txt"
            os.setxattr(annotation_file, "user.hics.comment", b"review without replay")
            annotation_before = annotation_file.read_bytes(), annotation_file.stat().st_ctime_ns
            seed = json.loads(journal_path.read_text())
            seed.update(kind="user_metadata", source=annotation_file.as_uri(),
                        target=annotation_file.as_uri(), observed=object_identity(annotation_file.stat()))
            journal_path.write_text(json.dumps(seed) + "\n")
        if args.journal_fixture == "gui-copy-reviewed":
            seed = json.loads(journal_path.read_text())
            seed.update(kind="copy", source=(home / "file2.txt").as_uri(), copy={"reflink": True, "preserve_sparse": True, "preserve_mode": False, "preserve_times": False, "preserve_xattrs": False, "strict_durability": False})
            journal_path.write_text(json.dumps(seed) + "\n")
        if environment.get("HICS_FM_SMOKE_HARDLINK_RECOVERY") == "1":
            if args.journal_fixture != "gui-reviewed":
                raise SystemExit("hardlink recovery requires gui-reviewed fixture")
            source_stat = (home / "file2.txt").stat()
            parent_stat = home.stat()
            observed = {"device_major": os.major(source_stat.st_dev), "device_minor": os.minor(source_stat.st_dev), "inode": source_stat.st_ino, "birth": None}
            parent_observed = {"device_major": os.major(parent_stat.st_dev), "device_minor": os.minor(parent_stat.st_dev), "inode": parent_stat.st_ino, "birth": None}
            seed = json.loads(journal_path.read_text())
            seed.update(kind="hardlink", source=(home / "file2.txt").as_uri(), observed=observed,
                hardlink={"expected_parent": parent_observed, "expected_parent_mount": None, "expected_source_mount": None, "strict_durability": True})
            journal_path.write_text(json.dumps(seed) + "\n")
        if directory_metadata_probe and args.journal_fixture == "gui-reviewed":
            metadata_source = home / folder_name
            metadata_source.chmod(0o750)
            metadata_target = private / "metadata-target"
            metadata_target.mkdir(mode=0o700)
            (metadata_target / "kept").write_bytes(b"preserve metadata target contents")
            metadata_before = metadata_target.stat()
            seed = json.loads(journal_path.read_text())
            seed.update(kind="directory_metadata", source=metadata_source.as_uri(), target=metadata_target.as_uri(),
                observed=object_identity(metadata_source.stat()), directory_metadata=directory_metadata_policy(metadata_source.stat(), metadata_before))
            journal_path.write_text(json.dumps(seed) + "\n")
        if symlink_probe and args.journal_fixture == "gui-reviewed":
            seed = json.loads(journal_path.read_text())
            seed.update(kind="copy_symlink", source=symlink_source.as_uri(), target=symlink_target.as_uri(),
                observed=object_identity(symlink_source.lstat()),
                symlink=symlink_copy_policy(symlink_source.lstat(), private.stat()))
            journal_path.write_text(json.dumps(seed) + "\n")
        if args.journal_fixture == "warnings":
            warning_source = private / "warning-source"
            warning_target = private / "completed-copy"
            if symlink_probe:
                warning_source, warning_target = symlink_source, symlink_target
            elif directory_metadata_probe:
                warning_source.mkdir(mode=0o750)
                warning_target.mkdir(mode=0o700)
                (warning_target / "kept").write_bytes(b"preserve metadata warning contents")
                metadata_before = warning_target.stat()
            else:
                warning_source.write_bytes(b"complete copy data")
                warning_target.write_bytes(warning_source.read_bytes())
            common = {"v": 1, "op": "01D39ZY06FGSCTVN4T2V9PKHFZ", "ts": "2026-11-27T00:00:00.000Z"}
            policy = {"reflink": True, "preserve_sparse": True, "preserve_mode": False, "preserve_times": False, "preserve_xattrs": True, "allow_metadata_warnings": True, "strict_durability": False}
            observed_stat = warning_target.lstat()
            observed = {"device_major": os.major(observed_stat.st_dev), "device_minor": os.minor(observed_stat.st_dev), "inode": observed_stat.st_ino, "birth": None}
            records = [dict(common, k="op.begin", kind="copy", source=warning_source.as_uri(), target=warning_target.as_uri(), copy=policy), dict(common, k="step.done", step=0, created=warning_target.as_uri(), tmp=None, observed=observed), dict(common, k="op.commit", items=1, bytes=18, warnings={"xattrs_unsupported": True, "selinux_denied": True, "capabilities_denied": True})]
            if directory_metadata_probe:
                records[0].pop("copy")
                records[0].update(kind="directory_metadata", observed=object_identity(warning_source.stat()),
                    directory_metadata=directory_metadata_policy(warning_source.stat(), warning_target.stat(), True))
                records[1]["created"] = None
                records[2]["bytes"] = 0
            if symlink_probe:
                records[0].pop("copy")
                records[0].update(kind="copy_symlink", observed=object_identity(warning_source.lstat()),
                    symlink=symlink_copy_policy(warning_source.lstat(), private.stat(), True))
                records[2]["bytes"] = 0
            journal_path.write_text("".join(json.dumps(event) + "\n" for event in records))
            environment["HICS_FM_SMOKE_WARNINGS"] = "1"
        if environment.get("HICS_FM_SMOKE_RECOVERY_NAV") == "1":
            if args.journal_fixture != "pending":
                raise SystemExit("recovery navigation requires unchanged pending fixture")
            navigation_directory = home / folder_name / os.fsdecode(b"recovery-\xff")
            navigation_directory.mkdir()
            (navigation_directory / "kept.txt").write_text("unchanged recovery navigation")
            seed = json.loads(journal_path.read_text())
            seed.update(source=(home / "file2.txt").as_uri(), target=(navigation_directory / "missing-target").as_uri(), kind="rename")
            journal_path.write_text(json.dumps(seed) + "\n")
            environment["HICS_FM_TEST_RECOVERY_DIRECTORY"] = navigation_directory.as_uri()
            environment["HICS_FM_TEST_RECOVERY_HOME"] = home.as_uri()
        if retained_probe:
            # Synthetic journal with real payloads; this does not execute a cross-FS move.
            retained_payloads = []
            retained_absent = []
            records = []
            for index in range(51):
                operation = f"{index + 1:026d}"
                source = home / folder_name / f"absent-source-{index}"
                intended = home / folder_name / f".hics-retained-intended-{index}" / "payload"
                actual_parent = home / folder_name / os.fsdecode(b".hics-retained-actual-" + str(index).encode() + (b"-\xff" if index == 0 else b""))
                actual_parent.mkdir(mode=0o700)
                actual = actual_parent / "payload"
                actual.mkdir(mode=0o700)
                sentinel = actual / "sentinel"
                contents = f"retained sentinel {index}\n".encode()
                sentinel.write_bytes(contents)
                retained_payloads.append((actual, object_identity(actual.stat()), sentinel, contents, object_identity(sentinel.stat())))
                retained_absent.extend((source, intended))
                common = {"v": 1, "op": operation, "ts": "2026-11-27T00:00:00.000Z"}
                records.append(dict(common, v=2, retirement="retained_source", k="op.begin", kind="rename", source=source.as_uri(), target=intended.as_uri()))
                records.append(dict(common, k="step.done", step=0, created=None if index == 1 else actual.as_uri(), tmp=None, observed=None if index == 1 else object_identity(actual.stat())))
                if index >= 2:
                    records.append(dict(common, k="op.reviewed"))
            journal_path.write_text("".join(json.dumps(event) + "\n" for event in records))
            environment["HICS_FM_TEST_RETAINED_OP"] = f"{1:026d}"
            environment["HICS_FM_TEST_RETAINED_PAYLOAD"] = retained_payloads[0][0].as_uri()
            environment["HICS_FM_TEST_RETAINED_DIRECTORY"] = retained_payloads[0][0].parent.as_uri()
            environment["HICS_FM_TEST_RECOVERY_HOME"] = home.as_uri()
        journal_path.chmod(0o600)
        journal_before = journal_path.read_bytes()
        environment["HICS_FM_SMOKE_JOURNAL_KIND"] = args.journal_fixture
        environment["HICS_FM_SMOKE_JOURNAL_FAILURE"] = "0" if retained_probe or args.journal_fixture in ("reviewed", "gui-reviewed", "gui-copy-reviewed", "warnings") else "1"
    if args.journal_fixture in ("gui-reviewed", "gui-copy-reviewed"):
        environment["HICS_FM_SMOKE_RECOVERY"] = "1"
    for key in ("QT_PLUGIN_PATH", "QML_IMPORT_PATH", "LD_LIBRARY_PATH"):
        environment.pop(key, None)
    if args.journal_fixture == "reviewed":
        reviewed = subprocess.run([str(args.cli_binary.resolve()), "journal", str(journal_path), "--json", "--ack-reviewed", "01D39ZY06FGSCTVN4T2V9PKHFZ"], env=environment, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, timeout=10)
        if reviewed.returncode:
            raise SystemExit(f"CLI review failed: {reviewed.stderr}")
        expect_equal(json.loads(reviewed.stdout)["pending"], [], case=args.output.name)
        journal_before = journal_path.read_bytes()
    if os.environ.get("HICS_FM_SMOKE_VERBOSE") == "1":
        print("probe flags:", {k: v for k, v in environment.items() if k.startswith("HICS_FM_SMOKE_")})
    display_test = environment.get("HICS_FM_TEST_DISPLAY")
    if display_test:
        import runpy
        oracle = runpy.run_path(str(Path(__file__).with_name("check-contrast.py")))
        colours = oracle["parse_dark"]()[0]
        if display_test == "light":
            colours = oracle["parse_light"](colours)
        for role in ("onSurface", "onSurfaceVariant", "outline", "outlineVariant"):
            colours[role] = "#000000" if display_test == "light" else "#ffffff"
        environment["HICS_FM_EXPECT_DISPLAY"] = json.dumps(colours)
        policy = private / "config/hics-fm/config.toml"
        policy.parent.mkdir(parents=True, exist_ok=True)
        policy.write_text("version = 1\n[a11y]\nreduce_motion = true\n")
    broken_views = os.environ.get("HICS_FM_SMOKE_VIEWSTATE_CORRUPT") == "1"
    if environment.get("HICS_FM_TEST_HOVER") == "2":
        policy = private / "config/hics-fm/config.toml"
        policy.parent.mkdir(parents=True, exist_ok=True)
        policy.write_text("version = 1\n[view]\nhover_preview = true\n")
    if args.copy_reflink:
        policy = private / "config/hics-fm/config.toml"
        policy.parent.mkdir(parents=True, exist_ok=True)
        with policy.open("x") as stream:
            stream.write(f"version = 1\n[ops.copy]\nreflink = {args.copy_reflink}\n")
    broken_views_path = private / "config/hics-fm/views.json"
    if args.report_toolbar:
        if not report_probe or broken_views:
            raise SystemExit("--report-toolbar requires COPY_REPORT and a fresh view profile")
        # The default toolbar (including overflow) is exercised by copy-reveal.cpp.
        layout = {"labels": False, "order": ["copyToButton", "recoveryButton"], "hidden": []}
        toolbar = {"version": 1, "compact": True, "small": layout, "full": layout}
        broken_views_path.parent.mkdir(parents=True, exist_ok=True)
        with broken_views_path.open("x", encoding="utf-8") as profile:
            json.dump({"version": 1, "paneSession": {"toolbar": toolbar}}, profile)
    broken_views_body = b"{intentionally broken view preferences"
    if broken_views:
        broken_views_path.parent.mkdir(parents=True, exist_ok=True)
        broken_views_path.write_bytes(broken_views_body)
    def selection_inventory():
        return {str(path.relative_to(home)): (path.stat().st_ino,
                    path.read_bytes() if path.is_file() else None)
                for path in home.rglob('*')}
    if environment.get("HICS_FM_SMOKE_FORMAT") == "1" and not args.weston_prefix:
        runtime = private / "cloud-runtime"
        runtime.mkdir(mode=0o700)
        folder = runtime / "gvfs/google-drive:host=fixture/Cloud"
        folder.mkdir(parents=True)
        (folder / "child").write_bytes(b"fixture")
        environment.update(XDG_RUNTIME_DIR=str(runtime), HICS_FM_CLOUD_FIXTURE=folder.as_uri())
    original_selection_inventory = selection_inventory() if shared_selection_probe else None
    if args.weston_prefix:
        prefix = args.weston_prefix.resolve(strict=True)
        weston = (prefix / "bin/weston").resolve(strict=True)
        runtime = private / "run"
        runtime.mkdir(mode=0o700)
        # No host display, sockets, plugin paths, loader paths or desktop session.
        native_environment = {key: value for key, value in environment.items()
            if key.startswith("HICS_FM_") or key in ("HOME", "LANG", "LANGUAGE", "LC_ALL", "TZ",
                "CUDA_CACHE_PATH", "XDG_CONFIG_HOME", "XDG_CACHE_HOME", "XDG_DATA_HOME", "XDG_STATE_HOME")}
        native_environment.update(
            PATH="/usr/bin:/bin", TMPDIR=str(private), XDG_RUNTIME_DIR=str(runtime),
            WAYLAND_DISPLAY="hics-fm-private-live-times", QT_QPA_PLATFORM="wayland",
            QT_QPA_PLATFORMTHEME="", QT_QUICK_BACKEND="software",
            QT_WAYLAND_DISABLE_WINDOWDECORATION="1", QT_FORCE_STDERR_LOGGING="1",
            DBUS_SESSION_BUS_ADDRESS="unix:path=" + str(private / "absent-session-bus"),
            DBUS_SYSTEM_BUS_ADDRESS="unix:path=" + str(private / "absent-system-bus"),
            LD_LIBRARY_PATH=str(prefix / "lib") + ":" + str(prefix / "lib/weston"),
        )
        modules = sorted((prefix / "lib").glob("libweston-*/*.so")) + sorted((prefix / "lib/weston").glob("*.so"))
        native_environment["WESTON_MODULE_MAP"] = ";".join(path.name + "=" + str(path) for path in modules)
        app_result = Path(str(output) + ".app-result.json")
        app_result.unlink(missing_ok=True)
        output.unlink(missing_ok=True)
        launcher = private / "launch-app.py"
        launcher.write_text("import json, subprocess, pathlib\n"
            + "result = subprocess.run(" + repr([str(args.binary.resolve()), "--smoke-test"]) + ")\n"
            + "pathlib.Path(" + repr(str(app_result)) + ").write_text(json.dumps({'returncode': result.returncode}))\n"
            + "raise SystemExit(result.returncode)\n")
        session_log = Path(str(output) + ".weston.log")
        process = None
        try:
            with session_log.open("w") as log:
                # Weston's launcher supplies compositor readiness; no sleep/socket polling.
                process = subprocess.Popen([str(weston), "--backend=headless", "--renderer=pixman", "--fake-seat",
                    "--shell=kiosk-shell.so", "--width=1100", "--height=760", "--idle-time=0", "--no-config",
                    "--socket=hics-fm-private-live-times", "--", sys.executable, str(launcher)],
                    env=native_environment, stdout=log, stderr=log, start_new_session=True)
                status = process.wait(timeout=65)
        finally:
            if process is not None:
                try:
                    os.killpg(process.pid, signal.SIGTERM)
                except ProcessLookupError:
                    pass
                try:
                    process.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    os.killpg(process.pid, signal.SIGKILL)
                    process.wait(timeout=5)
        native_log = session_log.read_text()
        assert status == 0, f"Weston failed ({status}): {native_log[-4000:]}"
        assert app_result.exists() and json.loads(app_result.read_text())["returncode"] == 0, native_log[-4000:]
        if args.standalone:
            fixture_check(not (private / "state/hics/scheme.json").exists(), invariant="unexpected shell palette")
            fixture_check(not (private / "config/hics").exists(), invariant="unexpected shell settings")
            fixture_check(not (private / "absent-session-bus").exists())
            print("PASS standalone Wayland with no shell configuration, session bus or X11 display")
        else:
            for marker in ("PASS real pointer hover:", "PASS live timer:", "PASS live resume:"):
                assert marker in native_log, native_log[-4000:]
        assert "hics-fm-qml:" not in native_log and "hics-fm-app: GUI exited" not in native_log, native_log[-4000:]
        fixture_check(output.read_bytes().startswith(b"\x89PNG\r\n\x1a\n"), invariant="native app did not save PNG")
        result = subprocess.CompletedProcess([], 0, "", native_log)
    else:
        if environment.get("HICS_FM_SMOKE_COLLATION") == "ties":
            order = ["é.txt", "e\u0301.txt"]
            if environment.get("HICS_FM_REVERSE_FIXTURE") == "1":
                order.reverse()
            for old, new in zip(("file2.txt", "file10.txt"), order):
                (home / old).rename(home / new)
        command = [str(args.binary.resolve()), "--smoke-test"]
        if environment.get("HICS_FM_TEST_DATA_IO") == "1":
            import signal
            for mode, expected in (("read", 0), ("inject", -signal.SIGSYS)):
                guarded = subprocess.run(command, env=dict(environment, HICS_FM_MODEL_GUARD=mode),
                                         capture_output=True, timeout=20)
                if guarded.returncode != expected or b"HICS_ROLE_GUARD_START" not in guarded.stderr:
                    raise RuntimeError(f"model guard {mode}: {guarded.returncode} {guarded.stderr[-500:]}")
            print("PASS model syscall guard with injected read")
        if environment.get("HICS_FM_TEST_HANDLERS")=="1" or environment.get("HICS_FM_TEST_HOVER")=="1":
            import handler_fixture
            handler_fixture.install(private,environment)
        if environment.get("HICS_FM_TEST_ACTIONS") == "1":
            plugin = private / "data/hics-fm/plugins"
            manifest = """[plugin]
name="Test action"
id="test.delay"
author="Fixture"
version="1.2"
api_version="1.0"
abi=1
permissions=["spawn:dirname"]
[[action]]
id="wait"
title="Check timeout"
mime=["text/*","application/*"]
schemes=["file"]
program="dirname"
argv=[{literal="60"}]
"""
            for key, version in (("slow","1.0"), ("obsolete","99.0")):
                folder = plugin / key
                folder.mkdir(parents=True)
                (folder / "plugin.toml").write_text(manifest.replace('api_version="1.0"', f'api_version="{version}"'))
            command = ["bwrap", "--die-with-parent", "--bind", "/", "/", "--dev", "/dev", "--ro-bind",
                       "/usr/bin/sleep", "/usr/bin/dirname", "--", *command]
        if drop_fixture == "8":
            command = ["bwrap", "--die-with-parent", "--bind", "/", "/", "--dev-bind", "/dev", "/dev",
                       "--proc", "/proc", "--ro-bind", str(home), str(home), "--", *command]
        readonly_thumbnails = os.environ.get("HICS_FM_TEST_THUMB_READONLY") == "1"
        if readonly_thumbnails:
            if not gallery_probe or thumbnail_gate:
                parser.error("read-only cache needs gallery without the publication probe")
            cache_root = private / "cache"
            cache_root.mkdir(exist_ok=True)
            fixture_check(not list(cache_root.iterdir()))
            command = ["bwrap", "--die-with-parent", "--bind", "/", "/", "--dev-bind", "/dev", "/dev",
                       "--proc", "/proc", "--ro-bind", str(cache_root), str(cache_root),
                       "--", *command]
        if long_copy and os.environ.get("HICS_FM_TEST_TERMINATE_COPY") == "1":
            import termination_fixture
            termination_fixture.run(command, environment, private, home, payload_count, copy_pause_probe)
            raise SystemExit(0)
        if environment.get("HICS_FM_SMOKE_KEYBOARD") == "1":
            import keyboard_fixture
            result = keyboard_fixture.run(command, environment, private, output)
        elif environment.get("HICS_FM_TEST_MANAGER") == "1":
            import manager_fixture
            result = manager_fixture.run(command, environment, home, output, args.cli_binary.resolve())
        else:
            result = subprocess.run(
                command, env=environment,
                stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True,
                timeout=65 if live_times or long_copy else 60 if (report_pages_probe or trash_probe or move_probe or language_probe or keys_probe or structure_probe or view_probes) else 20,
            )
        if readonly_thumbnails and result.returncode == 0:
            fixture_check(not list(cache_root.iterdir()))
            fixture_check("PASS gallery actual main/thumbnail pixels", 'in', result.stderr)
            print("PASS gallery renders from memory with an empty read-only cache")
    if os.environ.get("HICS_FM_SMOKE_VERBOSE") == "1":
        # Debug aid for the long trash/panel flows: show the app log first.
        print(f"--- app stderr (rc={result.returncode}) ---\n{result.stderr}")
    if drop_fixture == "6":
        expect_equal(drop_bookmarks.read_text(), drop_data, case=args.output.name)
    if result.returncode:
        raise SystemExit(f"GUI smoke failed ({result.returncode}):\n{result.stderr}")
    if a11y_probe:
        for parent in (home, home / "folder"):
            expect_equal((parent / "file2.txt").read_bytes(), b"second file", case="accessible toolbar paste")
    if environment.get("HICS_FM_SMOKE_QUICKVIEW") == "1" and any(
        environment.get("HICS_FM_SMOKE_" + flag) == "1" for flag in ("OVERSIZED", "RESTRICTED")
    ):
        preview_fixture.verify_enlarged(output)
    if navigation:
        fixture_check(f"PASS navigation fixture {navigation}", "in", result.stderr)
        if navigation in ("1", "2", "6"):
            expected = {"leaf": b"keep"}
            if navigation in ("1","6"):
                expected["file2.txt"] = b"second file"
            expect_equal({f.name: f.read_bytes() for f in deep.iterdir()}, expected, case="spring target")
            expect_equal((home/"file2.txt").read_bytes(), b"second file", case="spring original")
            fixture_check(Path(str(output)+".hold.png").is_file(), invariant="hold frame missing")
    if environment.get("HICS_FM_TEST_HANDLERS")=="1":
        handler_fixture.verify(private,home,result.stderr,environment.get("HICS_FM_TEST_ROUTE"))
    if environment.get("HICS_FM_TEST_ACTIONS") == "1":
        fixture_check("PASS extensions selection, focus during timeout and recovery", "in", result.stderr)
        fixture_check("unsupported api_version", "in", result.stderr)
        fixture_check(Path(str(output) + ".actions.png").read_bytes().startswith(b"\x89PNG"))
        print("PASS actions Qt focus and deadline")
    if environment.get("HICS_FM_SMOKE_PICKER") == "1":
        history = json.loads((private / "config/hics-fm/views.json").read_text())["paneSession"]["picker_folders"]
        if "PICKER verified" not in result.stderr or dict(history) != {"images": home.as_uri(), "documents": (home / "folder").as_uri()}:
            raise SystemExit(f"picker history mismatch: {history!r}, {result.stderr}")
    if copy_cancel_probe:
        import copy_cancel_fixture
        for marker in copy_cancel_fixture.verify(home, payload_count, result.stderr):
            print(marker)
        print("PASS: long real copy paused at half, held 2000 ms, resumed, cancelled twice; partial target")
        raise SystemExit(0)
    if copy_pause_probe:
        fixture_check("PASS: long copy paused at" in result.stderr,
                      invariant="long pause probe did not pause")
        fixture_check("PASS: long copy resumed after" in result.stderr,
                      invariant="long pause probe did not resume")
        fixture_check("PASS: long copy finished" in result.stderr,
                      invariant="long pause probe did not finalize")
    if environment.get("HICS_FM_TEST_EXTENDED_PROPERTIES") == "1":
        if environment.get("HICS_FM_SMOKE_PROPERTIES") != "1":
            raise SystemExit("Extended properties require HICS_FM_SMOKE_PROPERTIES=1")
        expect_equal(os.getxattr(home / "file2.txt", b"user.test-\xff"), b"private-content", case=args.output.name)
        fixture_check(Path(str(output) + ".details.png").read_bytes().startswith(b"\x89PNG\r\n\x1a\n"))
        if environment.get("HICS_FM_TEST_SYNTHETIC_LABEL") == "1":
            fixture_check("fixture: returned synthetic SELinux context", 'in', result.stderr)
        print("PASS: properties show sparse runs and byte names without changing the attribute")
    if environment.get("HICS_FM_TEST_SYNTHETIC_CAPABILITY") == "1":
        fixture_check(environment.get("HICS_FM_SMOKE_PROPERTIES"), '==', "1")
        mode = environment.get("HICS_FM_TEST_CAPABILITY_ERROR")
        if mode:
            fixture_check(("PASS capability error state: " + mode) in result.stderr)
            fixture_check((Path(str(output) + ".capabilities-error-" + mode + ".png")).exists())
        else:
            fixture_check("fixture: returned synthetic file capability", 'in', result.stderr)
            fixture_check("PASS capability badges", 'in', result.stderr)
            fixture_check(Path(output).read_bytes()[:8], '==', b"\x89PNG\r\n\x1a\n")
            fixture_check(Path(str(output) + ".capabilities.png").read_bytes()[:8], '==', b"\x89PNG\r\n\x1a\n")
    if large_prefix:
        assert 'PASS type-ahead prefix and match in status bar "fil" "file2.txt" 10000' in result.stderr, result.stderr[-1500:]
    if list_batches:
        import re
        actual = re.findall(r"LIST_BATCH (\d+) (\d+)", result.stderr)
        assert actual == [("0", "1024"), ("1024", "1024"), ("2048", "257")], actual
        print("PASS: ordered GUI thread publication 1024 + 1024 + 257 and missing directory sizes")
    if environment.get("HICS_FM_SMOKE_HEADER_HORIZONTAL") == "1":
        fixture_check(environment.get("HICS_FM_SMOKE_HEADER_GEOMETRY") == "1", invariant="horizontal probe requires header geometry")
        assert "PASS: narrow split640 retains live filenames; real horizontal scrollbar mouse drag" in result.stderr, result.stderr
        assert "PASS: narrow scrolled split header corner plates" in result.stderr, result.stderr
        fixture_check(Path(str(output) + ".horizontal.png").read_bytes().startswith(b"\x89PNG\r\n\x1a\n"))
    if environment.get("HICS_FM_SMOKE_COLLATION"):
        assert "PASS collation" in result.stderr, result.stderr[-1600:]
    if environment.get("HICS_FM_SMOKE_SPARSE") == "1":
        info = (home / "sparse.img").stat()
        fixture_check(info.st_blocks and f"logical={info.st_size} allocated={info.st_blocks * 512}" in result.stderr)
    if environment.get("HICS_FM_SMOKE_MALFORMED") == "1":
        fixture_check(os.path.isfile(os.fsencode(home) + b"/bad\xffname.txt"))
    if thumbnail_gate:
        assert "thumbnail admission foreign_or_shared=true" in result.stderr, result.stderr[-2000:]
        assert "thumbnail probe source generation" not in result.stderr, result.stderr[-2000:]
        expect_equal(foreign.read_bytes(), original_failure, case=args.output.name)
        source = home / "image-a.bmp"
        latest = source.stat()
        fixture_check(original_image.st_mtime_ns, '!=', latest.st_mtime_ns)
        import sqlite3
        index = private / "cache/hics-fm/thumbs/index.sqlite3"
        db = sqlite3.connect(index.as_uri() + "?mode=ro", uri=True)
        try:
            expect_equal(db.execute("PRAGMA journal_mode").fetchone(), ("wal",), case=args.output.name)
            expect_equal(db.execute("PRAGMA quick_check").fetchone(), ("ok",), case=args.output.name)
        finally:
            db.close()
        expect_equal(list(shared.rglob("index.sqlite3*")), [], case=args.output.name)
        for directory, edge, expected in [
            (shared / "normal", 128, original_image),
            (shared / "large", 256, original_image),
            (private / "cache/hics-fm/thumbs/large", 256, latest),
        ]:
            cached = directory / cache_name(source)
            png = cached.read_bytes()
            fixture_check(png[:8] == b"\x89PNG\r\n\x1a\n" and png[24] == 8)
            offset, tags, chunks = 8, {}, []
            while offset < len(png):
                length, kind = struct.unpack_from(">I4s", png, offset)
                end = offset + 8 + length
                data = png[offset + 8:end]
                expect_equal(struct.unpack_from(">I", png, end)[0], zlib.crc32(kind + data), case=args.output.name)
                assert kind in (b"IHDR", b"sRGB", b"tEXt", b"IDAT", b"IEND"), kind
                chunks.append(kind)
                if kind == b"tEXt":
                    key, value = data.split(b"\0", 1)
                    fixture_check(key, 'not in', tags)
                    tags[key] = value
                offset = end + 4
            fixture_check(chunks[:2] == [b"IHDR", b"sRGB"] and chunks[-1] == b"IEND")
            fixture_check(chunks.count(b"sRGB") == 1 and b"IDAT" in chunks)
            expect_equal(tags[b"Thumb::URI"], source.as_uri().encode(), case=args.output.name)
            expect_equal(tags[b"Thumb::MTime"], str(expected.st_mtime_ns // 10**9).encode(), case=args.output.name)
            expect_equal(tags[b"Thumb::Size"], str(expected.st_size).encode(), case=args.output.name)
            expect_equal(tags[b"Hics::SourceIdentity"], ":".join(map(str, (expected.st_dev, expected.st_ino, expected.st_size, *divmod(expected.st_mtime_ns, 10**9), *divmod(expected.st_ctime_ns, 10**9)))).encode(), case=args.output.name)
            expect_equal(tags[b"Thumb::Mimetype"], b"image/bmp", case=args.output.name)
            fixture_check(tags[b"Software"].startswith(b"HICS Files ")
                          and any(ch in b"0123456789" for ch in tags[b"Software"][11:]),
                          invariant=f"versioned Software tag {tags[b'Software']!r}")
            expect_equal(struct.unpack(">II", png[16:24]), (edge, edge * 3 // 4), case=args.output.name)
            expect_equal((cached.stat().st_mode & 0o777), 0o600, case=args.output.name)
        print("PASS gallery foreign failure suppresses source generation, both URI-MD5 classes published")
    if broken_views:
        expect_equal(broken_views_path.read_bytes(), broken_views_body, case=args.output.name)
        fixture_check("preference persistence disabled; original file preserved:", 'in', result.stderr)
        print("PASS: corrupt preference file preserved; GUI starts with memory defaults and diagnostic")
    if shared_selection_probe:
        expected_marker = ('PASS: active-pane routed pointer/key commands' if active_pane_probe
            else 'PASS: shared selection hidden A then Ctrl-add B' if selection_context_probe
            else 'PASS: mixed-parent Tree receipts survive collapse' if selection_mixed_probe
            else 'PASS: connected hidden A band B Escape')
        assert expected_marker in result.stderr, result.stderr
        if active_pane_probe:
            route = 'mouse' if environment.get('HICS_FM_SMOKE_ACTIVE_PANE_MOUSE') == '1' else 'keyboard'
            assert 'route=' + route in result.stderr, result.stderr
            source_pane = 'primary' if environment.get('HICS_FM_SMOKE_ACTIVE_PANE_FROM_PRIMARY') == '1' else 'secondary'
            assert 'sourcePane=' + source_pane in result.stderr, result.stderr
            assert 'PASS: rendered split header corners' in result.stderr, result.stderr
            assert 'PASS: active pane remains visibly outlined with zero selected objects' in result.stderr, result.stderr
            fixture_check(Path(str(args.output) + '.tooltip.png').read_bytes().startswith(b'\x89PNG\r\n\x1a\n'))
        journal = private / 'state/hics-fm/undo.jsonl'
        actual_inventory = selection_inventory()
        if active_pane_copy:
            assert '(copy executed;' in result.stderr, result.stderr
            from_primary = environment.get('HICS_FM_SMOKE_ACTIVE_PANE_FROM_PRIMARY') == '1'
            target_relative = folder_name + '/right/file2.txt' if from_primary else 'right-note.txt'
            target = home / target_relative
            source = home / 'file2.txt' if from_primary else home / folder_name / 'right' / 'right-note.txt'
            copied = actual_inventory.pop(target_relative)
            fixture_check(actual_inventory == original_selection_inventory, invariant='copy changed original fixture objects')
            fixture_check(copied[1] == source.read_bytes() == (b'second file' if from_primary else b'right pane data'))
            fixture_check(copied[0] != source.stat().st_ino, invariant='copy must not move or hard-link its source')
            records = [json.loads(line) for line in journal.read_text().splitlines()]
            expect_equal([r['k'] for r in records],
                         ['op.begin', 'step.done', 'op.commit', 'copy.batch'], case=args.output.name)
            expect_equal(len({r['op'] for r in records[:3]}), 1, case=args.output.name)
            fixture_check(records[3]['op'] != records[0]['op'], invariant='Undo has its own operation')
            [entry] = records[3]['entries']
            expect_equal((entry['target'], entry['identity']['object'], records[2]['bytes']),
                         (target.as_uri(), records[1]['observed'], len(copied[1])), case=args.output.name)
            fixture_check(records[0]['kind'] == 'copy' and records[0]['source'] == source.as_uri())
            expect_equal(records[0]['target'], target.as_uri(), case=args.output.name)
            expect_equal(records[1]['created'], target.as_uri(), case=args.output.name)
            expect_equal(int(records[1]['observed']['inode']), target.stat().st_ino, case=args.output.name)
            expect_equal(records[2]['items'], 1, case=args.output.name)
            print('PASS: active-pane copy preserves every original byte/inode; new target and terminal journal match disk')
        else:
            fixture_check(actual_inventory == original_selection_inventory, invariant='selection/dialog scenario mutated fixture files')
            fixture_check(not journal.exists() or not journal.read_bytes(), invariant='selection/dialog scenario started a namespace job')
            print('PASS: shared selection disk inventory, file bytes/inodes and empty mutation journal')
    if selection_context_probe:
        for suffix in ('.retained.png', '.filter-menu.png'):
            fixture_check(Path(str(args.output) + suffix).read_bytes().startswith(b'\x89PNG\r\n\x1a\n'))
    if environment.get('HICS_FM_SMOKE_VIEW_MENU') == '1':
        assert 'PASS: five native HICS view choices' in result.stderr, result.stderr
        assert 'PASS: controlled queued mode handoff preserves newer popup focus and Escape' in result.stderr, result.stderr
        for state in ('icons', 'list', 'columns', 'gallery', 'tree', 'hover', 'focus', 'pressed'):
            fixture_check(Path(str(args.output) + '.menu-' + state + '.png').read_bytes().startswith(b'\x89PNG\r\n\x1a\n'))
    if environment.get("HICS_FM_SMOKE_COLUMNS_CLOSE") == "1" or environment.get("HICS_FM_SMOKE_COLUMNS_CLOSE_LOADING") == "1":
        fixture_check(columns_stress, invariant="controlled close requires the depth fixture")
        journal = private / "state/hics-fm/undo.jsonl"
        fixture_check(not journal.exists() or not journal.read_bytes())
        fixture_check(not output.exists(), invariant="controlled close must precede generic capture")
        print("PASS: real window close, clean process shutdown and no namespace job; loading=" + str(environment.get("HICS_FM_SMOKE_COLUMNS_CLOSE_LOADING") == "1"))
        raise SystemExit(0)
    if transfer_figure:
        for suffix in (".transfer-3.png", ".transfer-4.png", ".transfer-7.png", ".transfer-8.png", ".transfer-9.png", ".transfer-10.png", ".transfer-11.png", ".transfer-12.png", ".transfer-13.png", ".transfer-14.png"):
            expect_equal(Path(str(output)+suffix).read_bytes()[:8], b"\x89PNG\r\n\x1a\n", case=args.output.name)
        journal = private / "state/hics-fm/undo.jsonl"
        fixture_check(not journal.exists() or not journal.read_bytes())
        fixture_check(not list((home / folder_name).iterdir()))
        print("PASS: synthetic preflight/rate/ETA/pause/resume/stall/finalizing QML frames, exact large-byte strings, no filesystem mutations")
    if permissions_probe:
        # Independent oracle, from this process, on disk, after the application is gone:
        # `stat(1)` rather than the controller the dialog used.
        def octal(path):
            result = subprocess.run(["stat", "-c", "%a", str(path)], stdout=subprocess.PIPE,
                stderr=subprocess.PIPE, text=True)
            if result.returncode:
                raise SystemExit(f"stat could not read {path}: {result.stderr.strip()}")
            return result.stdout.strip()
        def symbolic(path):
            result = subprocess.run(["stat", "-c", "%A", str(path)], stdout=subprocess.PIPE,
                stderr=subprocess.PIPE, text=True)
            if result.returncode:
                raise SystemExit(f"stat could not read {path}: {result.stderr.strip()}")
            return result.stdout.strip()
        changed = octal(home / "file10.txt")
        print("PASS: stat -c %a after the application exited: " + changed)
        records = [json.loads(row) for row in (private / "state/hics-fm/undo.jsonl").read_text().splitlines()]
        modes = [row["permission_modes"] for row in records if "permission_modes" in row]
        expected_modes = [[0o4755, 0o4751], [0o4751, 0o4751], [0o4751, 0o751],
                          [0o751, 0o751], [0o751, 0o640], [0o640, 0o640]]
        assert modes == expected_modes, f"properties journal expected {expected_modes}, got {modes}"

        assert changed == "640", f"the file is {changed}, the typed mode was 640"
        fixture_check(symbolic(home / "file10.txt")[3] != "s", invariant="set-user-ID survived the explicit removal")
        # REQ-META-047: the link was offered a bit and the change must not have reached it.
        fixture_check(octal(home / "link.txt") == "777", invariant="the symlink's own mode changed")
        fixture_check((home / "link.txt").is_symlink() and os.readlink(home / "link.txt") == "file10.txt")
        print("PASS: permissions editor changed file10.txt to 0640 and removed the special bit, "
              "left the symbolic link at 0777 and still pointing at file10.txt")
    if report_probe:
        report_path = Path(environment["HICS_FM_TEST_REPORT_DIRECTORY"]) / "last-copy-report.json"
        saved_report = json.loads(report_path.read_text())
        fixture_check(saved_report["format"] == "hics-copy-report" and saved_report["version"] == 1)
        fixture_check(saved_report["resultsComplete"])
        expect_equal(len(saved_report["results"]), saved_report["summary"]["processed"], case=args.output.name)
        expect_equal(len(saved_report["requestedSources"]), saved_report["summary"]["total"], case=args.output.name)
        failures = [row for row in saved_report["results"] if row["status"] == "error"]
        successes = [row for row in saved_report["results"] if row["status"] in ("ok", "warning")]
        skipped = [row for row in saved_report["results"] if row["status"] == "skipped"]
        expect_equal(len(failures) + len(skipped), saved_report["summary"]["failed"], case=args.output.name)
        expect_equal(len(failures), saved_report["summary"]["errors"], case=args.output.name)
        expect_equal(len(skipped), saved_report["summary"]["skipped"], case=args.output.name)
        expect_equal(len(successes), saved_report["summary"]["copied"], case=args.output.name)
        fixture_check(all(row["detail"].strip() and row["uri"] for row in failures + skipped))
        if export_errors:
            expect_equal((len(failures), len(skipped)), (1, 2), case=args.output.name)
            expect_equal({row["uri"] for row in skipped}, {(home / name).as_uri() for name in ("file2.txt", "file10.txt")}, case=args.output.name)
            expect_equal(failures[0]["uri"], (home / folder_name).as_uri(), case=args.output.name)
            fixture_check("PASS: full error list copied from report", 'in', result.stderr)
        expect_equal(report_path.stat().st_mode & 0o777, 0o600, case=args.output.name)
        journal = [json.loads(line) for line in (private / "state/hics-fm/undo.jsonl").read_text().splitlines()]
        begins = {record["op"]: record for record in journal if record["k"] == "op.begin"}
        for record in saved_report["results"]:
            if record["status"] in ("ok", "warning"):
                expect_equal(begins[record["operationId"]]["target"], record["targetUri"], case=args.output.name)
                expect_equal(begins[record["operationId"]]["source"], record["uri"], case=args.output.name)
        expect_equal(Path(str(output)+".report-search.png").read_bytes()[:8], b"\x89PNG\r\n\x1a\n", case=args.output.name)
        expect_equal(Path(str(output)+".report-error.png").read_bytes()[:8], b"\x89PNG\r\n\x1a\n", case=args.output.name)
        expect_equal(Path(str(output)+".report.png").read_bytes()[:8], b"\x89PNG\r\n\x1a\n", case=args.output.name)
        if report_pages_probe:
            expect_equal(len(saved_report["results"]), 103, case=args.output.name)
            if args.copy_reflink == "false":
                row = next(r for r in successes if r["uri"] == sparse_fixture.as_uri())
                data, holes = int(row["dataBytes"]), int(row["holeBytes"])
                expect_equal(int(row["logicalBytes"]), sparse_fixture.stat().st_size, case="logical size")
                expect_equal(data + holes, 8 << 20, case="extent totals")
                assert 0 < data < holes, ("sparse fixture lost holes", data, holes)
                assert "PASS sparse ranges rendered in report details" in result.stderr, result.stderr[-1000:]
                print("PASS sparse data and holes", data, holes)
            for suffix in (".report-results.png", ".report-details.png"):
                expect_equal(Path(str(output)+suffix).read_bytes()[:8], b"\x89PNG\r\n\x1a\n", case=args.output.name)
        before_report = report_path.read_bytes()
        before_journal = (private / "state/hics-fm/undo.jsonl").read_bytes()
        restored_environment = environment.copy()
        for key in list(restored_environment):
            if key.startswith("HICS_FM_SMOKE_") and key != "HICS_FM_SMOKE_NARROW":
                restored_environment.pop(key)
        restored_environment["HICS_FM_SMOKE_RESTORE_REPORT"] = "1"
        restored_output = Path(str(output) + ".restored.png")
        restored_environment["HICS_FM_SMOKE_OUTPUT"] = str(restored_output)
        restored = subprocess.run([str(args.binary.resolve()), "--smoke-test"], env=restored_environment,
            stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, timeout=60)
        if restored.returncode or "hics-fm-qml:" in restored.stderr:
            raise SystemExit(f"Restored-report GUI failed ({restored.returncode}):\n{restored.stderr}")
        expect_equal(restored_output.read_bytes()[:8], b"\x89PNG\r\n\x1a\n", case=args.output.name)
        expect_equal(report_path.read_bytes(), before_report, case=args.output.name)
        expect_equal((private / "state/hics-fm/undo.jsonl").read_bytes(), before_journal, case=args.output.name)
        print("PASS: second application process loads saved report via journal button and renders full results without journal/file mutation")
        backup = Path(str(report_path) + ".retry-fixture")
        backup.write_bytes(before_report)
        backup.chmod(0o600)
        report_path.write_bytes(b"{broken-report")
        retry_environment = restored_environment.copy()
        retry_environment["HICS_FM_SMOKE_RESTORE_RETRY"] = "1"
        retry_output = Path(str(output) + ".restore-retry.png")
        retry_environment["HICS_FM_SMOKE_OUTPUT"] = str(retry_output)
        retry = subprocess.run([str(args.binary.resolve()), "--smoke-test"], env=retry_environment,
            stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, timeout=60)
        if retry.returncode or "hics-fm-qml:" in retry.stderr:
            raise SystemExit(f"Report restore retry GUI failed ({retry.returncode}):\n{retry.stderr}")
        expect_equal(retry_output.read_bytes()[:8], b"\x89PNG\r\n\x1a\n", case=args.output.name)
        expect_equal(Path(str(retry_output) + ".load-error.png").read_bytes()[:8], b"\x89PNG\r\n\x1a\n", case=args.output.name)
        expect_equal(report_path.read_bytes(), before_report, case=args.output.name)
        expect_equal((private / "state/hics-fm/undo.jsonl").read_bytes(), before_journal, case=args.output.name)
        backup.unlink()
        print("PASS: malformed saved report shows GUI error, preserves empty state and permits actual retry after private fixture repair")

        print("PASS: actual saved complete report accessible after copy dialog close/reset, private mode and schema")
    if os.environ.get("HICS_FM_SMOKE_SPLIT") == "1":
        fixture_check("PASS: a second panel opens independently", "in", result.stderr)
        fixture_check("PASS split F6 and Shift+F6 leave both panes", "in", result.stderr)
        payloads = {"file2.txt": b"second file", "file10.txt": b"#!/bin/sh\n"}
        children = list((home / "folder").iterdir())
        expect_equal(len(children), 1, case="split destination count")
        moved = children[0]
        assert moved.name in payloads and not moved.is_symlink(), moved
        expect_equal(moved.read_bytes(), payloads.pop(moved.name), case="split moved bytes")
        fixture_check(moved.name, "not in", os.listdir(home))
        for name, data in payloads.items():
            expect_equal((home / name).read_bytes(), data, case="split preserved sibling")
    if display_test:
        import tomllib
        settings = tomllib.loads(policy.read_text())["a11y"]
        expected_mode = {"light": 1, "dark": 2}[display_test]
        if "PASS live display" not in result.stderr or settings.get("theme_mode") != expected_mode or settings.get("density") != 1 or not all(
                settings.get(k) is True for k in ("high_contrast", "reduce_motion")):
            raise SystemExit(f"Display policy failed: {settings} {result.stderr}")
    # Qt can report a failed incubation directly after the last smoke PASS.
    if "hics-fm-qml:" in result.stderr or any(
        "FileDelegate.qml" in line and "Object or context destroyed during incubation" in line
        for line in result.stderr.splitlines()
    ):
        raise SystemExit(f"QML warnings in GUI smoke:\n{result.stderr}")
    if not output.exists() or output.read_bytes()[:8] != b"\x89PNG\r\n\x1a\n":
        raise SystemExit("GUI did not produce a PNG frame")
    if journal_before is not None:
        if retained_probe:
            after = journal_path.read_bytes()
            fixture_check(after.startswith(journal_before), invariant="retained journal prefix changed")
            appended = [json.loads(line) for line in after[len(journal_before):].splitlines()]
            assert len(appended) == 1 and appended[0]["k"] == "op.reviewed" and appended[0]["op"] == environment["HICS_FM_TEST_RETAINED_OP"], appended
            for payload, identity, sentinel, contents, sentinel_identity in retained_payloads:
                expect_equal(object_identity(payload.stat()), identity, case=args.output.name)
                expect_equal(object_identity(sentinel.stat()), sentinel_identity, case=args.output.name)
                expect_equal(sentinel.read_bytes(), contents, case=args.output.name)
                expect_equal(list(payload.iterdir()), [sentinel], case=args.output.name)
                expect_equal(list(payload.parent.iterdir()), [payload], case=args.output.name)
            fixture_check(all(not path.exists() for path in retained_absent))
            print("PASS: synthetic retained journal GUI review appends exactly one review; all 51 real payloads remain intact")
        elif args.journal_fixture in ("reviewed", "gui-reviewed", "gui-copy-reviewed", "warnings"):
            fixture_check(journal_path.read_bytes().startswith(journal_before), invariant="reviewed history was rewritten")
            print("PASS: journal history preserved and subsequent actual GUI mutations allowed")
        else:
            fixture_check(journal_path.read_bytes() == journal_before, invariant="recovery evidence was changed")
            print(f"PASS: {args.journal_fixture} journal blocked GUI mutation and preserved original bytes")
        fixture_check(not (home / "must-not-exist").exists(), invariant="review changed the uncertain filesystem target")
        if environment.get("HICS_FM_TEST_HISTORY_TITLE"):
            reviewed_records = [json.loads(line) for line in journal_path.read_text().splitlines()]
            fixture_check(reviewed_records[1]["k"] == "op.reviewed" and reviewed_records[1]["op"] == seed["op"])
            expect_equal((annotation_file.read_bytes(), annotation_file.stat().st_ctime_ns), annotation_before, case=args.output.name)
            expect_equal(os.getxattr(annotation_file, "user.hics.comment"), b"review without replay", case=args.output.name)
            print("PASS metadata review preserved content, ctime and annotation")
        if environment.get("HICS_FM_SMOKE_HARDLINK_RECOVERY") == "1":
            seed_after = json.loads(journal_path.read_text().splitlines()[0])
            fixture_check(seed_after["kind"] == "hardlink" and seed_after["hardlink"]["strict_durability"])
            expect_equal((home / "file2.txt").stat().st_nlink, 1, case=args.output.name)
            print("PASS: uncertain hardlink reviewed through GUI without creating/removing any link")

        if symlink_probe:
            victim_after = symlink_victim.stat()
            expect_equal((victim_after.st_mode, victim_after.st_ctime_ns, victim_after.st_atime_ns, victim_after.st_mtime_ns), (victim_before.st_mode, victim_before.st_ctime_ns, victim_before.st_atime_ns, victim_before.st_mtime_ns), case=args.output.name)
            expect_equal(symlink_victim.read_bytes(), b"untouched symlink referent", case=args.output.name)
            expect_equal(os.readlink(symlink_source), str(symlink_victim), case=args.output.name)
            if args.journal_fixture == "warnings":
                expect_equal(os.readlink(symlink_target), str(symlink_victim), case=args.output.name)
            else:
                fixture_check(not symlink_target.exists() and not symlink_target.is_symlink())
            print("PASS: symlink recovery/warning inspection preserves literal links and referent mode/timestamps/payload")
        elif directory_metadata_probe:
            inspected = warning_target if args.journal_fixture == "warnings" else metadata_target
            after_metadata = inspected.stat()
            fixture_check(after_metadata.st_mode == metadata_before.st_mode and after_metadata.st_ctime_ns == metadata_before.st_ctime_ns)
            expected_contents = b"preserve metadata warning contents" if args.journal_fixture == "warnings" else b"preserve metadata target contents"
            expect_equal((inspected / "kept").read_bytes(), expected_contents, case=args.output.name)
            print("PASS: directory metadata recovery/warning UI preserves existing directory attributes and contents")
        elif args.journal_fixture == "warnings":
            fixture_check(warning_target.read_bytes() == warning_source.read_bytes() == b"complete copy data", invariant="warning inspection changed copied data")
    if environment.get("HICS_FM_SMOKE_MKDIR") == "1" or environment.get("HICS_FM_SMOKE_RENAME") == "1" or environment.get("HICS_FM_SMOKE_COPY_JOB") == "1" or raw_rename:
        if environment.get("HICS_FM_SMOKE_MKDIR") == "1" and environment.get("HICS_FM_SMOKE_MKDIR_BACKGROUND") == "1":
            log = result.stdout + result.stderr
            assert "PASS: background menu Create folder real early draft survives exit and next frame, Escape submits nothing" in log, log
            assert "mkdir background baseline during visible menu exit" in log, log
            fixture_check(not os.path.lexists(home / "background-draft"), invariant="canceled background draft created a namespace entry")
        journal = private / "state/hics-fm/undo.jsonl"
        all_records = [json.loads(line) for line in journal.read_text().splitlines()]
        # Large groups outlive the 500 per-file operations retained in the journal.
        parts = [event for event in all_records if event["k"] == "copy.part"]
        batch_records = [event for event in all_records if event["k"] == "copy.batch"]
        records = [event for event in all_records if event["k"] not in ("copy.batch", "copy.part")]
        if long_copy:
            fixture_check(len(parts) >= 2, invariant="missing multi-record copy Undo")
            expect_equal(all_records[-len(parts):], parts, case="contiguous Undo tail")
            expected_paths = {path.as_uri(): path for path in (home / folder_name).iterdir()}
            expect_equal(len(expected_paths), payload_count + 2, case="all copy targets on disk")
            seen = set()
            for index, part in enumerate(parts):
                expect_equal((part["op"], part["index"], part["count"]),
                             (parts[0]["op"], index, len(parts)), case="Undo sequence")
                for entry in part["entries"]:
                    uri = entry["target"]
                    fixture_check(uri in expected_paths and uri not in seen, invariant="unexpected Undo target")
                    seen.add(uri)
                    st = expected_paths[uri].lstat()
                    obj = entry["identity"]["object"]
                    expect_equal((obj["device_major"], obj["device_minor"], obj["inode"]),
                                 (os.major(st.st_dev), os.minor(st.st_dev), st.st_ino), case=uri)
            expect_equal(seen, set(expected_paths), case="complete Undo coverage")
        else:
            fixture_check(not parts, invariant="unexpected multipart Undo")
        created_targets = set()
        pending = set()
        for event in records:
            if event["k"] == "op.begin":
                fixture_check(event["op"], 'not in', pending)
                pending.add(event["op"])
                if event["kind"] == "rename":
                    fixture_check(event.get("observed"), invariant="rename begin lacks source observation")
            elif event["k"] == "step.done":
                fixture_check(event.get("observed"), invariant="successful step lacks target observation")
                if event.get("created"):
                    created_targets.add(event["created"])
            elif event["k"] in ("op.commit", "op.abort", "op.reviewed"):
                pending.remove(event["op"])
        fixture_check(not pending, invariant="GUI exit left an unconfirmed mutation")
        seen_batch = set()
        for event in batch_records:
            entries = event.get("entries") or []
            fixture_check(entries, invariant="copy.batch has no entries")
            fixture_check(event["op"], 'not in', seen_batch, invariant="duplicate copy.batch op id")
            seen_batch.add(event["op"])
            targets = [entry["target"] for entry in entries]
            fixture_check(len(targets) == len(set(targets)), invariant="copy.batch duplicate target")
            fixture_check(set(targets) <= created_targets,
                          invariant="copy.batch target was not an observed created target")
        expected = (5 if environment.get("HICS_FM_SMOKE_MKDIR") == "1" else 0) + (8 if environment.get("HICS_FM_SMOKE_RENAME") == "1" else 0)
        if raw_rename:
            expected += 3
        if environment.get("HICS_FM_SMOKE_COPY_JOB") == "1":
            if owner_copy_probe:
                # file2, file10 and the root-owned passwd: begin/step/commit each. The
                # warning on passwd emits no separate metadata step.
                expected += 9
            else:
                expected += 5 * (int(environment["HICS_FM_EXPECTED_ROWS"]) - 1)
            if environment.get("HICS_FM_SMOKE_COPY_RENAME") == "1":
                expected += 3 * (int(environment["HICS_FM_EXPECTED_ROWS"]) - 1)
            if environment.get("HICS_FM_SMOKE_COPY_MKDIR") == "1":
                expected += 5
        if args.journal_fixture in ("reviewed", "gui-reviewed", "gui-copy-reviewed", "warnings"):
            expected += 3 if args.journal_fixture == "warnings" else 2
        if tree_probe:
            expected += 28  # 7 tree commits + root-conflict abort + literal-link commit/conflict.
        if long_copy:
            fixture_check(f'PASS: long copy finished {payload_count + 2} files', 'in', result.stderr)
            expected = 500 * 3
        assert len(records) == expected, (len(records), expected)
        if environment.get("HICS_FM_SMOKE_COPY_JOB") == "1":
            # Long copies use copy.part, checked separately against every real inode.
            expected_batches = 0 if long_copy else 1 + int(environment.get("HICS_FM_SMOKE_COPY_RENAME") == "1")
            fixture_check(len(batch_records), '==', expected_batches, invariant="copy.batch count")
        else:
            fixture_check(not batch_records, invariant="copy batch without a copy job")
        print("PASS: actual GUI mutations persisted begin/step/terminal records with identities")
    if environment.get("HICS_FM_SMOKE_COPY_JOB") == "1":
        copy_target = home / folder_name
        if environment.get("HICS_FM_SMOKE_COPY_MKDIR") == "1":
            copy_target /= "Новая папка"
            fixture_check(copy_target.is_dir())
            expect_equal((home / "folder/occupied").read_bytes(), b"existing target", case=args.output.name)
        expect_equal((copy_target / "file2.txt").read_bytes(), (image_fixture if conflict_images else b"second file"), case=args.output.name)
        expect_equal((copy_target / "file10.txt").read_bytes(), (image_fixture if conflict_images else b"#!/bin/sh\n"), case=args.output.name)
        expect_equal((home / "file2.txt").read_bytes(), (image_fixture if conflict_images else b"second file"), case=args.output.name)
        if owner_copy_probe:
            target = copy_target / owner_copy_source.name
            fixture_check(target.is_file(), invariant="root-owned copy target missing")
            source_after = owner_copy_source.stat()
            expect_equal((source_after.st_mode, source_after.st_uid, source_after.st_gid,
                          source_after.st_size, owner_copy_source.read_bytes()),
                         (owner_source_before[0], 0, owner_source_before[2],
                          owner_source_before[3], owner_source_before[4]),
                         case="root-owned source unchanged")
            expect_equal(target.read_bytes(), owner_source_before[4], case="passwd copy content")
            target_stat = target.stat()
            expect_equal((target_stat.st_uid, target_stat.st_gid), (os.getuid(), os.getgid()),
                         case="copy target ownership")
            expect_equal(target_stat.st_mode & 0o7000, 0, case="copy target special bits")
            print("PASS: root-owned SUID copy report warning and target state")
        records = [json.loads(line) for line in (private / "state/hics-fm/undo.jsonl").read_text().splitlines()]
        sources = {(home / "file2.txt").as_uri(), (home / "file10.txt").as_uri()}
        if owner_copy_probe:
            sources.add(owner_copy_source.as_uri())
        if long_copy:
            if not copy_pause_probe and not copy_progress_probe:
                assert "PASS: live background navigation" in result.stderr, result.stderr
                fixture_check(not list((home / ".navigation").iterdir()))
            for index in range(payload_count):
                name = f"payload-{index:04}.bin"
                fixture_check((copy_target / name).read_bytes() == (home / name).read_bytes() == index.to_bytes(2, "big") * 8192)
                sources.add((home / name).as_uri())
        if raw_clipboard:
            raw_target = Path(os.fsdecode(os.fsencode(copy_target) + b"/raw-\xff.txt"))
            expect_equal(raw_target.read_bytes(), b"", case=args.output.name)
            expect_equal((copy_target / "line\nbreak.txt").read_bytes(), b"newline name", case=args.output.name)
            sources.update({Path(os.fsdecode(os.fsencode(home) + b"/raw-\xff.txt")).as_uri(), (home / "line\nbreak.txt").as_uri()})
        if environment.get("HICS_FM_SMOKE_COPY_MKDIR") == "1":
            mkdir_ids = {event["op"] for event in records if event["k"] == "op.begin" and event["kind"] == "mkdir" and event["target"] == copy_target.as_uri()}
            conflicts = {event["op"] for event in records if event["k"] == "op.begin" and event["kind"] == "mkdir" and event["target"] == (home / "folder/occupied").as_uri()}
            expect_equal(len(conflicts), 1, case=args.output.name)
            expect_equal(sum(event["k"] == "op.abort" and event["op"] in conflicts for event in records), 1, case=args.output.name)
            fixture_check(len(mkdir_ids) == 1, invariant="destination mkdir did not persist exactly one operation")
            expect_equal(sum(event["k"] == "op.commit" and event["op"] in mkdir_ids for event in records), 1, case=args.output.name)
            fixture_check(all(".." not in event.get("target", "").split("/") for event in records if event["k"] == "op.begin" and event["kind"] == "mkdir"), invariant="invalid '..' input started a mutation")
        copy_ids = {event["op"] for event in records if event["k"] == "op.begin" and event["kind"] == "copy" and event["source"] in sources}
        rename_copy = environment.get("HICS_FM_SMOKE_COPY_RENAME") == "1"
        expect_equal(sum(event["k"] == "op.commit" and event["op"] in copy_ids for event in records), (500 if long_copy else len(sources) * (2 if rename_copy else 1)), case=args.output.name)
        if rename_copy:
            fixture_check((copy_target / "file2 (2).txt").is_dir())
            expect_equal((copy_target / "file2 (3).txt").read_bytes(), (image_fixture if conflict_images else b"second file"), case=args.output.name)
            expect_equal((copy_target / "file10 (2).txt").read_bytes(), (image_fixture if conflict_images else b"#!/bin/sh\n"), case=args.output.name)
            if raw_clipboard:
                renamed_raw = Path(os.fsdecode(os.fsencode(copy_target) + b"/raw-\xff (2).txt"))
                expect_equal(renamed_raw.read_bytes(), b"", case=args.output.name)
                expect_equal((copy_target / "line\nbreak (2).txt").read_bytes(), b"newline name", case=args.output.name)
        expect_equal(sum(event["k"] == "op.abort" and event["op"] in copy_ids for event in records),
                     (0 if long_copy or owner_copy_probe else len(sources)), case=args.output.name)
        if tree_probe:
            copied_tree = copy_target / "tree-source"
            source_file = tree_source / "a"
            copied_file = copied_tree / "a"
            expect_equal(copied_file.read_bytes(), source_file.read_bytes(), case=args.output.name)
            fixture_check(copied_file.stat().st_blocks * 512, '<', copied_file.stat().st_size // 2)
            expect_equal(copied_file.stat().st_mode & 0o777, 0o640, case=args.output.name)
            expect_equal(copied_file.stat().st_mtime_ns, source_file.stat().st_mtime_ns, case=args.output.name)
            expect_equal(copied_file.stat().st_nlink, 2, case=args.output.name)
            for attr in (b"user.hics.fixture", b"system.posix_acl_access"):
                assert os.getxattr(copied_file, attr) == os.getxattr(source_file, attr), attr
            expect_equal((copied_tree / "a").stat().st_ino, (copied_tree / "sub/b").stat().st_ino, case=args.output.name)
            fixture_check((copied_tree / "a").stat().st_ino, '!=', (tree_source / "a").stat().st_ino)
            expect_equal(os.readlink(copied_tree / "sub/link"), "../missing", case=args.output.name)
            expect_equal(os.readlink(copy_target / "literal-link"), "missing-referent", case=args.output.name)
            tree_begins = [r for r in records if r["k"] == "op.begin" and r.get("source", "") and r["source"].startswith(tree_source.as_uri())]
            fixture_check(any(r["kind"] == "hardlink" for r in records if r["k"] == "op.begin"))
            expect_equal(sum(r["kind"] == "directory_metadata" for r in tree_begins), 2, case=args.output.name)
            print("PASS: real QML copy job recursively copies injected captured directory/link fixtures, preserves new hardlink group, refuses existing roots")
        if args.copy_reflink:
            begins = [e for e in records if e["k"] == "op.begin" and e["kind"] == "copy"]
            fixture_check(len(begins) >= 2, invariant="expected at least two journaled file copies")
            if tree_probe:
                fixture_check(any(e in tree_begins for e in begins), invariant="missing recursive copy policy")
            for event in begins:
                expect_equal(event["copy"]["reflink"], args.copy_reflink == "true", case=event["op"])
            (copy_target / "file2.txt").write_bytes(b"edited")
            expect_equal((home / "file2.txt").read_bytes(), image_fixture if conflict_images else b"second file", case=args.output.name)
            print("PASS copy policy", args.copy_reflink, "records", len(begins))
        print("PASS: actual copy files, source/conflict preservation and durable copy terminals")
    if refresh_probe and os.environ.get("HICS_FM_SMOKE_SORT_ANCHOR") == "1":
        fixture_check((home / "item-0090.txt").exists() and not (home / "!inserted.txt").exists())
    elif refresh_probe:
        expect_equal((home / "!inserted.txt").read_bytes(), b"inserted", case=args.output.name)
        fixture_check(not (home / "item-0090.txt").exists())
        expect_equal((home / "item-0060.txt").read_bytes(), b"replacement", case=args.output.name)
        fixture_check(not (home / "draft-in-progress.txt").exists())
        fixture_check((home / "file2.txt").read_bytes() == (home / "file2 (2).txt").read_bytes() == b"second file")
        events = [json.loads(line) for line in (private / "state/hics-fm/undo.jsonl").read_text().splitlines()]
        expect_equal([event["k"] for event in events],
                     ["op.begin", "step.done", "op.commit", "copy.batch"], case=args.output.name)
        begin, step, commit, batch = events
        target = (home / "file2 (2).txt").as_uri()
        expect_equal((begin["kind"], begin["source"], begin["target"]),
                     ("copy", (home / "file2.txt").as_uri(), target), case=args.output.name)
        expect_equal((step["op"], commit["op"], step["created"], commit["items"], commit["bytes"]),
                     (begin["op"], begin["op"], target, 1, len(b"second file")), case=args.output.name)
        [undo_entry] = batch["entries"]
        expect_equal((undo_entry["target"], undo_entry["identity"]["object"]),
                     (target, step["observed"]), case=args.output.name)
        expect_equal(step["observed"]["inode"], (home / "file2 (2).txt").stat().st_ino,
                     case=args.output.name)
        print("PASS: stable refresh/cursor/selection/scroll, failure snapshot/recovery and own-copy automatic refresh without reset")
        if watch_probe:
            print("PASS: external namespace/replacement and moved-directory detection via " + ("real polling fallback" if poll_probe else "real inotify") + ", without F5; automatic recovery after return")
    trash_undo = trash_probe and os.environ.get("HICS_FM_TEST_TRASH_UNDO") == "1"
    if trash_probe or restore_probe:
        events = [json.loads(line) for line in (private / "state/hics-fm/undo.jsonl").read_bytes().splitlines()]
        for kind in (["trash", "restore_trash"] if trash_undo else ["trash" if trash_probe else "restore_trash"]):
            begin, = [e for e in events if e.get("kind") == kind]
            steps = [e for e in events if e["op"] == begin["op"]]
            assert [e["k"] for e in steps] == ["op.begin", "step.done", "op.commit"], steps
            expect_equal(steps[1]["observed"], begin["observed"], case=args.output.name)
            if kind == "trash":
                fixture_check(steps[1]["created"].endswith("/Trash/files/file2.txt"))
                expect_equal(len(steps[1]["trash_anchors"]), 3, case=args.output.name)
            else:
                expect_equal(steps[1]["created"], begin["target"], case=args.output.name)
    if trash_undo:
        fixture_check("PASS Delete and Ctrl+Z", 'in', result.stderr)
        expect_equal((home / "file2.txt").read_bytes(), b"second file", case=args.output.name)
        trash_root = Path(environment["XDG_DATA_HOME"]) / "Trash"
        fixture_check(not list((trash_root / "files").iterdir()) and not list((trash_root / "info").iterdir()))
    if restore_probe:
        expect_equal((home / "file2.txt").read_bytes(), b"second file", case=args.output.name)
        expect_equal((home / "file2 (restored).txt").read_bytes(), b"recovered bytes", case=args.output.name)
        fixture_check(not list((trash / "files").iterdir()) and not list((trash / "info").iterdir()))
        print("PASS: occupied original preserved and alternative restored after explicit action")
    removed = -1 if restore_probe else 2 if trash_probe and not trash_undo else 1 if move_probe or os.environ.get("HICS_FM_SMOKE_FILTER_RETAIN") == "1" else 0
    if os.environ.get("HICS_FM_SMOKE_FILTER_RETAIN") == "1":
        fixture_check(not (home / "file2.txt").exists(), invariant="the owned hidden-deletion fixture must be removed")
        fixture_check((home / "file10.txt").is_file() and (home / folder_name).is_dir())
    if undo_move:
        original = home / "file2.txt"
        moved = home / folder_name / "file2.txt"
        records = [json.loads(line) for line in (private / "state/hics-fm/undo.jsonl").read_text().splitlines()]
        commits = [event["op"] for event in records if event["k"] == "op.commit"]
        expect_equal(len(records[0]["move_parents"]), 2, case=args.output.name)
        if undo_move == "conflict":
            fixture_check(original.read_bytes() == b"foreign" and moved.read_bytes() == b"second file")
            fixture_check(moved.stat().st_ino == original_move_inode and len(commits) == 1)
        else:
            fixture_check(original.read_bytes() == b"second file" and not moved.exists())
            fixture_check(original.stat().st_ino == original_move_inode and len(set(commits)) == 2)
        removed = 0
        print("PASS move inverse, object identity and journal", undo_move)
    elif move_probe:
        expected_links = "2" if hardlink_move else os.environ.get("HICS_FM_TEST_MOVE_EXPECT_LINKS", "").strip()
        if expected_links:
            # The whole directory left the home: it must not be there any more.
            fixture_check(not (home / folder_name).exists(), invariant="the moved directory must leave the home")
        else:
            moved = sorted(p.name for p in (home / folder_name).iterdir())
            assert moved, f"the moved object must exist in the destination, found {moved}"
        if expected_links:
            # REQ-OPS-042: a hardlink group reaches the destination as one object.
            moved_tree = home / "destination" / folder_name
            first = moved_tree / "original.txt"
            second = moved_tree / "sub" / "alias.txt"
            if hardlink_move:
                fixture_check(os.path.samestat(first.stat(), original) and first.read_bytes() == b"shared body")
            assert os.path.samestat(first.stat(), second.stat()), (
                f"the two names must share one inode, got {first.stat().st_ino} and {second.stat().st_ino}"
            )
            assert first.stat().st_nlink == int(expected_links), (
                f"expected {expected_links} links, got {first.stat().st_nlink}"
            )
        if not expected_links:
            # The file-move fixture moves one of the two files out of the home.
            fixture_check(not (home / "file10.txt").exists() or not (home / "file2.txt").exists(), invariant="one file must have left")
    # The trash probe must leave the freedesktop trash exactly as the flow describes:
    # one file inside Trash/files with a matching .trashinfo, and nothing else removed.
    if trash_probe and not trash_undo:
        state = home / "state"
        trash_root = Path(environment.get("XDG_DATA_HOME", str(private / "data"))) / "Trash"
        files = sorted(p.name for p in (trash_root / "files").iterdir()) if (trash_root / "files").is_dir() else []
        infos = sorted(p.name for p in (trash_root / "info").iterdir()) if (trash_root / "info").is_dir() else []
        purge = os.environ.get("HICS_FM_TEST_PURGE") == "1"
        if purge:
            assert not files and not infos, (files, infos)
        else:
            expect_equal((trash_root / "files/file2.txt").read_bytes(), b"second file", case=args.output.name)
            assert files == ["file2.txt"], f"trash content must be the trashed file, got {files}"
            assert infos == ["file2.txt.trashinfo"], f"trashinfo must keep the object name, got {infos}"
            body = (trash_root / "info" / "file2.txt.trashinfo").read_text()
            assert body.startswith("[Trash Info]\n"), body
            assert f"Path={home}/file2.txt" in body, body
        fixture_check(not (home / "file2.txt").exists(), invariant="trashed file must no longer be in the fixture home")
        fixture_check(not (home / "file10.txt").exists(), invariant="permanently deleted file must be gone")
        journal = private / "state/hics-fm/undo.jsonl"
        events = [json.loads(line) for line in journal.read_bytes().splitlines()]
        deletes = [e for e in events if e.get("kind") == "delete_permanent"]
        assert len(deletes) == (2 if purge else 1), deletes
        if purge:
            cleared = deletes[1]
            fixture_check(cleared["source"].endswith("/Trash/files/file2.txt"))
            cleared_steps = [e for e in events if e["op"] == cleared["op"]]
            expect_equal([e["k"] for e in cleared_steps], ["op.begin", "step.done", "op.commit"], case=args.output.name)
            fixture_check(cleared_steps[1].get("created"), 'is', None)
            print("PASS: confirmed purge removed the pair with a separate irreversible record")
        begin = deletes[0]
        fixture_check(begin["source"] == begin["target"] and begin["source"].endswith("/file10.txt"))
        fixture_check(begin["observed"] and "move_parents" not in begin)
        sequence = [e for e in events if e["op"] == begin["op"]]
        assert [e["k"] for e in sequence] == ["op.begin", "step.done", "op.commit"], sequence
        fixture_check(sequence[1].get("created") is None and sequence[1].get("observed") is None)
        if args.shared_delete:
            expect_equal(survivor.read_bytes(), original_data, case=args.shared_delete)
            expect_equal(survivor.stat().st_nlink, 1, case=args.shared_delete)
            expect_equal(sequence[-1]["bytes"], 0, case="no credited reclaimed bytes")
            print("PASS retained shared file after deletion", args.shared_delete)
        print("PASS: confirmed permanent deletion recorded without inverse authority")
        fixture_check((home / folder_name).is_dir(), invariant="the folder must be untouched")
    if environment.get("HICS_FM_SMOKE_COLUMNS") == "1":
        expect_equal((home / folder_name / "nested/leaf.txt").read_text(), "column leaf", case=args.output.name)
        journal = private / "state/hics-fm/undo.jsonl"
        fixture_check(not journal.exists() or not journal.read_bytes(), invariant="navigation/selection/cancel created mutation records")
        expect_equal(Path(str(output) + ".columns.png").read_bytes()[:8], b"\x89PNG\r\n\x1a\n", case=args.output.name)
        print("PASS: real Miller column navigation, active-source copy dialog/cancel, cached return and selection-preserving view switch")
    if mime_probe:
        # Independent oracle: the fixture really is an extensionless PNG on disk, so the
        # row type the application printed cannot have come from a name suffix.
        fixture = home / "hdr"
        fixture_check(fixture.name.find(".") < 0, invariant="MIME fixture name must have no extension")
        fixture_check(fixture.read_bytes()[:8] == b"\x89PNG\r\n\x1a\n", invariant="MIME fixture is not a PNG")
        if shutil.which("gio") is None:
            raise SystemExit("gio is required for the independent rare-MIME oracle")
        rare = subprocess.run(
            ["gio", "info", "-a", "standard::content-type", str(home / "rare.wwf")],
            capture_output=True, text=True, timeout=10,
        )
        fixture_check(
            rare.returncode == 0 and "application/x-wwf" in rare.stdout,
            invariant="independent gio MIME oracle did not report application/x-wwf: " + rare.stdout,
        )
        frame = Path(str(output) + ".mime.png")
        fixture_check(frame.read_bytes()[:8] == b"\x89PNG\r\n\x1a\n", invariant="MIME probe did not save its frame")
        print(f"PASS: extensionless PNG shows content MIME image/png in the Type column; frame {frame}")
    if acl_default_probe:
        listing = subprocess.run(["getfacl", "-d", "-p", str(home / folder_name)],
            stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        if listing.returncode:
            raise SystemExit(f"getfacl -d could not verify the default ACL: {listing.stderr.strip()}")
        if "user:nobody:rw-" not in listing.stdout or "mask::rw-" not in listing.stdout:
            raise SystemExit("ACL default apply did not produce user:nobody:rw- and mask::rw-\n" + listing.stdout)
        print("PASS: default ACL editor applied user:nobody:rw- and mask::rw- on the folder")
    if detect_type_probe:
        ns = mime_progress.verify(output, result.stderr)
        print(f"PASS UX-003 MIME progress_ns={ns} cancel stale-rejected sibling-crc32c retry-png")
        print("PASS: properties Detect type used content magic for extensionless hdr")
    if capability_probe:
        raw = os.getxattr(home / "file2.txt", "security.capability")
        magic = int.from_bytes(raw[:4], "little")
        root = int.from_bytes(raw[20:24], "little") if len(raw) == 24 else None
        oracle = subprocess.run(["getcap", str(home / "file2.txt")],
            stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        if (((magic >> 24) & 0xFF) != 3 or root != capability_root
                or oracle.returncode
                or "cap_setuid,cap_net_bind_service=ep" not in oracle.stdout):
            raise SystemExit("real V3 capability fixture changed after the GUI run")
        print("PASS: real V3 capability displayed; getcap and V3 root id confirmed")
    if acl_edit_probe:
        listing = subprocess.run(["getfacl", "-p", str(home / "file2.txt")],
            stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        if listing.returncode:
            raise SystemExit(f"getfacl could not verify the edited ACL: {listing.stderr.strip()}")
        if ("user:nobody:rw-" not in listing.stdout or "user:12345:---" not in listing.stdout
                or "mask::rw-" not in listing.stdout or "group:23456:" in listing.stdout):
            raise SystemExit("ACL editor apply did not produce user:nobody:rw-, user:12345:--- and mask::rw-, or removed group 23456\n" + listing.stdout)
        journal = private / "state/hics-fm/undo.jsonl"
        rows = [json.loads(row) for row in journal.read_text().splitlines()] if journal.exists() else []
        if not any('"kind":"acl"' in json.dumps(row, separators=(",", ":")) or row.get("kind") == "acl" for row in rows):
            raise SystemExit("ACL editor did not record an acl mutation in the operation journal")
        print("PASS: ACL editor opened, keyboard-toggled, cancel left disk unchanged, apply produced user:nobody:rw- and mask::rw- (journal has acl)")
    print(f"PASS: actual QML root, {int(environment['HICS_FM_EXPECTED_ROWS']) + int(refresh_probe) - removed} directory rows, frame saved to {output}")
    if link_other or link_directory:
        fixture_check(os.environ.get("HICS_FM_SMOKE_HARDLINK") == "1")
        expect_equal(list((Path(other) if link_other else home / "folder").iterdir()), [], case=args.output.name)
        print("PASS: explicit hard link disabled after scan, no publication")
    elif os.environ.get("HICS_FM_SMOKE_HARDLINK") == "1":
        original = home / "file2.txt"
        alias = home / "folder/file2.txt"
        fixture_check(not alias.is_symlink() and alias.samefile(original), invariant="explicit hard link must share the source inode")
        expect_equal(alias.read_bytes(), b"second file", case=args.output.name)
        expect_equal(original.stat().st_nlink, 2, case=args.output.name)
        print("PASS: explicit hard link created via Copy dialog and verified on disk")
    if copy_guard_probe:
        expect_equal((home / "file2.txt").read_bytes(), b"second file", case=args.output.name)
        fixture_check(not (home / "copy-guard-original.saved").exists())
        expect_equal(list((home / "folder").iterdir()), [], case=args.output.name)
        journal = private / "state/hics-fm/undo.jsonl"
        fixture_check(not journal.exists() or journal.read_bytes() == b"", invariant="stale source copy wrote mutation records")
        print("PASS: frozen selection identity rejects replacement with main watcher stopped; no target/mutation records and both objects preserved")
    if guard_probe:
        expect_equal((home / "file2.txt").read_bytes(), b"second file", case=args.output.name)
        fixture_check(not (home / "guard-original.saved").exists() and not (home / "guard-denied.txt").exists())
        journal = private / "state/hics-fm/undo.jsonl"
        fixture_check(not journal.exists() or journal.read_bytes() == b"", invariant="stale selection wrote journal mutation records")
        print("PASS: stale captured rename source refused with watcher stopped; draft/focus/data preserved and no mutation records")
    if raw_rename:
        original = os.fsencode(home) + b"/raw-\xff.txt"
        renamed = os.fsencode(home) + b"/new-\xff.txt"
        fixture_check(not os.path.lexists(original))
        with open(renamed, "rb") as source:
            expect_equal(source.read(), b"raw rename contents", case=args.output.name)
        expect_equal((home / "line\nbreak.txt").read_bytes(), b"newline name", case=args.output.name)
        events = [json.loads(line) for line in (private / "state/hics-fm/undo.jsonl").read_text().splitlines()]
        fixture_check(len(events) == 3 and events[0]["source"].endswith("/raw-%FF.txt") and events[0]["target"].endswith("/new-%FF.txt"))
        print("PASS: no-op/invalid escape/bidi refusal without journal mutations; actual raw-byte rename and hex properties")
    if space_warning:
        expect_equal((home / "file2.txt").stat().st_size, space_source_size, case=args.output.name)
        with (home / "file2.txt").open("rb") as source:
            expect_equal(source.read(11), b"second file", case=args.output.name)
        fixture_check(not list((home / "folder").iterdir()))
        journal = private / "state/hics-fm/undo.jsonl"
        fixture_check(not journal.exists() or journal.read_bytes() == b"", invariant="space confirmation started a mutation")
        print("PASS: actual sparse-file space warning, cancellation without mutation/source changes")
    for flag in ("HICS_FM_SMOKE_SELECTION", "HICS_FM_SMOKE_INPUT", "HICS_FM_SMOKE_NAV", "HICS_FM_SMOKE_PROPERTIES", "HICS_FM_SMOKE_ACL", "HICS_FM_SMOKE_ACL_EDIT", "HICS_FM_SMOKE_ACL_DEFAULT", "HICS_FM_SMOKE_CAPABILITY", "HICS_FM_SMOKE_DETECT_TYPE", "HICS_FM_SMOKE_COPY_OWNER", "HICS_FM_SMOKE_VIEWS", "HICS_FM_SMOKE_HIDDEN", "HICS_FM_SMOKE_SORT", "HICS_FM_SMOKE_ACTIVATE", "HICS_FM_SMOKE_TYPEAHEAD", "HICS_FM_SMOKE_FOCUS", "HICS_FM_SMOKE_MKDIR", "HICS_FM_SMOKE_RENAME", "HICS_FM_SMOKE_JOURNAL_FAILURE", "HICS_FM_SMOKE_FILE_CLIPBOARD", "HICS_FM_SMOKE_CLIPBOARD_READER", "HICS_FM_SMOKE_COPY_JOB", "HICS_FM_SMOKE_SPACE_WARNING", "HICS_FM_SMOKE_COPY_RENAME", "HICS_FM_SMOKE_RAW_DESTINATION", "HICS_FM_SMOKE_RAW_RENAME", "HICS_FM_SMOKE_REFRESH", "HICS_FM_SMOKE_REFRESH_GRID", "HICS_FM_SMOKE_BAND", "HICS_FM_SMOKE_PERMISSIONS", "HICS_FM_SMOKE_A11Y"):
        if environment.get(flag) == "1":
            print(f"PASS: {flag}")
    if os.environ.get("HICS_FM_TEST_ARCHIVE_FOLDER") == "1":
        fixture_check("PASS archive folder navigation and read-only state" in result.stderr)
        fixture_check("PASS archive write shortcuts blocked with readable selection" in result.stderr)
        expect_equal((home / "sample.tar").read_bytes(), archive_original, case="archive unchanged")
        expect_equal((home / "file2.txt").read_bytes(), b"second file", case="paste source unchanged")
    if result.stderr.strip():
        print(result.stderr.strip())
