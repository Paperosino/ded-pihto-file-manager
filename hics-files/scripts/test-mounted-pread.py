"""Probe the same unprivileged binary and descriptor-only protocol used by the GUI."""
import os
import socket
from pathlib import Path
import struct
import subprocess
import sys
import tempfile


def main(app):
    with tempfile.TemporaryDirectory() as work:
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
            if result.returncode != 47 or len(result.stdout) != 44:
                raise SystemExit(f"bad directory probe: status={result.returncode}")
            error, unit, available, blocks, flags, names = struct.unpack("<i5Q", result.stdout)
            if error or available > blocks or (unit, blocks, flags, names) != (
                    expected.f_frsize, expected.f_blocks, expected.f_flag, expected.f_namemax):
                raise SystemExit("directory response differs from fstatvfs")
        finally:
            os.close(fd)
    print("PASS mounted capacity: pinned O_PATH, allocation unit, blocks, flags, name limit")
    print("PASS mounted pread: pinned bytes, shared offset, EOF, limit, overflow, parent, extra fd")


if __name__ == "__main__":
    main(str(Path(sys.argv[1]).resolve(strict=True)))
