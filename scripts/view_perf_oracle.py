"""Reconstruct Qt timing summaries independently of the benchmark producer."""
import json
import math
import re
from pathlib import Path
from statistics import median
import sys


def positive(value):
    return type(value) in (float, int) and math.isfinite(value) and value > 0


def check_response(row):
    if (not all(positive(row.get(k)) for k in ("input_ms", "response_ms", "tab_ms", "ready_ms"))
            or not row["ready_ms"] <= row["input_ms"] < row["response_ms"]
            or not math.isclose(row["response_ms"] - row["input_ms"], row["tab_ms"],
                                abs_tol=1e-6, rel_tol=0)):
        raise ValueError("unconfirmed Ctrl+T response")


def validate(report, *, quick):
    count = 1 if quick else 30
    rows = report["samples"]
    if (report["profile"] != "offscreen-software" or report["quick"] is not quick
            or [r["rows"] for r in rows] != [0]*count + [10000]*(2*count) + [100000]
            or any(r["navigation"] is not (count <= i < len(rows)-1 and (i-count)%2 == 1)
                   for i, r in enumerate(rows))):
        raise ValueError("missing directory measurements")
    empty, large, nav, scroll = rows[:count], rows[count:-1:2], rows[count+1:-1:2], rows[-1]
    for sample in empty:
        check_response(sample)
    if (not all(positive(r.get(k)) for r in rows for k in ("swap_ms", "ready_ms", "rss_kib", "final_kib"))
            or any(r["swap_ms"] > r["ready_ms"] for r in rows)
            or not all(positive(r.get("tab_ms")) for r in rows[:-1])
            or not all(positive(r.get("first_content_ms")) and r["first_content_ms"] <= r["tab_ms"]
                       for r in nav)):
        raise ValueError("invalid frame timing or RSS")
    if not (scroll["recycled"] is True and scroll["frames"] >= 30
            and scroll["scroll_ms"] >= (5000 if quick else 600000)
            and scroll["high"] - scroll["low"] >= 1000 and positive(scroll["p99_ms"])):
        raise ValueError("incomplete scroll")

    def mid(series, field):
        return median(row[field] for row in series)

    values = dict(navigation_ms=mid(nav, "first_content_ms"), startup_ms=mid(empty, "swap_ms"),
                  interactive_ms=mid(empty, "response_ms"), empty_tab_ms=mid(empty, "tab_ms"),
                  large_tab_ms=mid(large, "tab_ms"), rss_delta_kib=scroll["rss_kib"]-mid(empty, "rss_kib"),
                  scroll_p99_ms=scroll["p99_ms"])
    limits = dict(navigation_ms=100, startup_ms=400, interactive_ms=400, empty_tab_ms=120,
                  large_tab_ms=120, rss_delta_kib=61440, scroll_p99_ms=16.7)
    if (report["values"] != values or report["limits"] != limits
            or report["exceeded"] != [k for k in limits if values[k] > limits[k]]):
        raise ValueError("inconsistent Qt benchmark totals, budgets or violations")

    validate_chapter(report, count, empty, large, nav, scroll)


