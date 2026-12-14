"""Aggregate HICS_FM_NET_TRACE samples from stdin, without reading other log fields."""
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
            assert 1 <= peak <= 64
        else:
            assert peak <= 64
    for key, bins in result["histograms"].items():
        if key.startswith("bridge_latency_us/"):
            assert bins["20000000"] == bins["+Inf"]
        if key.startswith("net_list_batches/"):
            assert bins["10000"] == bins["+Inf"]
    return result


if __name__ == "__main__":
    print(json.dumps(acceptance(samples(sys.stdin.buffer)), sort_keys=True))
