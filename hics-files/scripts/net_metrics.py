"""Aggregate HICS_FM_NET_TRACE samples from stdin, without reading other log fields."""
from fixture_checks import fixture_check
import json
import sys
from collections import Counter

BOUNDS = {
    "net_op_duration_us": (30000, 100000, 150000, 200000, 300000, 400000, 600000, 900000, 1800000),
    "net_list_batches": (1, 16, 64, 256, 1000, 10000),
    "bridge_latency_us": (1000, 10000, 100000, 1000000, 4000000, 20000000),
}
COUNTERS = ("net_bytes", "net_reconnects", "net_errors", "bridge_ops", "offline_cache_hits")
GAUGES = ("net_inflight", "net_cwnd")


# §7.1. Measured latency is in microseconds, reference budgets in milliseconds.
LATENCY_MS = {
    "sftp_first_batch": (300, 900), "sftp_1000": (600, 1800), "dav_1000": (400, 1200),
    "first_byte": (200, 700), "stat_median": (30, 90), "rename": (150, 400),
    "first_frame": (150, 400),
}


def within_latency_budget(operation, network, micros):
    return 0 <= micros <= LATENCY_MS[operation][{"lan": 0, "wan": 1}[network]] * 1250


def samples(lines):
    for line in lines:
        if line.startswith(b"NET_METRIC "):
            yield json.loads(line[11:])


def aggregate(events):
    totals = Counter()
    peaks = Counter()
    histograms = {}
    for row in events:
        scheme = row["scheme"]
        op = row.get("op", "other")
        for name in COUNTERS:
            if name in row:
                dim = {"net_bytes": "dir", "net_reconnects": "reason", "net_errors": "kind",
                       "bridge_ops": "op"}.get(name)
                label = row[dim] if dim else "all"
                totals[f"{name}/{scheme}/{label}"] += row[name]
        for name in GAUGES:
            if name in row:
                label = row.get("connection") if name == "net_cwnd" else "all"
                key = f"{name}/{scheme}/{label}"
                peaks[key] = max(row[name], peaks[key])
        for name, bounds in BOUNDS.items():
            if name not in row:
                continue
            key = f"{name}/{scheme}/{op}"
            histogram = histograms.setdefault(key, Counter())
            for limit in bounds:
                histogram[str(limit)] += int(row[name] <= limit)
            histogram["+Inf"] += 1
    return {"counters": totals, "peaks": peaks, "histograms": histograms}


def acceptance(events):
    result = aggregate(events)
    for key, peak in result["peaks"].items():
        if key.startswith("net_cwnd/"):
            fixture_check(1 <= peak <= 64)
        else:
            fixture_check(peak, '<=', 64)
    for key, bins in result["histograms"].items():
        if key.startswith("bridge_latency_us/"):
            fixture_check(bins["20000000"], '==', bins["+Inf"])
        if key.startswith("net_list_batches/"):
            fixture_check(bins["10000"], '==', bins["+Inf"])
    return result


def check_leave(transcript, case, scheme):
    rows = list(samples(transcript.splitlines()))
    (case / "leave.json").write_text(json.dumps(rows, sort_keys=True))
    index, = [i for i, row in enumerate(rows) if row.get("op") == "leave"]
    before = [r for r in rows[:index] if r["scheme"] == scheme and "net_inflight" in r]
    after = [r for r in rows[index+1:] if r["scheme"] == scheme and "net_inflight" in r]
    fixture_check(before[-1]["net_inflight"], '==', 1)
    end, = after
    fixture_check(end["net_inflight"] == 0 and end["kind"] == "cancelled")
    elapsed = end["at_us"] - rows[index]["at_us"]
    print(f"{scheme}: leave to zero in-flight in {elapsed} microseconds")
    fixture_check(0 <= elapsed <= 100000)


def check_runtime(transcript, case, scheme):
    rows = [row for row in samples(transcript.splitlines())
            if row["scheme"] == scheme and "net_poll_max_us" in row]
    assert rows and any("net_list_batches" in row for row in rows), scheme
    peak = max(row["net_poll_max_us"] for row in rows)
    (case / "polls.json").write_text(json.dumps(rows, sort_keys=True))
    print(f"{scheme}: {len(rows)} operations, max poll {peak} microseconds")
    assert peak <= 10000, (scheme, peak)


if __name__ == "__main__":
    print(json.dumps(acceptance(samples(sys.stdin.buffer)), sort_keys=True))