def validate_chapter(report, count, empty, large, nav, scroll):
    small = report["thousand"]
    if len(small) != 2 * count:
        raise ValueError("missing 1k runs")
    starts, moves = small[::2], small[1::2]
    for i, row in enumerate(small):
        if (row["rows"] != 1000 or row["navigation"] is not bool(i % 2)
                or not all(positive(row[k]) for k in ("swap_ms","ready_ms","tab_ms","rss_kib","final_kib"))
                or row["swap_ms"] > row["ready_ms"]):
            raise ValueError("invalid 1k sample")
        if i % 2:
            if not positive(row["first_content_ms"]) or row["first_content_ms"] > row["tab_ms"]:
                raise ValueError("invalid 1k navigation")
        elif not (positive(row["startup_content_ms"]) and
                  row["swap_ms"] <= row["startup_content_ms"] <= row["ready_ms"]):
            raise ValueError("invalid 1k startup")
    huge = report["large_nav"]
    if len(huge) != count:
        raise ValueError("missing 100k navigation")
    for row in huge:
        if (type(row["rows"]) is not int or row["rows"] != 100000 or row["navigation"] is not True
                or not all(positive(row[k]) for k in ("swap_ms","ready_ms","rss_kib","final_kib",
                                                      "tab_ms","first_content_ms"))
                or row["swap_ms"] > row["ready_ms"] or row["first_content_ms"] > row["tab_ms"]):
            raise ValueError("invalid 100k navigation")
    for row in report["samples"] + small + huge:
        if (type(row["quit_requested_ns"]) is not int or type(row["exit_observed_ns"]) is not int
                or not 0 < row["quit_requested_ns"] < row["exit_observed_ns"]):
            raise ValueError("invalid process exit")
    if (type(scroll["scroll_cpu_ns"]) is not int or scroll["scroll_cpu_ns"] <= 0
            or type(scroll["longest_gap_ns"]) is not int
            or not 0 < scroll["longest_gap_ns"] <= scroll["scroll_ms"] * 1e6
            or scroll["p99_saturated"] is not False):
        raise ValueError("invalid scroll measurement")

    def mid(series, key):
        return median(row[key] for row in series)

    expected = {
        "Старт до первого кадра": (mid(empty,"swap_ms"),400,"мс"),
        "Старт до первого содержимого каталога (1 000 записей)": (mid(starts,"startup_content_ms"),500,"мс"),
        "Новая вкладка": (max(mid(group,"tab_ms") for group in (empty,large,starts)),120,"мс"),
        "Завершение процесса": (median(r["exit_observed_ns"]-r["quit_requested_ns"] for r in empty)/1e9,2,"с"),
        "1 000 записей, до первого кадра с содержимым": (mid(moves,"first_content_ms"),100,"мс"),
        "10 000 записей, до первого кадра с содержимым": (mid(nav,"first_content_ms"),100,"мс"),
        "10 000 записей, полный листинг в модель": (mid(nav,"tab_ms"),250,"мс"),
        "100 000 записей, полный листинг": (mid(huge,"tab_ms"),700,"мс"),
        "Скролл 100 000 строк": (scroll["p99_ms"],16.7,"мс"),
        "Базовый RSS (пустое окно)": (mid(empty,"rss_kib")/1024,90,"МиБ"),
        "RSS на 100 000 записей (list view)": (scroll["rss_kib"]/1024,150,"МиБ"),
        "Прокрутка списка": (100*scroll["scroll_cpu_ns"]/(scroll["scroll_ms"]*1e6),15,"% CPU одного ядра"),
    }
    if report["chapter_four"].keys() != expected.keys():
        raise ValueError("wrong §4 benchmark names")
    for key, (value, limit, unit) in expected.items():
        row = report["chapter_four"][key]
        over = value > limit
        if key == "Скролл 100 000 строк":
            periods, remainder = divmod(scroll["longest_gap_ns"], 16700000)
            if type(row["missed"]) is not int or row["missed"] != periods - int(not remainder):
                raise ValueError("incorrect missed deadlines")
            over |= scroll["longest_gap_ns"] > 50100000
        if (not positive(row["value"]) or not math.isclose(value, row["value"], rel_tol=1e-12)
                or row["limit"] != limit or row["unit"] != unit
                or row["exceeded"] is not over):
            raise ValueError(f"inconsistent §4 measurement: {key}")


if __name__ == "__main__":
    report = json.loads(Path(sys.argv[1]).read_text())
    validate(report, quick=False)
    print("### §4 · Offscreen software diagnostics (not release acceptance)\n")
    print("| Benchmark | Value | Limit | Unit | Over budget |")
    print("|---|---:|---:|---|---|")
    for name, row in report["chapter_four"].items():
        if "missed" in row:
            name += f" (estimated missed deadlines: {row['missed']})"
        print(f'| {name} | {row["value"]:.3f} | {row["limit"]} | {row["unit"]} | {row["exceeded"]} |')


def validate_actions(report, *, quick):
    n = 1 if quick else 30
    rows = report["samples_ns"]
    if report["profile"] != "offscreen-software" or len(rows) != 2*n:
        raise ValueError("wrong action profile or sample count")
    for i, row in enumerate(rows):
        if (row["rows"] != (10000 if i < n else 100000)
                or not all(type(v) is int and v > 0 for v in row.values())):
            raise ValueError("invalid action measurements")
        if i >= n and not row["before_remove"] <= row["after_remove"] <= row["filter"]:
            raise ValueError("invalid removal timing")

    def ms(key, large=False):
        group = rows[n:] if large else rows[:n]
        return median(row[key] for row in group) / 1e6

    expected = {
        "Смена режима вида (list ↔ icons) на 10 000": (max(ms("icons"), ms("list")), 200, "мс"),
        "Начало inline-переименования": (ms("rename"), 30, "мс"),
        "Открытие контекстного меню": (ms("menu"), 50, "мс"),
        "Открытие диалога свойств": (ms("properties"), 80, "мс"),
        "Время вызова `data()`": (median(row["data"] for row in rows[:n])/1000, 1, "мкс (медиана)"),
        "Фильтр текущего каталога (100k)": (ms("filter", True), 50, "мс"),
        "Type-ahead (100k)": (ms("typeahead", True), 50, "мс"),
        "Фильтрация 100 000 (type-ahead)": (max(ms("typeahead", True), ms("extend", True)), 50, "мс на нажатие"),
        "Закрытие окна": (ms("close", True), 50, "мс"),
    }
    if expected.keys() != report["results"].keys():
        raise ValueError("missing action budget")
    for key, (value, limit, unit) in expected.items():
        result = report["results"][key]
        if (not positive(result["value"]) or result["value"] != value or result["limit"] != limit
                or result["unit"] != unit or result["exceeded"] is not (value > limit)):
            raise ValueError(f"invalid action result: {key}")


