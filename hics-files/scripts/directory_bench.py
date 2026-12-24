"""Verify fresh Criterion output including units, warmup and actual sample count."""
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile

from presentation_contracts import require, rejects

EXPECTED = {"directory/natural/256": 256, "directory/natural/4096": 4096,
            "thumbnails/warm": 1, **{"rename/"+case: 1000 for case in
            ("pattern", "regex", "uppercase", "transliteration")}}


def verify(key, count, warmup, sample):
    require(count == {"Elements": EXPECTED[key]}, key+" throughput")
    require(warmup >= 3, key+" warmup")
    require(len(sample["times"]) == len(sample["iters"]) >= 30, key+" sample size")
    require(all(v > 0 for v in sample["times"]+sample["iters"]), key+" invalid timing")


def main():
    key = "thumbnails/warm"
    valid = {"times": [1]*40, "iters": [2]*40}
    rejects(verify, key, {}, 3, valid)
    rejects(verify, key, {"Elements": 1}, 2, valid)
    rejects(verify, key, {"Elements": 1}, 3, {"times": [1], "iters": [1]})
    with tempfile.TemporaryDirectory() as home:
        result = subprocess.run(["cargo", "bench", "--locked", "--offline", "-p", "hics-fm-backend-local",
                                 "--bench", "directory"], text=True, stdout=subprocess.PIPE,
                                stderr=subprocess.STDOUT, env=dict(os.environ, CRITERION_HOME=home),
                                timeout=1200)
        print(result.stdout)
        result.check_returncode()
        found = set()
        for path in Path(home).glob("**/new/benchmark.json"):
            meta = json.loads(path.read_text())
            key = meta["full_id"]
            times = re.findall(r"Benchmarking "+re.escape(key)+r": Warming up for ([0-9.]+) s",result.stdout)
            require(len(times)==1 and key not in found, key+" missing/duplicate run")
            verify(key, meta["throughput"], float(times[0]),
                   json.loads(path.with_name("sample.json").read_text()))
            found.add(key)
        require(found == set(EXPECTED), "incomplete Criterion suite")
    print("PASS seven Criterion distributions")


if __name__ == "__main__":
    main()
