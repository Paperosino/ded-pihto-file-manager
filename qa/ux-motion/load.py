"""Run a probe while two bounded workers encode in-memory image previews."""
import concurrent.futures
import io
import subprocess
import sys
import threading
import time

from PIL import Image


def encode(index):
    image = Image.effect_noise((512, 512), 60).convert("RGB")
    output = io.BytesIO()
    count = 0
    barrier.wait(timeout=10)
    while not finished.is_set():
        output.seek(0)
        image.save(output, "PNG", compress_level=1)
        count += 1
    print(f"encoder={index} frames={count}", flush=True)
    return count


finished = threading.Event()
barrier = threading.Barrier(3)
with concurrent.futures.ThreadPoolExecutor(max_workers=2) as pool:
    jobs = [pool.submit(encode, i) for i in range(2)]
    barrier.wait(timeout=10)
    start = time.monotonic_ns()
    try:
        result = subprocess.run(sys.argv[1:], check=False)
    finally:
        finished.set()
    print(f"elapsed_ns={time.monotonic_ns()-start}")
    if min(job.result() for job in jobs) < 1:
        raise RuntimeError("no concurrent encoding")
    sys.exit(result.returncode)
