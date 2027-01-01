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

### HM-PRF-002 — GUI thread CPU

Run `python3 -B benchmarks/cpu.py paired` on a fresh instrumented run.
For a non-reference display use `--rehearse` for both recording and
analysis. That path can report a numerical comparison but cannot pass
reference acceptance.

MeasuredWindow connects two direct handlers to afterAnimating, before
the MotionHost is attached and after the scene has loaded. Keep this
window free of other animations and afterAnimating handlers. The interval
includes the driver's dispatch, sampling, synchronous dependent bindings,
delivery and scheduling. There is no model update, file access or decoding
in this interval. Both samples use CLOCK_THREAD_CPUTIME_ID on the GUI
thread. Counters and reporting are read outside the timed interval.
Rendering and scanout are outside this metric.

Each launch log stores the active frame counter and elapsed nanoseconds
for every interval plus final counts. Only increments contribute to Full,
including the settling tick. Off reports the idle driver baseline separately,
without subtracting it. Percentiles use nearest ranks on pooled post-warmup
observations. The CPU count can differ from distinct submitted positions.
A zero delta on an idle callback remains in the population and is counted
explicitly. Negative deltas and zero-duration active updates fail the audit.

### HM-PRF-003 — command response

Use one build in the same Wayland session for both parts. Add
`--rehearse` to all three commands for non-reference diagnostics.

```sh
export QT_QPA_PLATFORM=wayland QSG_RENDER_LOOP=threaded QSG_RHI_BACKEND=opengl QSG_INFO=1
python3 -B benchmarks/run.py build/sample results/pairs
python3 -B benchmarks/run.py build/sample results/reduced --reduced
python3 -B benchmarks/response.py results
```

Create results first. Reduced has five independent warmups and 30 runs,
outside the alternating pairs. Full and Off use the 30 original pairs.
Tail coverage runs do not affect the response percentile.
Input starts just before command dispatch. Model time follows the synchronous
check that the morph switched from source to a running path or the endpoint.
Each log must confirm that change in the same callback. The first submitted
frame with a width different from the visible 92 px source supplies the end.
Repeated initial frames and the moving control dot do not qualify.
Raw times include Qt synchronization and render signals. Render intervals
measure CPU-side elapsed time between signals, not GPU completion.
The nearest-rank p95 budget applies to total input-to-submit, in units of
the measured refresh period. Do not add independent percentiles.

### HM-PRF-004 — submission pacing

Use `python3 -B benchmarks/pacing.py results` with the same two series
as response.py. Pass `--rehearse` only for diagnostics. Each launch starts
from its last submission before the command. Keep every subsequent interval,
including unchanged frames in flight. No cross-process intervals.
The dot moves through tick 80 even after the transition. Full_morph is the
overlapping prefix through the first settled frame, never pooled with Full.
Report the fraction strictly over 1.5 periods and compare to 1% inclusive.

### HM-PRF-007 — physical high refresh and fractional scale

Use a real 1920×1080 display at 120 or 144 Hz with a fractional compositor
scale, for example 125%. Confirm the physical mode and scale before and
after the run and retain the compositor output with the raw series. Qt alone
cannot prove physical presentation. Do not set Qt scale overrides. Use a
fresh directory and the same release executable for both series.

```sh
export QT_QPA_PLATFORM=wayland
mkdir high
python3 -B benchmarks/run.py build/sample high/pairs --high-refresh
python3 -B benchmarks/run.py build/sample high/reduced --high-refresh --reduced
python3 -B benchmarks/refresh.py high > high/refresh.json
```

The two runners apply the same warmups and sample minimums as the 60 Hz
protocol. The audit checks the actual Hz reported by Qt within 0.1 Hz of
either nominal frequency and rejects mixed displays or integer DPR.
Interval percentiles in periods and command latency in periods use the
measured refresh rate, including values such as 119.930 Hz. CPU times stay
in nanoseconds. Inspect each within_budget value separately. A successful
command validates the dataset, not the physical setup or the 60 Hz budgets.
reference_pass is always false for this report. For regression checks run
`python3 -B -m unittest discover -s benchmarks -p 'test_*.py'`.

### HM-PRF-001 cold evidence

Capture each mode first after its own independent boot on the same host
and 60 Hz display, using the same release binary as the paired run.
Keep the boot conditions in the run log. Linux boot IDs distinguish boots
but cannot prove that the sample was the first launch after login.

```sh
QT_QPA_PLATFORM=wayland python3 -B benchmarks/run.py build/sample cold-full --cold Full
# After the next independent boot
QT_QPA_PLATFORM=wayland python3 -B benchmarks/run.py build/sample cold-off --cold Off
python3 -B benchmarks/cold.py paired cold-full cold-off
```

The report keeps main-to-first-submit nanoseconds separate from warm counts.

For the Full_morph prefix, pacing.py reports the first 30 pairs under
primary and the additional interval count under extra_n. Percentiles use
the combined prefix population after the active-frame audit. Both the
primary and combined slow fractions must meet the budget. The continuous
controls and first-response distributions retain their original 30 runs.
