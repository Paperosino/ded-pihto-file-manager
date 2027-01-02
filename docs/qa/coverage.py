"""From the DPFM repository root run python3 docs/qa/coverage.py REQ-... or --features."""
import json
from pathlib import Path
import re
import sys
from functools import lru_cache

docs = Path("docs")
qa = docs/"qa"
impl = docs/"implementation"

@lru_cache(None)
def lines(path):
    return Path(path).read_text().splitlines()

def features():
    spec = (docs/"spec/01-competitive-analysis.md").read_text().split("## 4. Сводная")[1].split("## 5.")[0]
    rows = re.findall(r"^\| (\d+) \| (.*?) \|",spec,re.M)
    steps = lines(qa/"feature-steps.txt")
    if len(rows) != 80 or len(set(steps)) != len(rows):
        raise ValueError("review competitive matrix coverage")
    for n, ((number, title), step) in enumerate(zip(rows,steps,strict=True), 1):
        prefix = f"{n}. {title} — "
        if str(n)!=number or not step.startswith(prefix) or len(step[len(prefix):])<24:
            raise ValueError(f"review UI step {n}")
    return steps

def manual(row):
    key = row["id"]
    source = row["source"]
    n = row["line"]
    text = lines(source)[n-1]
    if key not in text:
        if key == "REQ-OPS-130" and "REQ-OPS-944" in text:
            return ["Сравните строку 622 главы 07 с историей спецификации. Пока исходный пункт отсутствует, фиксируйте BLOCKED. Не использовать проверку OPS-944."]
        raise ValueError(f"stale source for {key}")
    fields = [f.strip() for f in text.strip("|").split("|")]
    out = [f"{source}#L{n}", text]
    matrix = impl/"audits/criteria"/(key+".json")
    if matrix.exists():
        for item in json.loads(matrix.read_text())["criteria"]:
            out.append(" → ".join(str(item[x]) for x in ("condition","route","expected","check","reason") if item.get(x)))
    if len(fields)>4 and fields[-1] not in ("—",""):
        out.append("Выполните проверку из таблицы — "+fields[-1])
    out.append("Откройте указанный раздел и воспроизведите его условия в чистом профиле. "
               "Сохраните исходное состояние, наблюдаемый результат и контроль с нарушенным условием. "
               "Для запрета убедитесь в отсутствии побочного эффекта. Для порога приложите измерение в единицах строки. "
               "Сопоставьте с каждым условием строки выше. При нехватке стенда отметьте BLOCKED.")
    return out

if __name__ == "__main__":
    rows = json.loads((impl/"requirements.json").read_text())["requirements"]
    cases = {r["id"]:manual(r) for r in rows}
    if not cases or len(cases)!=len(rows):
        raise ValueError("empty or duplicate registry")
    steps = features()
    if sys.argv[1:] == ["--check"]:
        print("PASS TEST-181")
        print("PASS TEST-182")
        print(len(steps),"manual scenarios,",len(cases),"requirement cards")
    elif sys.argv[1:] == ["--features"]:
        print(*steps,sep="\n")
    elif len(sys.argv)==2 and sys.argv[1] in cases:
        print(*cases[sys.argv[1]],sep="\n")
    else:
        sys.exit("Specify a REQ identifier, --check or --features")
