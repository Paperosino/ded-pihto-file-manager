"""Evidence from the real preview helper, independently of PreviewModel counters."""
import argparse
from decimal import Decimal
from pathlib import Path
import re
import sys
import time
import tempfile


def hexstr(data):
    return "".join(fr"\x{byte:02x}" for byte in data)


HELPER = hexstr(b"/hics-fm-preview")
ARGS = [hexstr(b"--thumbnail-source" + tail) for tail in (b"", b"-auto", b"-all")]
PNG = hexstr(b"D:64:64\nP\n\x89PNG\r\n\x1a\n")
SUCCESS = re.compile(r" = ([1-9][0-9]*)$")


def scan(lines, prefix):
    start = read = output = end = None
    for line in lines:
        stamp, _, call = line.rstrip("\n").partition(" ")
        if not re.fullmatch(r"[0-9]+\.[0-9]+", stamp):
            continue
        if call.startswith("execve(") and call.endswith(" = 0"):
            start = read = output = end = None
            if (call.split('",', 1)[0].endswith(HELPER)
                    and any('", "' + arg + '"]' in call for arg in ARGS)):
                start = Decimal(stamp)
        elif start is not None:
            size = SUCCESS.search(call)
            if (call.startswith(('read(0, "' + prefix, 'pread64(0, "' + prefix))
                    and size and int(size[1]) >= 128):
                read = Decimal(stamp)
            elif read and call.startswith('write(1, "' + PNG) and size and int(size[1]) > 32:
                output = Decimal(stamp)
            elif output and call == "+++ exited with 0 +++":
                end = Decimal(stamp)
    return (start, end) if end else None


def evidence(base):
    blue = (base / "b.png").read_bytes()[:128]
    if len(blue) != 128 or any((base / name).read_bytes()[:128] == blue for name in ("next.png", "a.png")):
        raise ValueError("ambiguous fixture signature")
    timestamp = (base / "key-sent").read_text()
    if not re.fullmatch(r"[0-9]+\.[0-9]{9}", timestamp):
        return None
    key = Decimal(timestamp)
    workers = {}
    for path in base.glob("decode.[0-9]*"):
        with path.open(errors="replace") as stream:
            worker = scan(stream, hexstr(blue))
        if worker:
            workers[path.suffix[1:]] = worker
    before = [pid for pid, (_, end) in workers.items() if end < key]
    after = [pid for pid, (start, _) in workers.items() if start > key]
    if before and after:
        return f"PASS b.png source decoder before={before} after={after}"


def self_test():
    prefix = hexstr(bytes(range(128)))
    lines = [f'1.00 execve("{HELPER}", ["{HELPER}", "{ARGS[2]}"], []) = 0',
             f'1.01 read(0, "{prefix}"..., 16384) = 12420',
             f'1.02 write(1, "{PNG}"..., 170) = 170', '1.03 +++ exited with 0 +++']
    if not scan(lines, prefix):
        raise ValueError("missing valid trace")
    for old, new in ((ARGS[2], hexstr(b"--thumbnail-cache")), (prefix, "other"),
                     ("read(0", "read(3"), ("write(1", "write(2"), ("with 0", "with 1"),
                     ("= 12420", "= 0"), (PNG, "error")):
        if scan([line.replace(old, new) for line in lines], prefix):
            raise ValueError(f"accepted invalid trace {old[:16]}")
    with tempfile.TemporaryDirectory() as work:
        base = Path(work)
        (base / "a.png").write_bytes(b"red")
        (base / "next.png").write_bytes(b"green")
        (base / "b.png").write_bytes(bytes(range(128)))
        (base / "key-sent").write_text("1.040000000")
        (base / "decode.2").write_text("\n".join(lines))
        if evidence(base):
            raise ValueError("accepted initial decode alone")
        second = base / "decode.3"
        second.write_text("\n".join(lines[:-1] + ["2.03 +++ exited with 0 +++"]))
        if evidence(base):
            raise ValueError("accepted a worker already running before the key")
        second.write_text("\n".join("2" + line[1:] for line in lines))
        if not evidence(base):
            raise ValueError("rejected two completed decodes bracketing the key")
    print("PASS source decode parser")


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("base", type=Path, nargs="?")
    cli.add_argument("--wait", action="store_true")
    args = cli.parse_args()
    if args.base is None:
        self_test()
        sys.exit(0)
    deadline = time.monotonic() + 55
    while True:
        if args.wait and not (args.base / "key-sent").exists():
            if time.monotonic() >= deadline or (args.base / "finished").exists():
                sys.exit("key was never sent")
            time.sleep(0.1)
            continue
        result = evidence(args.base)
        if result:
            if args.wait:
                (args.base / "decoded").touch(exist_ok=False)
            print(result)
            break
        if not args.wait or time.monotonic() >= deadline or (args.base / "finished").exists():
            sys.exit("missing independent b.png source decode before and after Ctrl+Alt+R")
        time.sleep(0.1)
