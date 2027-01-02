"""Probe the same unprivileged binary and descriptor-only protocol used by the GUI."""
import errno
import os
import socket
import stat
from pathlib import Path
import struct
import subprocess
import sys
import tempfile


def stat_fields(data):
    # stat_wire encodes each optional integer with a one-byte presence tag.
    pos = 9
    fields = []
    for fmt in ("<I", "<I", "<I", "<I", "<Q", "<Q"):
        tag, = struct.unpack_from("B", data, pos)
        pos += 1
        if tag not in (0, 1):
            raise SystemExit(f"mounted-stat invalid field tag {tag}")
        fields.append(struct.unpack_from(fmt, data, pos)[0] if tag else None)
        pos += tag * struct.calcsize(fmt)
    return fields


def check_pinned_stat(app, fd, original):
    for mode, length in ((0, 512), (2, 512), (1, 512), (0, 511)):
        result = subprocess.run(
            [app, "--hics-mounted-list-stat", str(os.getpid()), str(mode), str(length)],
            env={}, cwd="/", stdin=fd, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
            timeout=10, check=False,
        )
        if mode == 1 or length != 512:
            if result.returncode != 1 or result.stdout:
                raise SystemExit("directory stat accepted invalid flags or size")
            continue
        data = result.stdout
        if result.returncode != 47 or data[:4] != bytes(4) or data[8:9] != bytes([1]):
            raise SystemExit(f"bad directory stat reply: {result.returncode} {data[:10]!r}")
        permissions, _, _, _, inode, size = stat_fields(data)
        if (permissions, inode, size) != (original.st_mode, original.st_ino, original.st_size):
            raise SystemExit("directory stat followed a replacement")


def identity(path):
    st = os.lstat(path)
    return struct.pack("<BIIQBB", 1, os.major(st.st_dev), os.minor(st.st_dev),
                       st.st_ino, 0, 0)


def check_directory_metadata(app, work):
    src = os.fsencode(work) + b"/meta-source-\xff"
    os.mkdir(src, 0o750)
    key = "system.posix_acl_default"
    acl = struct.pack("<I", 2) + b"".join(struct.pack("<HHI", tag, perm, 0xffffffff)
                                          for tag, perm in [(1, 7), (4, 5), (32, 0)])
    os.setxattr(src, key, acl)
    os.setxattr(src, "user.hics-test", b"before")
    for case in ("malformed", "deny", "changed", "swap", "commit"):
        dst = os.fsencode(work) + b"/meta-" + case.encode()
        os.mkdir(dst, 0o700)
        policy = identity(src)[1:] + identity(dst)[1:]
        seconds, nanos = divmod(os.stat(src).st_ctime_ns, 10**9)
        policy += struct.pack("<BqIBqIBqIBI", 1, seconds, nanos, 1, 123, 456, 1, 234, 567, 1, 0o750)
        policy += bytes([1, 1, 0, 1])
        sender, child = socket.socketpair(socket.AF_UNIX, socket.SOCK_DGRAM)
        with sender, child:
            sender.settimeout(4)
            for packet in (src, dst, policy[:-1] if case == "malformed" else policy):
                sender.send(packet)
            args = [app, "--hics-mounted-directory-metadata", str(os.getpid()), "0", "64"]
            with subprocess.Popen(args, env={}, cwd="/", stdin=child,
                                  stdout=subprocess.PIPE, stderr=subprocess.PIPE) as proc:
                try:
                    if case != "malformed":
                        if sender.recv(32) != b"ready" or os.listxattr(dst):
                            raise SystemExit(f"premature directory metadata {case}")
                        if case == "changed":
                            os.setxattr(src, "user.hics-test", b"after")
                        if case == "swap":
                            os.rename(dst, dst + b".old")
                            os.mkdir(dst, 0o700)
                        sender.send(b"mode" if case == "deny" else b"meta")
                    reply, _ = proc.communicate(timeout=4)
                finally:
                    if proc.poll() is None:
                        proc.kill()
        if case in ("deny", "malformed"):
            if reply or proc.returncode == 47:
                raise SystemExit(f"accepted invalid directory policy {case}")
        elif case == "commit":
            st = os.stat(dst)
            if (proc.returncode != 47 or not reply.startswith(bytes(5) + identity(dst)[1:17])
                    or not reply.endswith(bytes(6)) or st.st_mode & 0o777 != 0o750
                    or st.st_atime_ns != 123000000456 or st.st_mtime_ns != 234000000567
                    or os.getxattr(dst, key) != acl or os.getxattr(dst, "user.hics-test") != b"after"):
                raise SystemExit(f"directory receipt or disk mismatch {reply!r}")
            continue
        elif reply != bytes(4) + bytes([1 if case == "changed" else 2]) or proc.returncode != 47:
            raise SystemExit(f"invalid metadata rejection {case} {reply!r}")
        for path in ([dst, dst + b".old"] if case == "swap" else [dst]):
            if os.stat(path).st_mode & 0o777 != 0o700 or os.listxattr(path):
                raise SystemExit(f"directory metadata escaped authorization {case}")
    print("PASS directory metadata: token, stale source, swap, default ACL, xattr, mode and times")


