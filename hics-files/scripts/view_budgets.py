"""Named §4 diagnostics. Offscreen software timing never certifies a release."""
from pathlib import Path
import math
from statistics import median

SPEC = Path(__file__).resolve().parents[1] / "docs/spec/19-performance.md"
# Name, measured unit and exact wording of the budget. Reject spec drift.
BUDGETS = {
    "Старт до первого кадра": (400, "мс"),
    "Старт до первого содержимого каталога (1 000 записей)": (500, "мс"),
    "Новая вкладка": (120, "мс"),
    "Завершение процесса": (2, "с"),
    "1 000 записей, до первого кадра с содержимым": (100, "мс"),
    "10 000 записей, до первого кадра с содержимым": (100, "мс"),
    "10 000 записей, полный листинг в модель": (250, "мс"),
    "100 000 записей, полный листинг": (700, "мс"),
    "Базовый RSS (пустое окно)": (90, "МиБ"),
    "RSS на 100 000 записей (list view)": (150, "МиБ"),
    "Прокрутка списка": (15, "% CPU одного ядра"),
}


ACTIONS = {
    "Смена режима вида (list ↔ icons) на 10 000": (200, "мс", ("icons", "list")),
    "Начало inline-переименования": (30, "мс", ("rename",)),
    "Открытие контекстного меню": (50, "мс", ("menu",)),
    "Открытие диалога свойств": (80, "мс", ("properties",)),
    "Время вызова `data()`": (1, "мкс (медиана)", ("data",)),
    "Фильтр текущего каталога (100k)": (50, "мс", ("filter",)),
    "Type-ahead (100k)": (50, "мс", ("typeahead",)),
    "Фильтрация 100 000 (type-ahead)": (50, "мс на нажатие", ("typeahead", "extend")),
    "Закрытие окна": (50, "мс", ("close",)),
}

SCROLL = "Скролл 100 000 строк"
BATCH = "5 000 × 4 КиБ, батч, без UI"
F5 = "5 000 × 4 КиБ, полный пайплайн с прогрессом"
SORT = "Сортировка 100 000 записей"
CPU = {SORT: (120, "мс")}
COPY = {BATCH: (120, "мс"), F5: (250, "мс")}


def sort_result(results):
    from perf_gate import SORT_KEYS, summarize
    inventory(SPEC.read_text())
    medians = []
    for key in SORT_KEYS:
        row = results[key]
        if (not isinstance(row, dict) or type(row.get("samples_ns")) is not list
                or summarize(row["samples_ns"]) != row):
            raise ValueError(f"inconsistent sorting series: {key}")
        medians.append(row["median_ns"])
    limit = CPU[SORT][0]
    return dict(name=SORT, worst_ms=max(medians)/1e6, limit=limit,
                exceeded=max(medians) > limit*1_000_000)


def batch_result(sample):
    inventory(SPEC.read_text())
    if (sample["mode"] != "verify" or sample["name"] != "many-small"
            or any(type(sample[k]["runs"]) is not int or sample[k]["runs"] != 1 for k in ("vfs","cp"))):
        raise ValueError("unexpected copy mode or sample count")
    if [sample[k] for k in ("seed", "files", "bytes")] != [87, 5000, 20480000]:
        raise ValueError("wrong copy tree")
    series = [sample[k]["samples_ns"] for k in ("vfs", "cp")]
    if any(type(s) is not list or len(s) != 1 or type(s[0]) is not int or s[0] <= 0 for s in series):
        raise ValueError("expected one positive timing per backend")
    (vfs,), (cp,) = series
    batches = sample.get("vfs_batches")
    expected = dict(ns=vfs, windows=79, items=5000, fallback=0)
    if batches != [expected] or any(type(v) is not int for v in batches[0].values()):
        raise ValueError("unverified batch path or per-file fallback")
    return dict(name=BATCH, vfs_ns=vfs, cp_ns=cp,
                absolute_miss=vfs > COPY[BATCH][0] * 1_000_000, relative_miss=2*vfs > 3*cp)


