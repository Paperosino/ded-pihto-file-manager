"""Chapter 19 probes. Keep budget strings independent of runtime spec parsing."""
import math
import os
import re
import subprocess

MIB = 1024**2
RULES = {
    "Новое окно": ("window", "≤ 120 мс", 120),
    "Открытие Miller columns, 3 уровня": ("columns", "≤ 150 мс", 150),
    "Создание делегата строки": ("delegate", "≤ 100 мкс", 100),
    "Копирование на btrfs с reflink": ("reflink", "≤ 1 с на 1 000 файлов", 1000),
    "Отмена": ("cancel", "≤ 1 с", 1000),
    "Undo rename": ("undo", "≤ 100 мс", 100),
    "Миниатюра из L2-кэша": ("caches", "≤ 2 мс", 2),
    "Миниатюра из freedesktop-кэша (PNG)": ("caches", "≤ 8 мс", 8),
    "Генерация: JPEG 12 Мп": ("jpg", "≤ 80 мс", 80),
    "Генерация: RAW 24 Мп": ("dng", "≤ 400 мс", 400),
    "Генерация: видео (первый кадр)": ("mp4", "≤ 300 мс", 300),
    "Генерация: PDF 1 страница": ("pdf", "≤ 200 мс", 200),
    "Генерация: SVG": ("svg", "≤ 50 мс", 50),
    "Пропускная способность генерации (4 потока)": ("throughput", "≥ 15 миниатюр/с для JPEG 12 Мп", 15),
    "Первичная индексация 100 000 файлов": ("index", "≤ 3 мин, не более 25 % CPU", 180),
    "Инкрементальное обновление (1 файл)": ("index", "≤ 5 мс", 5),
    "Кэш миниатюр в памяти": ("thumb-memory", "≤ 192 МиБ (дефолт `thumbs.memory_budget_mib`, см. [10](10-thumbnails-and-preview.md) §7)", 192),
    "Кэш атрибутов": ("attributes", "≤ 32 МиБ", 32),
    "Кэш иконок": ("icons", "≤ 16 МиБ", 16),
    "Память на операцию копирования": ("memory", "≤ 4 МиБ + 256 КиБ × in-flight", 4.25),
    "Дисковый кэш миниатюр": ("disk", "≤ 512 МиБ (настраивается)", 512),
    "Простой в покое (нет фоновых задач)": ("rest", "≤ 0.3 % CPU, 0 wakeup/с", 0.3),
    "Открытое окно с листингом, простой": ("idle", "≤ 1 % CPU", 1),
}


def outcome(name, value, unit, **details):
    route, _, limit = RULES[name]
    if type(value) not in (int, float) or not math.isfinite(value) or value < 0:
        raise ValueError(f"invalid {name} reading")
    if value == 0 and route not in {"rest", "idle", "memory"}:
        raise ValueError(f"empty {name} reading")
    failed = value < limit if route == "throughput" else value > limit
    if route == "index" and unit == "с":
        cpu = details["cpu_percent"]
        if not math.isfinite(cpu) or cpu < 0:
            raise ValueError("invalid index CPU")
        failed |= cpu > 25
    if route == "rest":
        failed |= details["wakeups"] != 0
    return dict(value=value, unit=unit, limit=limit, exceeded=failed, **details)


def number(log, pattern):
    hits = re.findall("^" + pattern + "$", log, re.M)
    if len(hits) != 1:
        raise ValueError(f"missing or duplicate measurement {pattern}: {log[-300:]}")
    return int(hits[0])