def check_access(app, work):
    def acl(rows):
        return struct.pack("<I", 2) + b"".join(struct.pack("<HHI", *row) for row in rows)

    undefined = 0xffffffff
    basic = acl([(1, 6, undefined), (4, 0, undefined), (32, 0, undefined)])
    extended = acl([(1, 6, undefined), (2, 4, 424242), (4, 0, undefined),
                    (16, 4, undefined), (32, 0, undefined)])
    for op, token in (("chmod", b"mode"), ("acl", b"acl")):
        args = [app, "--hics-mounted-" + op, str(os.getpid()), "0", "8260"]
        for case in ("wrong", "swap", "stale", "commit", "default", "remove"):
            directory = case in ("default", "remove")
            if directory and op != "acl":
                continue
            path = Path(work) / (op + "-" + case)
            if directory:
                path.mkdir()
            else:
                path.touch()
                path.chmod(0o600)
            attr = "system.posix_acl_" + ("default" if directory else "access")
            if case == "remove":
                os.setxattr(path, attr, extended)
            if op == "chmod":
                packets = [struct.pack("<IB", 0o640, 0) + identity(path) + struct.pack("<BI", 1, 0o600)]
                expected = struct.pack("<II", 0o640, 0o640) + bytes(1)
            else:
                previous = extended if case == "remove" else bytes(1) if directory else basic
                expected = bytes(1) if case == "remove" else extended
                packets = [identity(path)[1:] + bytes([directory]), previous, expected]
            sender, child = socket.socketpair(socket.AF_UNIX, socket.SOCK_DGRAM)
            with sender, child:
                sender.settimeout(4)
                sender.send(os.fsencode(path))
                for packet in packets:
                    sender.send(packet)
                with subprocess.Popen(args, env={}, cwd="/", stdin=child,
                                      stdout=subprocess.PIPE, stderr=subprocess.PIPE) as proc:
                    try:
                        if sender.recv(32) != b"ready":
                            raise SystemExit(f"{op} {case} missing ready")
                        if not directory and path.stat().st_mode & 0o777 != 0o600:
                            raise SystemExit(f"{op} changed before authorization")
                        if case == "swap":
                            old = path.rename(path.with_suffix(".old"))
                            path.touch(mode=0o600)
                        if case == "stale":
                            path.chmod(0o604)
                        sender.send(b"no" if case == "wrong" else token)
                        reply, _ = proc.communicate(timeout=4)
                    finally:
                        if proc.poll() is None:
                            proc.kill()
            if case == "wrong":
                if reply or proc.returncode == 47:
                    raise SystemExit(f"{op} accepted wrong token")
            elif proc.returncode != 47 or reply != (bytes(4) + b"\1" if case in ("swap", "stale")
                                                   else bytes(5) + expected):
                raise SystemExit(f"{op} {case} invalid reply {reply!r} rc={proc.returncode}")
            if case == "swap" and old.stat().st_mode & 0o777 != 0o600:
                raise SystemExit(f"{op} changed displaced object")
            mode = {"commit": 0o640, "stale": 0o604}.get(case, 0o600)
            if not directory and path.stat().st_mode & 0o777 != mode:
                raise SystemExit(f"{op} {case} incorrect disk permissions")
            actual = os.getxattr(path, attr) if attr in os.listxattr(path) else None
            if actual != (extended if op == "acl" and case in ("commit", "default") else None):
                raise SystemExit(f"{op} {case} incorrect on-disk ACL")
    print("PASS mounted access: chmod, access and default ACL, removal, stale mode, swap and token")


def check_links(app, work):
    for operation, token, wrong in (("hardlink", b"hard", b"soft"), ("symlink", b"soft", b"hard")):
        folder = Path(work) / operation
        folder.mkdir()
        src = os.fsencode(folder) + b"/source-\xfe"
        literal = b"dangling-\xff"
        soft = operation == "symlink"
        if soft:
            os.symlink(literal, src)
        else:
            with open(src, "xb") as stream:
                stream.write(b"content")
        args = [app, "--hics-mounted-" + operation, str(os.getpid()), "0", "64"]
        for case in ("bad", "token", "parent", "commit"):
            parent = folder / case
            parent.mkdir()
            dst = os.fsencode(parent) + b"/link-\xff"
            policy = identity(src)[1:] + identity(parent)[1:]
            if soft:
                # No ctime guard. Explicit independent atime and mtime, strict fsync.
                policy += bytes(1) + struct.pack("<BqIBqI", 1, 123, 456, 1, 234, 567)
                policy += bytes([0, 0, 1])
            sender, child = socket.socketpair(socket.AF_UNIX, socket.SOCK_DGRAM)
            with sender, child:
                sender.settimeout(4)
                sender.send(src)
                sender.send(dst)
                sender.send(policy[:-1] if case == "bad" else policy)
                with subprocess.Popen(args, env={}, cwd="/", stdin=child,
                                      stdout=subprocess.PIPE, stderr=subprocess.PIPE) as proc:
                    try:
                        if case != "bad":
                            if sender.recv(32) != b"ready" or os.path.lexists(dst):
                                raise SystemExit(f"{operation} premature publication")
                            if case == "parent":
                                parent.rename(folder / "old")
                                parent.mkdir()
                            sender.send(wrong if case == "token" else token)
                        reply, _ = proc.communicate(timeout=4)
                    finally:
                        if proc.poll() is None:
                            proc.kill()
                if case != "commit":
                    expected = (47, bytes(4) + bytes([2])) if case == "parent" else (1, b"")
                    if (proc.returncode, reply) != expected or os.path.lexists(dst) or (
                            case == "parent" and list((folder / "old").iterdir())):
                        raise SystemExit(f"{operation} {case} {proc.returncode} {reply!r}")
                    continue
                actual = os.lstat(dst)
                if proc.returncode != 47 or not reply.startswith(bytes(5) + identity(dst)[1:17]):
                    raise SystemExit(f"{operation} wrong receipt {reply!r}")
                if soft:
                    if (actual.st_atime_ns != 123000000456 or actual.st_mtime_ns != 234000000567 or
                            os.readlink(dst) != literal or actual.st_ino == os.lstat(src).st_ino or
                            not reply.endswith(struct.pack("<Q", len(literal)) + bytes(6))):
                        raise SystemExit("literal link metadata mismatch")
                elif actual.st_ino != os.lstat(src).st_ino or actual.st_nlink != 2:
                    raise SystemExit("hard link identity mismatch")
    print("PASS mounted links: raw bytes, timestamps, receipts, token and parent replacement")


def check_directory_checks(app, work):
    raw = os.fsencode(work) + b"/checked-\xff"
    os.mkdir(raw)
    expected = identity(raw)
    ancestor = identity(work)[1:17]
    sync, tree = "sync-directory", "check-tree"
    for operation, count, packet, reply in (
            (sync, 0, None, bytes(5)), (sync, 1, None, None),
            (tree, 0, None, None), (tree, 1_000_001, None, None),
            (tree, 1, ancestor[:-1], None), (tree, 1, ancestor + b"!", None),
            (tree, 1, ancestor, bytes(4) + bytes([3])),
            (tree, 1, bytes(16), bytes(5))):
        args = [app, "--hics-mounted-" + operation, str(os.getpid()), str(count), "64"]
        sender, child = socket.socketpair(socket.AF_UNIX, socket.SOCK_DGRAM)
        with sender, child:
            sender.send(raw)
            sender.send(expected)
            if packet is not None:
                sender.send(packet)
            result = subprocess.run(args, env={}, cwd="/", stdin=child, timeout=4,
                                    stdout=subprocess.PIPE, stderr=subprocess.PIPE)
            if (result.returncode, result.stdout) != ((1, b"") if reply is None else (47, reply)):
                raise SystemExit(f"{operation} {count} {result.returncode} {result.stdout!r}")
    print("PASS mounted directory checks: raw path, ancestry, budgets and packet sizes")


