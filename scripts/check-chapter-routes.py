"""Diagnostic route coverage, without certifying the §3 performance reference."""
import json
import subprocess
import sys

from chapter_bench import SPEC, catalog, disk_root, execute
from chapter_routes import RULES

if __name__ == "__main__":
    subprocess.run([sys.executable, "-B", "scripts/test-chapter-bench.py"], check=True)
    subprocess.run(["cargo", "build", "--locked", "--offline",
                    "-p", "dpfm-backend-local", "-p", "dpfm-vfs", "-p", "dpfm-ops",
                    "-p", "dpfm-search", "--example", "chapter_ops", "--example", "cache_latency",
                    "--example", "chapter_index", "--example", "attribute_pressure"], check=True)
    rows = catalog(SPEC.read_text())
    if len(rows) != 59 or any(not row["route"] for row in rows.values()):
        raise ValueError("unbound budget")
    for result in execute(rows, RULES, disk_root()):
        print("MEASURE", json.dumps(result, ensure_ascii=False, allow_nan=False), flush=True)
    print("PASS 59 named routes, 23 new diagnostics")