def measure(route, target, work):
    names = [name for name, row in RULES.items() if row[0] == route]
    first = names[0]
    examples = target / "debug/examples"
    env = dict(os.environ, TMPDIR=str(work))
    def example(name, *args):
        return subprocess.check_output([examples / name, *args], text=True, env=env,
                                       cwd=work, timeout=600)
    def single(value, unit, **details):
        return {first: outcome(first, value, unit, **details)}
    if route in {"window", "columns", "delegate", "rest", "idle", "icons"}:
        import chapter_ui
        binary = target / "debug/hics-fm-app"
        if route == "window":
            timings = {}
            for count in (0, 10000):
                folder = work / str(count)
                folder.mkdir()
                result = chapter_ui.measure(route, binary, folder, entries=count, probe=work / "probe.so")
                timings[str(count)] = result["ns"]
            return single(max(timings.values()) / 1e6, "мс", ready_ns=timings)
        row = chapter_ui.measure(route, binary, work)
        if route == "columns" and row["levels"] != 3:
            raise ValueError("three populated columns required")
        if route == "delegate":
            if row["count"] < 10:
                raise ValueError(f"no new delegate cohort: {row}")
            return single(row["ns"] / row["count"] / 1000, "мкс", count=row["count"])
        if route in {"rest", "idle"}:
            if row["duration"] < 9_900_000_000 or row["wakeups"] < 0:
                raise ValueError("invalid idle interval")
            return single(row["cpu_us"] * 100000 / row["duration"], "% CPU",
                          wakeups=row["wakeups"], duration_ns=row["duration"])
        if route == "icons":
            return single(row["bytes"] / MIB, "МиБ", capacity=row["capacity"])
        return single(row["ns"] / 1e6, "мс")
    if route in {"jpg", "mp4", "dng", "pdf", "svg", "throughput"}:
        import chapter_media
        return single(chapter_media.measure(route, target, work),
                      "миниатюр/с" if route == "throughput" else "мс")
    if route == "caches":
        from PIL import Image
        image = Image.effect_noise((256, 256), 45).convert("RGB")
        image.save(work / "fixture.png")
        image.save(work / "fixture.webp")
        log = example("cache_latency")
        return {name: outcome(name, number(log, key + r" (\d+)") / 1e6, "мс", percentile=99)
                for name, key in zip(names, ["l2", "png"], strict=True)}
    if route == "index":
        home = work / "home"
        home.mkdir()
        (home / ".chapter-index").touch()
        env.update(HOME=str(home), XDG_CACHE_HOME=str(work / "cache"),
                   XDG_DATA_HOME=str(work / "data"), XDG_CONFIG_HOME=str(work / "config"))
        log = example("chapter_index")
        seconds = number(log, r"initial (\d+) ticks=\d+") / 1e9
        ticks = number(log, r"initial \d+ ticks=(\d+)")
        cpu = 100 * ticks / os.sysconf("SC_CLK_TCK") / seconds
        return {first: outcome(first, seconds, "с", cpu_percent=cpu),
                names[1]: outcome(names[1], number(log, r"update (\d+) visited=\d+") / 1e6,
                                  "мс", visited=number(log, r"update \d+ visited=(\d+)"))}
    if route in {"disk", "thumb-memory"}:
        crate, test, field = (
            ("meta", "thumbs::tests::budget_rejects_outliers_and_preserves_endpoints", "disk_bytes")
            if route == "disk" else ("qt", "preview::schedule::tests::chapter_memory_pressure", "memory_mib"))
        log = subprocess.check_output(["cargo", "test", "--offline", "--locked", "-p",
                                       "hics-fm-" + crate, "--lib", test, "--", "--exact", "--nocapture"],
                                      env=env, text=True, stderr=subprocess.STDOUT, timeout=1200)
        if "1 passed; 0 failed" not in log:
            raise ValueError(f"missing {test}")
        limit = number(log, "CHAPTER " + field + r"=(\d+)")
        if route == "disk":
            from PIL import Image
            Image.effect_noise((256, 256), 45).convert("RGB").save(work / "fixture.webp")
            retained = number(example("cache_latency", str(limit)), r"retained (\d+)")
            return single(retained / MIB, "МиБ", capacity=limit)
        return single(limit, "МиБ")
    if route == "attributes":
        env.pop("HICS_FM_VIEW_CACHE_MIB", None)
        return single(number(example("attribute_pressure"), r"attributes (\d+)") / MIB, "МиБ")
    if route == "reflink" and subprocess.check_output(
            ["findmnt", "-n", "-o", "FSTYPE", "-T", work], text=True).strip() != "btrfs":
        raise ValueError("reflink fixture requires Btrfs")
    raw = number(example("chapter_ops", route), route + r" (\d+)")
    if route == "memory":
        return single(raw / MIB, "МиБ", inflight=1)
    return single(raw / 1e6, "мс")


def audit(text, *, required=RULES.keys(), archived=False):
    """Require one well-formed measurement per name, including over-budget values."""
    import json
    units = {"throughput": "миниатюр/с", "idle": "% CPU", "rest": "% CPU", "delegate": "мкс"}
    units.update(dict.fromkeys(("thumb-memory", "attributes", "memory", "disk", "icons"), "МиБ"))
    seen = set()
    for line in text.splitlines():
        if not line.startswith("MEASURE "):
            continue
        row = json.loads(line.removeprefix("MEASURE "))
        name = row.pop("name")
        if name in seen or name not in RULES:
            raise ValueError(f"duplicate or unknown sample {name}")
        seen.add(name)
        route, budget, limit = RULES[name]
        unit = "с" if route == "index" and limit == 180 else units.get(route, "мс")
        if row.pop("budget") != budget or row.pop("route") != route:
            raise ValueError(f"wrong route for {name}")
        if route == "window" and not archived:
            times = row.get("ready_ns")
            if (not isinstance(times, dict) or times.keys() != {"0", "10000"}
                    or any(type(t) is not int or t <= 0 for t in times.values())
                    or row["value"] != max(times.values()) / 1e6):
                raise ValueError("inconsistent window measurements")
        details = {k: v for k, v in row.items() if k not in ("unit", "limit", "value", "exceeded")}
        if type(row["exceeded"]) is not bool or row != outcome(name, row["value"], unit, **details):
            raise ValueError(f"invalid benchmark verdict for {name}")
    if seen != required:
        raise ValueError(f"missing or extra samples: {required ^ seen}")