def check_removal(app, work):
    root = Path(work) / "removal"
    root.mkdir()
    referent = root / "keep"
    referent.write_bytes(b"untouched")
    for op, token, wrong in (("unlink", b"del", b"rmdir"), ("rmdir", b"rmdir", b"del")):
        args = [app, "--hics-mounted-" + op, str(os.getpid()), "0", "64"]
        name = os.fsencode(root) + b"/victim-\xff"
        if op == "unlink":
            os.symlink(b"keep", name)
        else:
            os.mkdir(name)
        original = identity(name)
        for case in ("missing", "parent", "wrong", "trailing", "commit"):
            sender, child = socket.socketpair(socket.AF_UNIX, socket.SOCK_DGRAM)
            with sender, child:
                sender.settimeout(4)
                sender.send(name)
                sender.send(bytes(1) if case == "missing" else original)
                sender.send(identity(work) if case == "parent" else bytes(1))
                with subprocess.Popen(args, env={}, cwd="/", stdin=child,
                                      stdout=subprocess.PIPE, stderr=subprocess.PIPE) as proc:
                    try:
                        if case not in ("missing", "parent"):
                            if sender.recv(32) != b"ready" or identity(name) != original:
                                raise SystemExit(f"{op} premature mutation")
                            sender.send({"wrong": wrong, "trailing": token + b"!"}.get(case, token))
                        reply, _ = proc.communicate(timeout=4)
                    finally:
                        if proc.poll() is None:
                            proc.kill()
                    expected = {"parent": (47, bytes(4) + bytes([1])),
                                "commit": (47, bytes(5))}.get(case, (1, b""))
                    if (proc.returncode, reply) != expected:
                        raise SystemExit(f"{op} {case} status={proc.returncode} receipt={reply!r}")
            if case == "commit":
                if os.path.lexists(name):
                    raise SystemExit(f"{op} victim still present")
            elif identity(name) != original:
                raise SystemExit(f"{op} lost victim")
            if referent.read_bytes() != b"untouched":
                raise SystemExit(f"{op} followed link")
    print("PASS mounted removal: raw symlink, parent guard, mandatory identity, wrong tokens")


def check_rename(app, work):
    args = [app, "--hics-mounted-rename", str(os.getpid()), "0", "64"]
    for case in ("source", "target", "invalid", "race", "commit"):
        root = Path(work) / ("rename-" + case)
        left, right = root / "left", root / "right"
        left.mkdir(parents=True)
        right.mkdir()
        src, dst = os.fsencode(left) + b"/a-\xff", os.fsencode(right) + b"/b-\xfe"
        os.symlink(b"absent", src)
        sender, child = socket.socketpair(socket.AF_UNIX, socket.SOCK_DGRAM)
        with sender, child:
            sender.settimeout(4)
            for packet in (src, dst, identity(src),
                           identity(root if case == "source" else left),
                           identity(root if case == "target" else right)):
                sender.send(packet)
            with subprocess.Popen(args, env={}, cwd="/", stdin=child,
                                  stdout=subprocess.PIPE, stderr=subprocess.PIPE) as proc:
                try:
                    if case not in ("source", "target"):
                        if sender.recv(32) != b"ready" or os.path.lexists(dst):
                            raise SystemExit("rename admission failed")
                        if case == "commit":
                            left.rename(root / "old-left")
                            right.rename(root / "old-right")
                            left.mkdir()
                            right.mkdir()
                            os.symlink(b"new", src)
                        elif case == "race":
                            os.symlink(b"competitor", dst)
                        sender.send(b"move!" if case == "invalid" else b"move")
                    reply, _ = proc.communicate(timeout=4)
                finally:
                    if proc.poll() is None:
                        proc.kill()
                if case == "invalid":
                    if proc.returncode != 1 or reply:
                        raise SystemExit(f"invalid rename token status={proc.returncode} receipt={reply!r}")
                else:
                    expected = {"commit": bytes(1), "source": bytes([1]), "target": bytes([2]),
                                "race": bytes([9, 1]) + struct.pack("<i", errno.EEXIST)}
                    if proc.returncode != 47 or reply != bytes(4) + expected[case]:
                        raise SystemExit(f"rename {case} receipt {reply!r}")
            if case == "commit":
                if (os.readlink(src) != b"new" or os.path.lexists(dst) or
                        os.path.lexists(os.fsencode(root / "old-left") + b"/a-\xff") or
                        os.readlink(os.fsencode(root / "old-right") + b"/b-\xfe") != b"absent"):
                    raise SystemExit("rename lost pinned parent")
            elif os.readlink(src) != b"absent" or (os.readlink(dst) != b"competitor"
                    if case == "race" else os.path.lexists(dst)):
                raise SystemExit("refused rename modified names")
    print("PASS mounted rename: raw link, pinned parents, both guards, wrong token, target race")


