# Проверка с Orca перед выпуском

Проверка обязательна для каждого кандидата в релиз. Ответственный за выпуск
прикладывает к задаче релиза заполненный протокол. Отсутствие результата,
пропущенный шаг или расхождение блокируют отметку о приёмке доступности.
Основание — [раздел 5.3 спецификации](../spec/21-accessibility-i18n.md).

## Подготовка

Для пункта 22 [приёмки релиза](RELEASE.md) (REQ-A11Y-042) используйте
отдельную учётную запись в Wayland с русской локалью и работающей Orca.
Домашний каталог и корзина должны находиться на одном диске. Отключите
восстановление вкладок, выберите список и сортировку по имени по возрастанию.
Закройте приложение. Подготовьте пустые каталоги в этом профиле в день прогона.
Скрипт не очищает старую фикстуру. Если каталоги заняты, нужен свежий профиль.

```bash
python3 - <<'PY'
import os
from datetime import datetime, timedelta
from pathlib import Path
from io import BytesIO
from zipfile import ZipFile

home = Path.home()
docs, dest = home / "Documents", home / "tmp"
trash = Path(os.getenv("XDG_DATA_HOME") or home / ".local/share") / "Trash"
files, info = trash / "files", trash / "info"
for folder in (docs, dest, files, info):
    folder.mkdir(mode=0o700, parents=True, exist_ok=True)
    if folder.is_symlink() or any(folder.iterdir()):
        raise SystemExit(f"Нужен пустой каталог: {folder}")

report = docs / "Отчёт.docx"
def document(padding):
    data = BytesIO()
    with ZipFile(data, "w") as z:
        z.writestr("[Content_Types].xml", '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>')
        z.writestr("_rels/.rels", '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>')
        z.writestr("word/document.xml", '<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p/></w:body></w:document>' + ' ' * padding)
    return data.getvalue()

report.write_bytes(document(1_234_567 - len(document(0))))
if report.stat().st_size != 1_234_567:
    raise SystemExit(f"Неверный размер отчёта: {report.stat().st_size}")
now = datetime.now()
stamp = (now - timedelta(days=1)).timestamp()
os.utime(report, (stamp, stamp))
for n in range(1, 42):
    (docs / f"Тест-{n:02}.txt").write_text(f"{n}\n")
for name in ("control-a.txt", "control-b.txt"):
    (files / name).write_text(name)
    (info / (name + ".trashinfo")).write_text(
        f"[Trash Info]\nPath={(home / name).as_uri()[7:]}\nDeletionDate={now:%Y-%m-%dT%H:%M:%S}\n")
PY
```

Два контрольных файла нужны для шага 12. При пустой исходной корзине
успешная отмена оставила бы ноль объектов. Проходите все шаги без мыши
и визуального контроля. Второй участник молча сверяет диск и журнал
после шагов 9–12 до следующего действия. Не подсказывайте проверяющему.


Нормативная последовательность: по §3.3, §4 и §15 главы 14 после входа в
каталог курсор стоит на первом элементе, стрелка `↓` сдвигает на единицу,
а движение стрелками заменяет выделение текущей строкой; `Ctrl+Space`
переключает выделение текущего элемента. По решению владельца от
28.12.2026 шаги 3–6 приведены к этой модели: шаг 3 озвучивает второй
файл, шаг 5 сначала снимает выделение `Ctrl+Shift+Space`, затем включает
текущую строку `Ctrl+Space`; K-02 использует `Down` ×4. Та же модель
проверяется в `qa/keyboard/arrival.sh`, `qa/keyboard/speech.sh` и
`scripts/test-virtual-rows.py`.

## Протокол

Указать Git SHA, версию сборки, Qt, Orca, композитор, локаль, дату, проверяющего.
Для каждого шага записать услышанное, результат PASS / FAIL / BLOCKED
и ссылку на задачу для каждого расхождения. Исключить имена реальных файлов.

| Шаг | Действие | Что проверять |
|---|---|---|
| 1 | Запустить `QT_ACCESSIBILITY=1 HICS_FM_UI_LANGUAGE=ru "$app"`, где `app` — путь к проверяемому hics-fm-app | Назван заголовок окна приложения (в ru-локали продукта — «Дед Пихто — Файлы»; в §5.3 приведён пример «HICS Files, окно») |
| 2 | Ctrl+L, ~/Documents, Enter | Один раз названы папка, 42 объекта и сортировка (имя папки зависит от локали XDG: Documents/Документы) |
| 3 | ↓ один раз | первый файл уже под курсором; ↓ переводит на «Тест-01.txt», «2 из 42», тип, размер и дату без повторов |
| 4 | Три раза быстро нажать ↓ | Не более одного сообщения о перемещении, курсор на Тест-04.txt |
| 5 | Ctrl+Shift+Space, затем Ctrl+Space | Выделение сброшено, затем «Выделено, 1 выбрано» |
| 6 | Shift+↓ | Объявлены два выделенных элемента |
| 7 | Ctrl+C | Подтверждение копирования двух элементов |
| 8 | Ctrl+L, ~/tmp, Enter, Ctrl+V | Начало копирования двух объектов |
| 9 | Дождаться окончания | Объявлено завершение копирования двух файлов. В tmp только Тест-04.txt и Тест-05.txt с исходным содержимым |
| 10 | Delete над вставленной парой | Озвучены перенос в корзину и подсказка Ctrl+Z. В tmp пусто, в корзине четыре файла |
| 11 | Ctrl+Z | «Из корзины восстановлено 2 объекта» (смысл: отменено, 2 файла восстановлены). В tmp та же пара, что в шаге 9 |
| 12 | F6 до панели мест, ↓ до корзины, Enter | «Корзина. 2 записи». Остались только control-a.txt и control-b.txt с соответствующими .trashinfo |

Если перед Delete не подтверждено выделение именно вставленной пары,
остановитесь и зафиксируйте причину. Не исправляйте выделение вручную.
Если одно Ctrl+Z восстановило лишь один файл, отметьте FAIL на шаге 11.
Проверяйте исходные 42 объекта на сохранность. Для PASS нужны все 12
успешных шагов на одном SHA без вспомогательных действий. Невыполненные
шаги получают BLOCKED. Приложите протокол к пункту 22 по HTTPS.

Автоматический стенд `qa/a11y/orca-live.py` (этап приёмки `script:a11y-orca`)
повторяет те же 12 шагов с реальной Orca и AT-SPI2 в изолированном headless
Wayland-сеансе. Speech Dispatcher заменён записывающим клиентом, поэтому
проверяется фактическая речь Orca без звукового устройства; стенд формирует
`protocol.json`. `scripts/test-accessible-rows.sh` отдельно проверяет интерфейс
Qt в двух локалях. Ручной протокол этого документа заполняет ответственный за
выпуск на релизном кандидате и прикладывает его к пункту 22.
