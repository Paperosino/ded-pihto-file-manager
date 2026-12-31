# HM-PRF-001

Build with the installed HicsMotion and Qt prefixes.

```sh
cmake -S benchmarks -B build -G Ninja -DCMAKE_BUILD_TYPE=Release -DCMAKE_PREFIX_PATH="$prefix;$qt"
cmake --build build
python3 benchmarks/run.py build/sample diagnostic --diagnostic
QT_QPA_PLATFORM=wayland python3 benchmarks/run.py build/sample paired
```

A diagnostic records one pair only. For the reference run first verify the
physical output, compositor and absence of competing workloads. Use a fresh
directory for each run. After an independent cold boot use the same command
with a separate output directory and --cold Full or --cold Off. Record boot
conditions separately. The runner never drops OS caches. Start is entry to
main, not process creation. Cold traces are excluded from paired samples.

One visible scene has 32 tiles and one transitioning surface. A moving dot
forces updates in both modes. Raw timestamps are monotonic nanoseconds.
Input is synthetic command dispatch, model is return from the property write.
Extent and endpoint are sampled at the GUI synchronization barrier. Submission
is Qt frameSwapped, not scanout. Repeated tick values represent real frames.
Only interior morph samples count for Full coverage. The continuously updating
Off control counts distinct ticks after the initial frame. Keep the 30 alternating
pairs separate from any extra pairs needed for tail coverage. Five warmup
launches never enter counts. A missing counts.json means no completed series.

### Replaying coverage

Run `python3 -B benchmarks/audit.py paired` to check the captured series.
It reconstructs the order from monotonic timestamps, checks warmups and
alternation, rejects overlapping runs and recomputes counts from the raw
files. For a full rehearsal without a reference output, use `--rehearse`
on both the runner and auditor. This always marks the series diagnostic.
Run `python3 -B benchmarks/test_run.py` for negative controls.

For Full, count only distinct advances of the proxy width between 92 and
512 px. Multiple advances can occur during one tick. For Off, count each
new control position once. Neither initial frames nor repeated submissions
of identical positions increase the active sample count. Every submission
stays in the original trace for frame pacing analysis, including repeats.
The coverage counter is specific to this one-way scene.