def check_creation(app, work, file):
    # Test the packaged dispatch independently of the Rust client.
    operation = "create-file" if file else "mkdir"
    token, wrong = (b"file", b"mkdir") if file else (b"mkdir", b"file")
    directory = Path(work) / operation
    pinned = directory.with_name(operation + "-pinned")
    directory.mkdir()
    target = os.fsencode(directory) + b"/raw-\xff"
    parent_id = identity(directory)
    args = [app, "--hics-mounted-" + operation, str(os.getpid()), "384" if file else "448", "64"]
    if file:
        sender, child = socket.socketpair(socket.AF_UNIX, socket.SOCK_DGRAM)
        with sender, child:
            sender.send(target)
            sender.send(bytes(1))
            refusal = subprocess.run(args, env={}, cwd="/", stdin=child, timeout=4,
                                     stdout=subprocess.PIPE, stderr=subprocess.PIPE)
            if refusal.returncode != 1 or refusal.stdout or os.path.lexists(target):
                raise SystemExit("create-file accepted missing parent identity")
    for permit in (wrong, token + b"!", token):
        sender, child = socket.socketpair(socket.AF_UNIX, socket.SOCK_DGRAM)
        with sender, child:
            sender.settimeout(4)
            sender.send(target)
            sender.send(parent_id if file else bytes(1))
            with subprocess.Popen(args, env={}, cwd="/", stdin=child,
                                  stdout=subprocess.PIPE, stderr=subprocess.PIPE) as proc:
                try:
                    if sender.recv(32) != b"ready" or os.path.lexists(target):
                        raise SystemExit(f"{operation} published before authorisation")
                    if permit == token:
                        directory.rename(pinned)
                        directory.mkdir()
                    sender.send(permit)
                    data, _ = proc.communicate(timeout=5)
                finally:
                    if proc.poll() is None:
                        proc.kill()
                        proc.wait()
                if os.path.lexists(target) or proc.returncode != 47:
                    raise SystemExit(f"{operation} escaped its original parent or worker failed")
                if permit == token:
                    original = os.fsencode(pinned) + b"/raw-\xff"
                    if file:
                        actual = os.lstat(original)
                        expected = struct.pack("<BIIQ", 1, os.major(actual.st_dev),
                                               os.minor(actual.st_dev), actual.st_ino)
                        if (not stat.S_ISREG(actual.st_mode) or actual.st_size or
                                not data.startswith(bytes(5) + expected)):
                            raise SystemExit("file type, size or worker identity mismatch")
                    elif data != bytes(6) or not os.path.isdir(original):
                        raise SystemExit("mkdir lost pinned directory or raw name")
                elif len(data) != 9 or data[:5] != bytes(4) + b"\x06":
                    raise SystemExit("invalid authorisation accepted")
    print(f"PASS mounted {operation}: raw name, pinned parent and invalid authorisation")


def check_entries(app, work):
    # Independent wire oracle. The directory is replaced before the worker starts.
    original = Path(work) / "rows"
    original.mkdir()
    raw = os.fsencode(original) + b"/\xff"
    with open(raw, "wb") as stream:
        stream.write(b"content")
    (original / "link").symlink_to("missing")
    expected = os.lstat(raw)
    fd = os.open(original, os.O_RDONLY | os.O_DIRECTORY)
    try:
        original.rename(original.with_name("relocated-rows"))
        original.mkdir()
        with open(raw, "wb") as stream:
            stream.write(b"wrong")
        packet = b"\x01\x01\0\xff\x01\x01\0x\x02\x04\0link"
        limit = 65536 + 63 * (512 + 7)

        def probe(payload, mode=3, handles=(fd,), length=limit, reject=False):
            sender, receiver = socket.socketpair(socket.AF_UNIX, socket.SOCK_DGRAM)
            with sender, receiver:
                sender.send(payload)
                if handles:
                    socket.send_fds(sender, [b"S"], handles)
                result = subprocess.run(
                    [app, "--hics-mounted-entries", str(os.getpid()), str(mode), str(length)],
                    env={}, cwd="/", stdin=receiver, stdout=subprocess.PIPE,
                    stderr=subprocess.PIPE, timeout=10, check=False)
            if reject:
                if result.returncode != 1 or result.stdout:
                    raise SystemExit("invalid metadata batch accepted")
                return
            data = result.stdout
            if result.returncode != 47 or data[:8] != bytes(4) + packet[:4]:
                raise SystemExit(f"bad metadata batch header {result.returncode} {data[:16]!r}")
            err, broken, size = struct.unpack_from("<iBH", data, 8)
            meta = data[15:15+size]
            if err or broken or not meta or meta[4] != 2:
                raise SystemExit("wrong regular metadata flags")
            fields = stat_fields(bytes(4) + meta)
            if fields[4:] != [expected.st_ino, expected.st_size]:
                raise SystemExit("metadata observed replacement")
            tail = packet[4:8] + struct.pack("<iBH", errno.ENOENT, 0, 0)
            tail += packet[8:] + struct.pack("<iBH", 0, 1, 0)
            if data[15+size:] != tail:
                raise SystemExit("missing file or dangling link displaced")
        probe(packet)
        probe(packet, mode=6)
        probe(packet, handles=(), reject=True)
        probe(packet, handles=(fd, fd), reject=True)
        probe(packet, mode=8, reject=True)
        probe(packet, length=limit-1, reject=True)
        for bad in (packet[:-1], b"\x01\x02\0..", b"\x01\x03\0a/b", b"\x02\x01\0x"*64):
            probe(bad, reject=True)
        with open(raw, "rb") as regular:
            probe(packet, handles=(regular.fileno(),), reject=True)
    finally:
        os.close(fd)
    print("PASS mounted entries: pinned raw names, missing row, dangling link, malformed batches")


def check_cache_recovery(app, work):
    for case in ("linked", "published", "replacement", "extra-link", "malformed"):
        root = Path(work) / ("cache-" + case)
        root.mkdir()
        target = root / "directorysizes"
        target.write_bytes(b"old")
        label = ".directorysizes." + ("invalid" if case == "malformed" else "0" * 32) + ".tmp"
        temporary = root / label
        temporary.write_bytes(b"new")
        temporary.chmod(0o600)
        sender, child = socket.socketpair(socket.AF_UNIX, socket.SOCK_DGRAM)
        with sender, child:
            sender.send(os.fsencode(label))
            for path in (root, temporary):
                fd = os.open(path, os.O_PATH | os.O_NOFOLLOW)
                try:
                    socket.send_fds(sender, [b"S"], [fd])
                finally:
                    os.close(fd)
            if case == "published":
                temporary.replace(target)
            elif case == "replacement":
                temporary.unlink()
                temporary.write_bytes(b"foreign")
                temporary.chmod(0o600)
            elif case == "extra-link":
                os.link(temporary, root / "other")
            result = subprocess.run(
                [app, "--hics-mounted-reclaim", str(os.getpid()), "0", "0"],
                stdin=child, capture_output=True, timeout=5, cwd="/", env={}, check=False)
        success = case in ("linked", "published")
        if result.returncode != (47 if success else 1):
            raise SystemExit(f"unexpected cache recovery result: {case}")
        if target.read_bytes() != (b"new" if case == "published" else b"old"):
            raise SystemExit(f"damaged published cache: {case}")
        if success:
            if list(root.iterdir()) != [target]:
                raise SystemExit(f"unexpected cache residue: {case}")
        elif temporary.read_bytes() != (b"foreign" if case == "replacement" else b"new"):
            raise SystemExit(f"damaged foreign cache: {case}")
        if case == "extra-link" and (root / "other").read_bytes() != b"new":
            raise SystemExit("lost hard link")
    print("PASS mounted cache recovery: linked, published, replacement, extra link, invalid label")


