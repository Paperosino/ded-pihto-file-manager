"""Reject mismatched copies of the observed GUI bus events."""
import json

from gui_verify import read_log, verify_gui


def check(text, partial=False):
    verify_gui(text, partial)
    count = 0

    def reject(modified, key):
        nonlocal count
        try:
            verify_gui(modified, partial)
        except ValueError:
            count += 1
        else:
            raise RuntimeError(f"false positive {key}")

    marker = "PASS GUI partial trap"
    reject(text + "\n" + marker, "unexpected or repeated trap")
    if partial:
        reject(text.replace(marker, ""), "missing trap")
    descriptor = ((0, "payload.data.0.path", "/var/tmp/ownership-fixture/home/file2.txt")
                  if partial else (0, "payload.data.0.stat.size", 0))
    for index, key, value in (
        (0, "sender", ":9.999"), (0, "destination", ":9.999"),
        (0, "member", "Cancel"), (0, "payload.type", "suub"),
        (0, "payload.data.0.stat.inode", 0), (0, "payload.data.0.stat.uid", 0),
        (0, "payload.data.1", 0), (0, "payload.data.3", not partial),
        (0, "payload.data.0.stat.type", "reg" if partial else "dir"),
        (0, "payload.data.0.stat.linkCount", 1 if partial else 2), descriptor,
        (1, "payload.data.1", "other"), (1, "payload.data.2.recursive", "0" if partial else "1"),
        (1, "payload.data.3", 0), (1, "payload.data.4", ""),
    ):
        line = [s for s in text.splitlines() if s.startswith('{"type":"method_call"')][index]
        event = json.loads(line)
        obj = event
        *parts, last = key.split(".")
        for part in parts:
            obj = obj[int(part) if part.isdigit() else part]
        obj[int(last) if last.isdigit() else last] = value
        reject(text.replace(line, json.dumps(event, separators=(",", ":"))), key)
    print("PASS GUI transcript negative controls", count)


if __name__ == "__main__":
    check(*read_log())
