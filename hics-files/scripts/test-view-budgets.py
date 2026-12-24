"""Check the real warm CPU executables, not mocked application timings."""
import json
import os
from pathlib import Path
import subprocess
from perf_gate import PROGRAMS

examples = Path(os.environ.get("CARGO_TARGET_DIR","target")) / "release/examples"
subprocess.run(["cargo","build","--offline","--locked","--release","-p","hics-fm-core","-p","hics-fm-backend-local",
                "--examples"],check=True)
for name, keys in {**PROGRAMS, "hics-fm-bench":{"thumbs/cache_p99"}}.items():
    args = ["thumbs","--from-cache"] if name=="hics-fm-bench" else []
    output = subprocess.check_output([examples/name,*args,"--message-format","json"],text=True)
    records = [json.loads(line) for line in output.splitlines()]
    if len(records)!=len(keys) or {r["bench"] for r in records}!=keys:
        raise ValueError(f"{name}: wrong series")
    for record in records:
        if type(record["ns"]) is not int or record["ns"] <= 0:
            raise ValueError(record)
        if args and record["hits"]!=10000:
            raise ValueError(record)
        print(json.dumps(record))
print("PASS 11 release CPU and thumbnail JSON series")