def check_reclaim(app, work):
    for case in ("label", "swapped", "missing-pin", "ok"):
        root = Path(work) / ("recover-" + case)
        folder = root / (".hics-copy-" + "a" * 32)
        folder.mkdir(mode=0o700, parents=True)
        data = folder / "data"
        data.write_bytes(b"original")
        sender, child = socket.socketpair(socket.AF_UNIX, socket.SOCK_DGRAM)
        with sender, child:
            sender.send(os.fsencode("unrelated" if case == "label" else folder.name))
            for path in (root, folder, data):
                if case == "missing-pin" and path == data:
                    break
                fd = os.open(path, os.O_PATH | os.O_NOFOLLOW)
                try:
                    socket.send_fds(sender, [b"S"], [fd])
                finally:
                    os.close(fd)
            if case == "swapped":
                data.rename(folder / "old")
                data.write_bytes(b"replacement")
            result = subprocess.run(
                [app, "--hics-mounted-reclaim", str(os.getpid()), "0", "0"],
                stdin=child, capture_output=True, timeout=5, cwd="/", env={}, check=False)
        if case == "ok":
            if result.returncode != 47 or list(root.iterdir()):
                raise SystemExit("stage was not reclaimed")
        elif result.returncode != 1 or data.read_bytes() != (
                b"replacement" if case == "swapped" else b"original"):
            raise SystemExit(f"unsafe stage recovery: {case}")
    print("PASS mounted reclaim: original only, label, swapped payload, incomplete record")


def check_transfer(app, work):
    src = os.fsencode(work) + b"/transfer-\xff"
    size = 16 * 1024 * 1024
    with open(src, "xb") as stream:
        stream.write(b"content")
        stream.truncate(size)
    os.chmod(src, 0o640)
    os.setxattr(src, "user.hics-test", b"proof")
    for case in ("invalid", "reject", "race", "commit"):
        dst = os.fsencode(work) + b"/copy-" + case.encode()
        sender, child = socket.socketpair(socket.AF_UNIX, socket.SOCK_DGRAM)
        reader, writer = socket.socketpair(socket.AF_UNIX, socket.SOCK_DGRAM)
        with sender, child, reader, writer:
            sender.settimeout(4)
            # No optional identities, no clone, require sparse, mode, xattrs and sync.
            packet = bytes([0, 0, 0, 1, 1, 0, 0, 1, 0, 0, 1, 0, 0])
            sender.send(src)
            sender.send(dst)
            sender.send(packet + b"!" if case == "invalid" else packet)
            socket.send_fds(sender, [b"S"], [writer.fileno()])
            socket.send_fds(sender, [b"S"], [reader.fileno()])
            with subprocess.Popen([app, "--hics-mounted-copy", str(os.getpid()), "0", "512"],
                                  stdin=child, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                                  cwd="/", env={}) as proc:
                try:
                    if case != "invalid":
                        for _ in range(64):
                            signal = sender.recv(40)
                            if os.path.lexists(dst) or signal[:1] not in (b"\1", b"\3", b"\4"):
                                raise SystemExit(f"premature or direct publication {case}")
                            if signal[0] == 4:
                                _, total, covered, measured, written, final = struct.unpack("<BQQBQB", signal[1:])
                                if (total, covered, measured, final) != (size, size, 1, 1) or not 7 <= written < size:
                                    raise SystemExit("lost sparse logical/data split")
                                if case == "race":
                                    with open(dst, "xb") as other:
                                        other.write(b"keep")
                                sender.send(b"\2" if case == "reject" else signal[:1])
                                break
                            sender.send(signal[:1])
                        else:
                            raise SystemExit("missing publication gate")
                    reply, _ = proc.communicate(timeout=4)
                finally:
                    if proc.poll() is None:
                        proc.kill()
        if case in ("invalid", "reject"):
            if os.path.lexists(dst) or reply.startswith(bytes(5)):
                raise SystemExit(f"accepted {case} publication")
        elif case == "race":
            if Path(os.fsdecode(dst)).read_bytes() != b"keep" or reply.startswith(bytes(5)):
                raise SystemExit("overwrote competitor")
        else:
            st = os.stat(dst)
            if (proc.returncode != 47 or not reply.startswith(bytes(5)) or st.st_size != size
                    or st.st_blocks * 512 >= size or st.st_mode & 0o777 != 0o640
                    or os.getxattr(dst, "user.hics-test") != b"proof"):
                raise SystemExit(f"wrong sparse receipt or metadata {reply!r}")
            with open(dst, "rb") as stream:
                if stream.read(8) != b"content\x00" or os.pread(stream.fileno(), 1, size-1) != bytes(1):
                    raise SystemExit("sparse bytes mismatch")
    print("PASS mounted copy: publication gate, collision, sparse progress, mode, xattr and bytes")