def inventory(text):
    section = text.split("## 4. Бюджеты\n", 1)[1].split("\n## 5.", 1)[0]
    rows = {}
    for line in section.splitlines():
        if line.startswith("| "):
            name, budget, *_ = [col.strip() for col in line.strip("|").split("|")]
            if budget == "Бюджет":
                continue
            if not name or not budget or name in rows:
                raise ValueError(f"duplicate or empty metric: {name}")
            rows[name] = budget
    for name, (limit, unit) in (BUDGETS | COPY | CPU).items():
        if rows.get(name) != f"≤ {limit} {unit}":
            raise ValueError(f"§4 budget missing or changed: {name}")
    for name, (limit, unit, _) in ACTIONS.items():
        if rows.get(name) != f"≤ {limit} {unit}":
            raise ValueError(f"§4 action budget missing or changed: {name}")
    if rows.get(SCROLL) != "p99 кадра ≤ 16.7 мс, 0 пропущенных кадров подряд > 2":
        raise ValueError("§4 scroll budget changed")
    return rows


def chapter_four(samples, thousand, hundred, *, quick):
    inventory(SPEC.read_text())
    n = 1 if quick else 30
    if len(hundred) != n or len(thousand) != 2*n or len(samples) != 3*n+1:
        raise ValueError("incomplete directory series")
    groups = [(samples[:n], 0, False), (thousand[::2], 1000, False),
              (thousand[1::2], 1000, True), (samples[n:-1:2], 10000, False),
              (samples[n+1:-1:2], 10000, True), ([samples[-1]], 100000, False),
              (hundred, 100000, True)]

    def valid(value):
        return type(value) in (float, int) and math.isfinite(value) and value > 0

    for series, count, navigation in groups:
        for row in series:
            if (type(row["rows"]) is not int or row["rows"] != count
                    or row["navigation"] is not navigation
                    or not all(valid(row[k]) for k in ("swap_ms","ready_ms","rss_kib","final_kib"))
                    or row["swap_ms"] > row["ready_ms"]
                    or ((count < 100000 or navigation) and not valid(row["tab_ms"]))):
                raise ValueError("wrong directory sample")
            if navigation and not (valid(row["first_content_ms"]) and row["first_content_ms"] <= row["tab_ms"]):
                raise ValueError("invalid first navigation frame")
            if count == 1000 and not navigation and not (
                    valid(row["startup_content_ms"]) and row["swap_ms"] <= row["startup_content_ms"] <= row["ready_ms"]):
                raise ValueError("invalid first startup frame")
            start, end = row["quit_requested_ns"], row["exit_observed_ns"]
            if type(start) is not int or type(end) is not int or not 0 < start < end:
                raise ValueError("invalid shutdown interval")
    empty, small, small_nav, large, large_nav, _, huge_nav = [s for s, _, _ in groups]
    scroll = samples[-1]
    if not all(valid(scroll[k]) for k in ("scroll_ms","scroll_cpu_ns","longest_gap_ns")):
        raise ValueError("invalid scroll counters")
    if scroll["longest_gap_ns"] > scroll["scroll_ms"] * 1e6:
        raise ValueError("frame interval exceeds scroll time")

    def mid(series, key):
        return median(row[key] for row in series)

    values = [mid(empty,"swap_ms"), mid(small,"startup_content_ms"),
              max(mid(series,"tab_ms") for series in (empty,small,large)),
              median((r["exit_observed_ns"]-r["quit_requested_ns"])/1e9 for r in empty),
              mid(small_nav,"first_content_ms"), mid(large_nav,"first_content_ms"),
              mid(large_nav,"tab_ms"), mid(huge_nav,"tab_ms"), mid(empty,"rss_kib")/1024,
              scroll["rss_kib"]/1024, scroll["scroll_cpu_ns"]/scroll["scroll_ms"]/10000]
    result = {name: dict(value=value, limit=limit, unit=unit, exceeded=value > limit)
            for (name,(limit,unit)),value in zip(BUDGETS.items(), values, strict=True)}
    # Offscreen estimate only. A swap exactly on a deadline is on time.
    missed = (scroll["longest_gap_ns"] - 1) // 16_700_000
    if not valid(scroll["p99_ms"]) or scroll["p99_saturated"] is not False:
        raise ValueError("invalid p99")
    result[SCROLL] = dict(value=scroll["p99_ms"], limit=16.7, unit="мс",
                          missed=missed, exceeded=scroll["p99_ms"] > 16.7 or missed > 2)
    return result


if __name__ == "__main__":
    rows = inventory(SPEC.read_text())
    print(f"§4: {len(BUDGETS)+len(ACTIONS)+1} named Qt diagnostics / {len(rows)} budgets")
    for name, budget in rows.items():
        print("Qt" if name in BUDGETS or name in ACTIONS or name == SCROLL else "copy" if name in COPY else "CPU" if name in CPU else "outside diagnostics", name, budget)