def validate_warm(report):
    """Distinguish same-directory tabs, fresh navigation and renderer fallback."""
    quick = report["quick"]
    profile = report["profile"]
    if (type(quick) is not bool or report["reference"] is not False
            or profile not in ("wayland-opengl", "wayland-software")):
        raise ValueError("unverified Wayland profile")
    n = 3 if quick else 30
    rows = report["samples"]
    members = [(0, False), (10000, False), (10000, True)]
    if len(rows) != n * len(members):
        raise ValueError("incomplete Wayland series")
    if (any(r.get("platform") != "wayland" or not positive(r.get("window_dpr"))
            or not isinstance(r.get("qt_version"), str) or not r["qt_version"] for r in rows)
            or len({(r["window_dpr"], r["qt_version"]) for r in rows}) != 1):
        raise ValueError("inconsistent Wayland window scale or Qt version")
    warmups = report.get("warmups")
    if (not isinstance(warmups, list) or len(warmups) != len(members)
            or not re.fullmatch("[0-9a-f]{64}", report.get("binary_sha256", ""))):
        raise ValueError("missing warmup or build identity")
    previous = 0
    groups = []
    for i, (size, nav) in enumerate(members):
        warm = warmups[i]
        if (warm["rows"] != size or warm["navigation"] is not nav
                or type(warm["start_ns"]) is not int or type(warm["end_ns"]) is not int
                or warm["start_ns"] <= previous or warm["end_ns"] - warm["start_ns"] < 3_000_000_000):
            raise ValueError("invalid warmup interval")
        previous = warm["end_ns"]
        group = rows[n*i:n*(i+1)]
        groups.append(group)
        for row in group:
            stamps = [row.get(k) for k in ("exec_ns", "first_swap_ns", "quit_requested_ns", "exit_observed_ns")]
            if (not all(type(t) is int for t in stamps)
                    or not previous < stamps[0] < stamps[1] < stamps[2] < stamps[3]
                    or (stamps[1] - stamps[0]) / 1e6 != row["swap_ms"]):
                raise ValueError("invalid startup timeline")
            previous = stamps[3]
            if size == 0:
                check_response(row)
                issued, response = row.get("input_ns"), row.get("response_ns")
                if (type(issued) is not int or type(response) is not int
                        or not stamps[1] <= issued < response < stamps[2]
                        or (issued - stamps[0]) / 1e6 != row["input_ms"]
                        or (response - stamps[0]) / 1e6 != row["response_ms"]):
                    raise ValueError("invalid input timeline")
            if (type(row.get("rows")) is not int or row["rows"] != size or row["navigation"] is not nav
                    or row["graphics_api"] != profile.removeprefix("wayland-")
                    or not all(positive(row.get(k)) for k in ("swap_ms", "ready_ms", "tab_ms"))
                    or row["swap_ms"] > row["ready_ms"]
                    or (nav and (not positive(row.get("first_content_ms"))
                                 or row["first_content_ms"] > row["tab_ms"]))):
                raise ValueError("invalid Wayland frame or renderer")
            if not all(type(row.get(k)) is int and row[k] > 0 for k in ("rss_kib", "final_kib")):
                raise ValueError("invalid Wayland RSS")
            if nav:
                times = row.get("batch_ms", [])
                if (not isinstance(times, list) or len(times) != 10 or not all(positive(t) for t in times)
                        or times[0] > row["first_content_ms"] or times[-1] > row["tab_ms"]
                        or any(b-a < 16 for a,b in zip(times,times[1:]))):
                    raise ValueError("missing, early or late navigation batch")
    if profile == "wayland-opengl":
        renderers = {row["gl_renderer"] for row in rows}
        if len(renderers) != 1 or not next(iter(renderers)).strip():
            raise ValueError("unknown or inconsistent OpenGL renderer")
    values = {key: median(r[field] for r in groups[index]) for key, index, field in (
        ("startup_ms", 0, "swap_ms"), ("interactive_ms", 0, "response_ms"),
        ("empty_tab_ms", 0, "tab_ms"), ("large_tab_ms", 1, "tab_ms"),
        ("navigation_first_ms", 2, "first_content_ms"), ("navigation_full_ms", 2, "tab_ms"))}
    if values != report["values"] or not all(positive(v) for v in report["values"].values()):
        raise ValueError("incorrect warm summary")
    limits = dict(startup_ms=400, interactive_ms=400, empty_tab_ms=120, large_tab_ms=120)
    if report["exceeded"] != sorted(k for k in limits if values[k] > limits[k]):
        raise ValueError("hidden warm budget failure")