def check_activation(app, work):
    import fcntl

    folder = Path(work) / "activation"
    folder.mkdir()
    target = os.fsencode(folder) + b"/source-\xfe"
    alias = os.fsencode(folder) + b"/link"
    os.symlink(target, alias)
    with open(target, "xb") as stream:
        stream.write(b"#!/bin/sh\n")
    os.chmod(target, 0o700)

    def invoke(kind, name, expected, grant=None):
        sender, child = socket.socketpair(socket.AF_UNIX, socket.SOCK_DGRAM)
        with sender, child:
            if grant is None:
                sender.send(name)
            else:
                socket.send_fds(sender, [b"S"], [grant])
            proc = subprocess.run([app, "--hics-mounted-" + kind, str(os.getpid()), "0", "48"],
                                  stdin=child, capture_output=True, timeout=4, cwd="/", env={})
            if proc.returncode != 47 or not proc.stdout.startswith(bytes(4) + expected):
                raise SystemExit(f"activation {kind}: {proc.returncode} {proc.stdout!r}")
            sender.setblocking(False)
            if grant is not None or expected == bytes([3]):
                if proc.stdout != bytes(4) + expected:
                    raise SystemExit(f"unexpected {kind} reply")
                try:
                    sender.recv(1)
                except BlockingIOError:
                    return None
                raise SystemExit(f"unexpected descriptor from {kind}")
            tag, fds, flags, _ = socket.recv_fds(sender, 2, 2)
            if tag != b"S" or len(fds) != 1 or flags & (socket.MSG_TRUNC | socket.MSG_CTRUNC):
                for fd in fds:
                    os.close(fd)
                raise SystemExit(f"missing or extra descriptor from {kind}")
            return fds[0]

    for kind in ("chooser", "document"):
        invoke(kind, alias, bytes([3]))
        invoke(kind, os.fsencode(folder), bytes([3]))
    directory = invoke("activate", os.fsencode(folder), bytes(1))
    try:
        if not os.path.samestat(os.fstat(directory), folder.stat()):
            raise SystemExit("directory activation returned the wrong descriptor")
    finally:
        os.close(directory)
    owner = struct.pack("<I", os.getuid())
    original = os.stat(target)
    held = []
    try:
        held.append(invoke("activate", alias, bytes([1, 1, 1, 1]) + owner))
        held.append(invoke("chooser", target, bytes([1, 0, 1, 1]) + owner))
        held.append(invoke("document", target, bytes([2]) + identity(target)[1:17]))
        os.rename(target, target + b".moved")
        with open(target, "xb") as stream:
            stream.write(b"replacement")
        for fd in held:
            if not os.path.samestat(original, os.fstat(fd)):
                raise SystemExit("name substitution redirected activation")
        if not fcntl.fcntl(held[2], fcntl.F_GETFL) & os.O_PATH:
            raise SystemExit("document pin leaked I/O authority")
        if fcntl.fcntl(held[1], fcntl.F_GETFL) & os.O_ACCMODE != os.O_RDONLY:
            raise SystemExit("chooser grant is not read-only")
        if os.pread(held[1], 10, 0) != b"#!/bin/sh\n":
            raise SystemExit("chooser returned replacement bytes")
        invoke("grant-size", None, struct.pack("<Q", original.st_size), held[2])
    finally:
        for fd in held:
            os.close(fd)
    print("PASS mounted activation: chooser, symlink, executable, directory, pinned grant and size")


def check_open(app, work):
    path = Path(work) / os.fsdecode(b"open-\xff")
    raw = os.fsencode(path.absolute())
    parent = str(os.getpid())
    args = (parent, "0", "0")

    def request(packet, error=0, argv=args, extra=(), operation="--hics-mounted-open", folder=None, anchor=None):
        client, child = socket.socketpair(socket.AF_UNIX, socket.SOCK_DGRAM)
        with client, child:
            client.send(packet)
            if anchor is not None:
                socket.send_fds(client, [b"S"], [anchor])
            result = subprocess.run(
                [app, operation, *argv], env={}, cwd="/", stdin=child,
                stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=10,
                pass_fds=extra, check=False,
            )
            expected = (1, b"") if error is None else (47, struct.pack("<i", error))
            if (result.returncode, result.stdout) != expected:
                raise SystemExit(f"open {packet[-30:]!r} ({len(packet)} bytes) {argv}: "
                                 f"got {result.returncode}, {result.stdout!r}, expected {expected}")
            client.setblocking(False)
            # The helper has exited. No response may arrive after this check.
            if error == 0:
                tag, handles, flags, _ = socket.recv_fds(client, 2, 2)
                try:
                    if tag != b"S" or len(handles) != 1 or flags & (socket.MSG_TRUNC | socket.MSG_CTRUNC):
                        raise SystemExit("invalid mounted-open descriptor response")
                    fd = handles[0]
                    before = os.fstat(fd)
                    if folder is not None:
                        if not stat.S_ISDIR(before.st_mode) or not os.path.samestat(before, folder.stat()):
                            raise SystemExit("directory worker opened a different inode")
                        moved = folder.with_name("relocated")
                        folder.rename(moved)
                        folder.mkdir()
                        check_pinned_stat(app, fd, before)
                        if os.listdir(fd) != ["sentinel"]:
                            raise SystemExit("directory descriptor did not survive replacement")
                        folder.rmdir()
                        moved.rename(folder)
                    elif not stat.S_ISREG(before.st_mode) or not os.path.samestat(before, path.stat()):
                        raise SystemExit("mounted-open returned the wrong file")
                    else:
                        path.unlink()
                        path.write_bytes(b"replacement")
                        if os.read(fd, 100) != b"original":
                            raise SystemExit("mounted-open lost the original file after replacement")
                finally:
                    for fd in handles:
                        os.close(fd)
            try:
                client.recv(1)
            except BlockingIOError:
                return
            raise SystemExit("unexpected mounted-open response datagram")

    # Both boundary lengths name the same file before any packet truncation.
    for packet in (raw, raw.rjust(4095, b"/")):
        path.write_bytes(b"original")
        request(packet)
    link = path.with_name("link")
    link.symlink_to(path.name)
    request(os.fsencode(link.absolute()), errno.ELOOP)
    request(os.fsencode(path.parent.absolute()), errno.EISDIR)
    request(b"/", errno.EISDIR)
    request(raw + b"-missing", errno.ENOENT)
    for packet in (b"", b"relative", raw + b"\0suffix", raw.rjust(4096, b"/")):
        request(packet, None)
    for argv in (("0", "0", "0"), (parent, "1", "0"), (parent, "0", "1")):
        request(raw, None, argv)
    with path.open("rb") as source:
        request(raw, None, extra=(source.fileno(),))
        rejected = subprocess.run(
            [app, "--hics-mounted-open", *args], env={}, cwd="/", stdin=source,
            stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=10, check=False,
        )
        if rejected.returncode != 1 or rejected.stdout:
            raise SystemExit("mounted-open accepted a regular file as stdin")
    folder = Path(work) / os.fsdecode(b"folder-\xff")
    folder.mkdir()
    (folder / "sentinel").touch()
    alias = folder.with_name("alias")
    alias.symlink_to(folder.name)
    name = os.fsencode(folder.absolute())
    via_link = os.fsencode(alias.absolute())
    for op in ("--hics-mounted-list-open", "--hics-mounted-list-guarded"):
        request(name, operation=op, folder=folder)
        request(raw, errno.ENOTDIR, operation=op)
        request(name + b"-missing", errno.ENOENT, operation=op)
        request(b"relative", None, operation=op)
        request(name, None, argv=(parent, "1", "0"), operation=op)
        for suffix in (b"", b"///"):
            if op.endswith("guarded"):
                request(via_link + suffix, errno.ENOTDIR, operation=op)
            else:
                request(via_link + suffix, operation=op, folder=folder)
    root_op = "--hics-mounted-tree-root"
    request(via_link + b"///", errno.ENOTDIR, operation=root_op)
    sub = "--hics-mounted-tree-child"
    request(b".", None, operation=sub)
    base = Path(work) / "pinned-tree"
    base.mkdir()
    branch = base / os.fsdecode(b"branch-\xff")
    branch.mkdir()
    (branch / "sentinel").touch()
    (base / "redirect").symlink_to(branch.name)
    root_fd = os.open(base, os.O_DIRECTORY | os.O_PATH)
    try:
        moved = base.with_name("old-tree")
        base.rename(moved)
        base.mkdir()
        (base / branch.name).mkdir()
        request(os.fsencode(branch.name), operation=sub, folder=moved / branch.name, anchor=root_fd)
        request(b"redirect", errno.ELOOP, operation=sub, anchor=root_fd)
        for packet in (b"../outside", b"/etc", b"dir/../x", b".\x00", b"a"*4096):
            request(packet, None, operation=sub, anchor=root_fd)
    finally:
        os.close(root_fd)
    print("PASS mounted tree: pinned ancestor, raw name, missing descriptor, link and traversal")
    print("PASS mounted listing open: raw name, pinned cursor, symlink policy and packet refusal")
    print("PASS mounted open: pinned raw name, descriptor, packet limits, errno, invalid requests")


