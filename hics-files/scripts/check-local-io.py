#!/usr/bin/env python3
"""Exercise the local listing and copy paths with a syscall trace of private fixtures."""
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile


def binary(name):
    result = subprocess.run([
        'cargo', 'test', '--locked', '--offline', '--no-run', '--message-format=json',
        '-p', 'hics-fm-backend-local', '--test', name,
    ], check=True, stdout=subprocess.PIPE, text=True, timeout=600)
    outputs = [m["executable"] for m in map(json.loads, result.stdout.splitlines())
               if m.get("executable") and m["target"]["name"] == name]
    if len(outputs) != 1:
        raise RuntimeError(f"expected a single {name} executable, found {outputs}")
    return outputs[0]


def trace(executable, case, *, fallback=False):
    with tempfile.TemporaryDirectory() as folder:
        path = Path(folder) / "trace"
        env = os.environ.copy()
        env.pop('HICS_FM_DISABLE_IO_URING', None)
        if fallback:
            env['HICS_FM_DISABLE_IO_URING'] = '1'
        result = subprocess.run([
            'strace', '-f', '-qq', '-e', 'trace=getdents64,io_uring_setup,io_uring_enter,copy_file_range,read,write',
            '-s', '0', '-o', str(path), executable, '--exact', case,
        ], env=env, check=True, timeout=60, stdout=subprocess.PIPE, text=True)
        if '1 passed' not in result.stdout or 'SKIPPED' in result.stdout:
            raise RuntimeError(f"{case} did not run: {result.stdout}")
        data = path.read_text()
        if 'io_uring_setup(' in data or 'io_uring_enter(' in data:
            raise RuntimeError(f"{case}: unexpected ring activity on the synchronous fallback path")
        return data


def main():
    listing = trace(binary("listing"), "bounded_buffers_and_link_cycles", fallback=True)
    sizes = {int(n) for n in re.findall(r'getdents64\(\d+, .*?, (\d+)\)\s+=\s+[1-9]', listing)}
    required = {32768, 65536, 262144}
    if not required.issubset(sizes):
        raise RuntimeError(f"getdents64 expected {required}, observed {sizes}")
    copy = trace(binary("copy"), "exact_raw_names_metadata_and_strict_publication")
    if not re.search(r'\b(write|copy_file_range)\(', copy):
        raise RuntimeError("no I/O observed in copy test")
    print("PASS local getdents64 32/64/256 KiB and copy without ring setup or submission")


if __name__ == "__main__":
    main()
