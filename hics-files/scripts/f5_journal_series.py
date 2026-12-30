#!/usr/bin/env python3
"""Collect one F5 normal series on a dedicated Wayland runner. Never grant met."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import socket
import struct
import subprocess
import tempfile

from check_copy_durability import verify, verify_normal_history
from copy_perf import checked_samples
from perf_gate import ROOT, environment, output
from view_budgets import COPY, F5, SPEC, inventory


WAYLAND_CASE = "F5/5000x4096/normal/wayland/opengl/v1"


def display(log, scale, qt, mode):
    if any(line.startswith("MEASURE f5_stages_ns") for line in log.splitlines()):
        raise ValueError("diagnostic F5 stage trace in a budget sample")
    lines = [line for line in log.splitlines() if line.startswith("MEASURE display")]
    match = re.fullmatch(
        r"MEASURE display wayland opengl qt=(\S+) dpr_milli=(\d+) mhz=(\d+) logical=(\d+)x(\d+)",
        lines[0]) if len(lines) == 1 else None
    if not match or match[1] != qt or int(match[2]) != round(float(scale)*1000):
        raise ValueError("missing, ambiguous or mismatched Qt Wayland/OpenGL observation")
    rate, width, height = map(int, match.groups()[2:])
    # Qt reports integer logical dimensions. Allow one physical pixel
    # for the rounding of a fractional logical size.
    expected = tuple(map(int, mode.split("x")))
    if (round(rate/1000) != 60
            or any(abs(logical * float(scale) - pixels) > 1
                   for logical, pixels in zip((width, height), expected, strict=True))):
        raise ValueError("Qt observation does not match the requested display mode")
    return dict(qt=qt, mode=mode, dpr_milli=int(match[2]), refresh_millihertz=rate,
                logical_size=[width, height], platform="wayland", api="opengl")


def wayland_sample(log, scale, qt, mode):
    row = verify(log, 0)
    # Replace the shared parser's offscreen label only after Qt validation.
    row["display"] = display(log, scale, qt, mode)
    row["case"] = WAYLAND_CASE
    return row


def compositor(display_socket):
    # WAYLAND_DISPLAY may point at a nested compositor while hyprctl still
    # targets the host. Bind the version to the listener actually serving Qt.
    with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as peer:
        peer.settimeout(3)
        peer.connect(str(display_socket))
        creds = peer.getsockopt(socket.SOL_SOCKET, socket.SO_PEERCRED, struct.calcsize("3i"))
    pid, uid, _ = struct.unpack("3i", creds)
    instances = json.loads(output("hyprctl", "instances", "-j"))
    matches = [row for row in instances if row["pid"] == pid]
    if pid <= 0 or uid != os.getuid() or len(matches) != 1:
        raise ValueError("Wayland listener is not a unique local Hyprland instance")
    signature = matches[0]["instance"]
    version = re.search(r"(?m)^Hyprland\s+v?(\d+\.\d+\.\d+)\b",
                        output("hyprctl", "-i", signature, "version"))
    if not version:
        raise ValueError("cannot identify the running Hyprland version")
    return dict(hyprland=version[1], compositor_pid=pid, socket_inode=display_socket.stat().st_ino)


def metadata(binary, directory, display_socket):
    env = environment(directory)
    if env["dirty"] or env["fs"] not in ("ext4", "btrfs"):
        raise ValueError("need a clean revision and ext4 or btrfs fixture directory")
    with binary.open("rb") as stream:
        digest = hashlib.file_digest(stream, "sha256").hexdigest()
    return dict(env, **compositor(display_socket), binary_sha256=digest)


def summarize(before, after, samples):
    if before != after:
        raise ValueError("runner, Git revision or executable changed during series")
    median = checked_samples(samples)
    if any(row.get("case") != WAYLAND_CASE for row in samples):
        raise ValueError("unexpected F5 profile in Wayland series")
    if any(row["display"] != samples[0]["display"] for row in samples):
        raise ValueError("display changed during series")
    limit, unit = COPY[F5]
    # The nearest-rank p95 of three runs is the largest observation.
    return dict(environment=before, samples=samples, runs=len(samples), median_ms=median,
                p95_ms=max(row["wall_ms"] for row in samples), budget_ms=limit,
                within_budget=median <= limit, metric=F5, unit=unit, warmups=1)


def collect(binary, directory, scale, mode):
    inventory(SPEC.read_text())
    display_socket = Path(os.environ["XDG_RUNTIME_DIR"]) / os.environ["WAYLAND_DISPLAY"]
    if not display_socket.is_absolute() or not display_socket.is_socket():
        raise ValueError("missing active Wayland session")
    before = metadata(binary, directory.parent, display_socket)
    directory.mkdir(mode=0o700)
    (directory / "environment.json").write_text(json.dumps(before, indent=2)+"\n")
    env = dict(os.environ, HICS_F5_WAYLAND_SOCKET=str(display_socket), HICS_F5_SCALE=scale,
               TMPDIR=str(directory))
    session = {key: before[key] for key in ("hyprland", "compositor_pid", "socket_inode")}
    samples = []
    # layout.sh forwards this switch to the probe before starting Qt.
    # A diagnostic run also waits for the destination model to settle.
    env.pop("HICS_F5_STAGES", None)
    for label in ("warmup", "1", "2", "3"):
        log = directory / f"{label}.log"
        with tempfile.TemporaryDirectory(dir=directory) as tmp:
            fixture = Path(tmp) / "fixture"
            with log.open("x") as stream:
                subprocess.run(["bash", "qa/folder-state/layout.sh", binary, fixture, "profile-normal"],
                               cwd=ROOT, env=env, stdout=stream, stderr=subprocess.STDOUT,
                               timeout=420, check=True)
            if compositor(display_socket) != session:
                raise ValueError("Wayland listener changed during F5 measurement")
            text = log.read_text()
            row = wayland_sample(text, scale, before["qt"], mode)
            journal = fixture / "bench/state/hics-fm/undo.jsonl"
            with journal.open("rb") as stream:
                verify_normal_history([json.loads(line) for line in stream])
                stream.seek(0)
                row["journal_sha256"] = hashlib.file_digest(stream, "sha256").hexdigest()
            (directory / f"{label}.json").write_text(json.dumps(row, indent=2)+"\n")
            if label != "warmup":
                samples.append(row)
    report = summarize(before, metadata(binary, directory, display_socket), samples)
    (directory / "series.json").write_text(json.dumps(report, indent=2, ensure_ascii=False)+"\n")
    print(before["sha"], before["fs"], scale, "median_ms", report["median_ms"],
          "p95_ms", report["p95_ms"], "budget_ms", report["budget_ms"])
    if not report["within_budget"]:
        raise SystemExit("REQ-PERF-172 exceeds budget")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("directory", type=Path, help="new directory outside the checkout")
    parser.add_argument("--scale", required=True, choices=("1.25", "1.5"))
    parser.add_argument("--mode", required=True, choices=("1920x1080", "2560x1440"))
    args = parser.parse_args()
    collect(args.binary.resolve(strict=True), args.directory.resolve(), args.scale, args.mode)