def check_stat(app, work):
    path = Path(work).absolute() / os.fsdecode(b"stat-\xff")
    path.write_bytes(b"stat target contents")
    raw = os.fsencode(path)
    link = path.with_name("stat-link")
    link.symlink_to(path.name)
    parent = os.getpid()

    def request(packet, mode=0, length=512, pid=parent, error=0, handles=(), extra=()):
        client, child = socket.socketpair(socket.AF_UNIX, socket.SOCK_DGRAM)
        with client, child:
            if handles:
                socket.send_fds(client, [packet], handles)
            else:
                client.send(packet)
            result = subprocess.run(
                [app, "--hics-mounted-stat", str(pid), str(mode), str(length)],
                env={}, cwd="/", stdin=child, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                timeout=10, pass_fds=extra, check=False,
            )
            client.setblocking(False)
            try:
                client.recv(1)
            except BlockingIOError:
                pass
            else:
                raise SystemExit("unexpected mounted-stat response datagram")
        status, data = result.returncode, result.stdout
        if error is None:
            valid = status == 1 and not data
        elif error:
            valid = status == 47 and data == struct.pack("<i", error)
        else:
            valid = status == 47 and data[:4] == bytes(4) and 8 <= len(data) <= 516
        if not valid:
            raise SystemExit(f"stat {packet[-30:]!r} mode={mode} length={length} pid={pid} "
                             f"expected errno={error}, got status={status} data={data[:32]!r}")
        if error == 0:
            mask, kind = struct.unpack_from("<IB", data, 4)
            # Linux STATX_TYPE | STATX_MODE | STATX_INO | STATX_SIZE
            if mask & 0x303 != 0x303:
                raise SystemExit(f"mounted-stat missing metadata in mask {mask:#x}")
            permissions, _, _, _, inode, size = stat_fields(data)
            expected = os.stat(packet) if mode & 1 else os.lstat(packet)
            expected_kind = 3 if stat.S_ISLNK(expected.st_mode) else 2
            actual = kind, permissions, inode, size
            reference = expected_kind, expected.st_mode, expected.st_ino, expected.st_size
            if actual != reference:
                raise SystemExit(f"mounted-stat mode={mode}: got {actual}, expected {reference}")

    for mode in range(4):
        request(raw, mode)
        request(os.fsencode(link), mode)
    request(raw.rjust(4095, b"/"))
    for packet in (b"", b"relative", raw + b"\0suffix", raw.rjust(4096, b"/")):
        request(packet, error=None)
    request(raw, pid=0, error=None)
    request(raw, mode=4, error=None)
    for length in (0, 511, 513):
        request(raw, length=length, error=None)
    with path.open("rb") as source:
        request(raw, handles=[source.fileno()], error=None)
        request(raw, extra=(source.fileno(),), error=None)
    path.unlink()
    request(raw, error=errno.ENOENT)
    for mode in range(4):
        request(os.fsencode(link), mode, error=errno.ENOENT if mode & 1 else 0)
    print("PASS mounted stat: raw names, symlink modes, metadata mask, errno, invalid requests")


def check_space_response(result, expected):
    if result.returncode != 47 or len(result.stdout) != 44:
        raise SystemExit(f"bad directory probe: status={result.returncode} data={result.stdout[:44]!r}")
    error, unit, available, blocks, flags, names = struct.unpack("<i5Q", result.stdout)
    # Other writers can change f_bavail between the two probes.
    if error or available > blocks or (unit, blocks, flags, names) != (
            expected.f_frsize, expected.f_blocks, expected.f_flag, expected.f_namemax):
        raise SystemExit("directory response differs from fstatvfs")


