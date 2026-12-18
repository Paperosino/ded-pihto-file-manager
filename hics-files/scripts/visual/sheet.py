"""Offline inspection page for component comparisons. No automatic approval."""
from pathlib import Path
import html
import json
import sys


def write(folder):
    folder=Path(folder)
    report=json.loads((folder/"diff/report.json").read_text())
    page=['''<!doctype html><html lang="ru"><meta charset="utf-8">
<title>HICS · Визуальная приёмка</title>
<style>body{background:#211b20;color:#ffeeef;font:16px system-ui;margin:32px}
button{color:#48152e;background:#ffd9e3;border:none;border-radius:20px;padding:12px}
a{color:#ffc4df}section{display:grid;grid-template-columns:repeat(3,minmax(0,1fr));gap:10px}
img{width:100%}summary{cursor:pointer;padding:12px}details{margin:12px 0;border-radius:18px;background:#32282e}
strong{color:#ffc958}pre{white-space:pre-wrap;overflow-wrap:anywhere}</style>
<h1>HICS Files · Сравнение кадров</h1>
<p>Нажмите на изображение, чтобы открыть его в исходном размере. Подсветка показывает отличия от базы. Подпись ревьюера проверяется отдельно.</p>
<button onclick="document.querySelectorAll('details').forEach(x=>x.open=true)">Развернуть все</button>''']
    summary=json.loads((folder/"summary.json").read_text())
    policy = summary.get("policy", {})
    if policy.get("mode") == "development" and policy.get("reference") == "UNREVIEWED":
        page.append("<p>Development · Эталон отсутствует. Подпись и перезапуск не нужны. Проверьте кадры и результаты сценариев.</p>")
    page.append("<pre>"+html.escape(json.dumps({k:v for k,v in summary.items() if k!="differences"},indent=2,ensure_ascii=False))+"</pre>")
    for name,r in sorted(report.items(),key=lambda x:not bool(x[1]["error"])):
        label=html.escape(name)
        delta=f'ΔE OK max {r.get("delta_e_ok_max",0):.2f} · {r.get("changed",0)} px'
        status="<strong>Изменение</strong>" if r["error"] else "В пределах порога"
        page.append(f'<details><summary>{status} · {label} · {delta}</summary><section>')
        for path,title in (("base","База"),("candidate","Кандидат"),("diff","Разница")):
            url=f"{path}/{label}"
            if (folder/path/name).is_file():
                page.append(f'<div>{title}<a href="{url}"><img loading="lazy" src="{url}" alt="{title}"></a></div>')
            else:
                page.append(f'<div>{title} отсутствует</div>')
        page.append("</section></details>")
    (folder/"index.html").write_text("\n".join(page)+"</html>")


if __name__=="__main__":
    write(sys.argv[1])