def check_space_path(app, work):
    path = Path(work).absolute() / os.fsdecode(b"space-\xff")
    path.mkdir()
    raw = os.fsencode(path)
    link = path.with_name("space-link")
    link.symlink_to(path.name)
    parent = os.getpid()

    def request(packet, offset=0, length=40, pid=parent, errors=(), handles=(), extra=()):
        client, child = socket.socketpair(socket.AF_UNIX, socket.SOCK_DGRAM)
        with client, child:
            if handles:
                socket.send_fds(client, [packet], handles)
            else:
                client.send(packet)
            result = subprocess.run(
                [app, "--hics-mounted-space-path", str(pid), str(offset), str(length)],
                env={}, cwd="/", stdin=child, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                timeout=10, pass_fds=extra, check=False,
            )
            client.setblocking(False)
            try:
                client.recv(1)
            except BlockingIOError:
                pass
            else:
                raise SystemExit("unexpected mounted-space-path response datagram")
        if errors is None:
            valid = result.returncode == 1 and not result.stdout
        elif errors:
            valid = result.returncode == 47 and result.stdout in [struct.pack("<i", e) for e in errors]
        else:
            check_space_response(result, expected)
            return
        if not valid:
            raise SystemExit(f"space-path {packet[-30:]!r} offset={offset} length={length} pid={pid} "
                             f"expected errors={errors}, got status={result.returncode} data={result.stdout[:44]!r}")

    fd = os.open(path, os.O_DIRECTORY | os.O_PATH)
    try:
        expected = os.fstatvfs(fd)
        request(raw)
        request(raw + b"/")
        request(raw.rjust(4095, b"/"))
        for suffix in (b"", b"/", b"///"):
            request(os.fsencode(link) + suffix, errors=(errno.ENOTDIR, errno.ELOOP))
        for packet in (b"", b"relative", raw + b"\0suffix", raw.rjust(4096, b"/")):
            request(packet, errors=None)
        request(raw, pid=0, errors=None)
        request(raw, offset=1, errors=None)
        for length in (0, 39, 41):
            request(raw, length=length, errors=None)
        request(raw, handles=[fd], errors=None)
        request(raw, extra=(fd,), errors=None)
    finally:
        os.close(fd)
    path.rmdir()
    request(raw, errors=(errno.ENOENT,))
    print("PASS mounted space path: raw names, fstatvfs, final symlink, errno, invalid requests")


def main(app):
    with tempfile.TemporaryDirectory() as work:
        check_transfer(app, work)
        check_reclaim(app, work)
        check_cache_recovery(app, work)
        recover = Path(__file__).resolve().parents[1] / "qa/trash-cache/recover.py"
        subprocess.run([sys.executable, "-B", str(recover), app], timeout=20, check=True)
        check_activation(app, work)
        check_open(app, work)
        check_entries(app, work)
        check_creation(app, work, False)
        check_creation(app, work, True)
        check_rename(app, work)
        check_removal(app, work)
        check_directory_checks(app, work)
        check_directory_metadata(app, work)
        check_access(app, work)
        check_links(app, work)
        check_stat(app, work)
        check_space_path(app, work)
        path = Path(work) / "original"
        data = bytes(range(256)) * 4097
        path.write_bytes(data)
        with path.open("rb") as source:
            path.unlink()
            path.write_bytes(b"replacement")
            source.seek(11)
            def run(offset, length, parent=os.getpid(), extra=()):
                return subprocess.run(
                    [app, "--hics-mounted-pread", str(parent), str(offset), str(length)],
                    env={}, cwd="/", stdin=source, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                    timeout=10, pass_fds=extra, check=False,
                )
            for offset, length in [(0, 0), (1, 1048576), (len(data)-2, 8), (len(data), 10)]:
                result = run(offset, length)
                if result.returncode != 47 or result.stdout != bytes(4) + data[offset:offset+length]:
                    raise SystemExit(f"bad pinned read at {offset}: status={result.returncode}")
                if os.lseek(source.fileno(), 0, os.SEEK_CUR) != 11:
                    raise SystemExit("pread changed the shared file offset")
            for result in (run(0, 1048577), run(2**64-1, 2), run(0, 1, 0),
                           run(0, 1, extra=(source.fileno(),))):
                if result.returncode != 1 or result.stdout:
                    raise SystemExit("invalid request returned data or did not fail cleanly")
        # Pass one open directory across multiple execs, including a non-UTF-8 name.
        directory = Path(work) / "entries"
        directory.mkdir()
        expected_names = {str(n).encode() + b"-" + b"x"*180 for n in range(220)} | {b"raw-\xff"}
        for name in expected_names:
            (directory / os.fsdecode(name)).touch()
        fd = os.open(directory, os.O_RDONLY | os.O_DIRECTORY)
        observed = []
        batches = 0
        try:
            for _ in range(8):
                result = subprocess.run(
                    [app, "--hics-mounted-getdents", str(os.getpid()), "0", "32768"],
                    env={}, cwd="/", stdin=fd, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                    timeout=10, check=False,
                )
                if result.returncode != 47 or result.stdout[:4] != bytes(4):
                    raise SystemExit("directory read failed")
                data = result.stdout[4:]
                if not data:
                    break
                batches += 1
                pos = 0
                while pos < len(data):
                    size, = struct.unpack_from("=H", data, pos + 16)
                    if size < 20 or pos + size > len(data):
                        raise SystemExit("invalid directory record size")
                    raw = data[pos+19:pos+size].split(bytes(1), 1)[0]
                    if raw not in (b".", b".."):
                        observed.append(raw)
                    pos += size
            else:
                raise SystemExit("directory cursor failed to reach EOF")
        finally:
            os.close(fd)
        if batches < 2 or sorted(observed) != sorted(expected_names):
            raise SystemExit("directory records lost or repeated across exec")
        print("PASS mounted directory: shared cursor, exact raw names, multiple buffers, EOF")
        fd = os.open(work, os.O_DIRECTORY | os.O_PATH)
        try:
            expected = os.fstatvfs(fd)
            def measure(handles, tag=b"S"):
                writer, reader = socket.socketpair(type=socket.SOCK_DGRAM)
                with writer, reader:
                    socket.send_fds(writer, [tag], handles)
                    return subprocess.run(
                        [app, "--hics-mounted-space", str(os.getpid()), "0", "40"],
                        env={}, cwd="/", stdin=reader, stdout=subprocess.PIPE,
                        stderr=subprocess.PIPE, timeout=10, check=False,
                    )

            with path.open("rb") as regular:
                for handles, tag in (([], b"S"), ([fd, fd], b"S"), ([fd], b"S!"),
                                     ([fd], b"X"), ([regular.fileno()], b"S")):
                    rejected = measure(handles, tag)
                    if rejected.returncode != 1 or rejected.stdout:
                        raise SystemExit("invalid space descriptor accepted")
            result = measure([fd])
            check_space_response(result, expected)
        finally:
            os.close(fd)
    print("PASS mounted capacity: pinned O_PATH, allocation unit, blocks, flags, name limit")
    print("PASS mounted pread: pinned bytes, shared offset, EOF, limit, overflow, parent, extra fd")


if __name__ == "__main__":
    main(str(Path(sys.argv[1]).resolve(strict=True)))
