# Проект допуска REQ-ENG-065 и REQ-UX-003

Для интегратора, исходная ветка feat/fast29-cancel, код и критерии до
8399901be2a43927a0c477052193a72821152f5f. Требуется единый интеграционный SHA.
Предлагаемые дополнения ниже оставляют текущий статус partial. Удалять
remaining можно только после закрытия открытых проверок на этом SHA.
Старые PASS привязаны к прежним сборкам. Свежих PASS по продукту нет.

## Проект изменений реестра

Внести перечисленные пути дополнительно к имеющимся. Исходные формулировки,
обязательность, номера строк и прежние доказательства сохраняются.

### REQ-ENG-065

Источник docs/spec/29-engineering-guidelines.md, строка 579. Для каждой
долгой операции требуется отдельная проверка остановки на границах шагов.

- implementation_evidence — crates/hics-fm-search/src/{recent,provider,saved,execution,durable}.rs,
  crates/hics-fm-search/src/durable/slot.rs, crates/hics-fm-backend-archive/src/{backend,lib,edit,names,extract}.rs,
  crates/hics-fm-qt/src/{batch_rename,bookmarks,bookmark_import,places,preferences,properties,paste_job,copy_conflicts,copy_controller,copy_job,refresh,report_store,report_pages,trash_model}.rs,
  crates/hics-fm-qt/src/preferences/persistence.rs и crates/hics-fm-qt/src/model/selection.rs.
  Скобки обозначают набор отдельных файлов.
- verification_evidence — docs/implementation/audits/criteria/REQ-ENG-065.json,
  docs/implementation/audits/fast29-cancel.md, scripts/check-cancellation-routes.py,
  scripts/test-cancellation-routes.py и журнал точного прогона каждого probes.
- remaining — Подключить три отменяемых вызова поиска в Qt, проверить каждый
  маршрут инвентаризации, в том числе восемь маршрутов без отдельного теста,
  и подтвердить остановку на границе шага в интеграционной сборке.

### REQ-UX-003

Источник docs/spec/00-vision.md, строка 186. При длительности свыше 200 мс
одновременно требуются видимый прогресс и доступная отмена.

- implementation_evidence — qml/Hics/Files/HicsFileManager.qml,
  qml/Hics/Files/CopyReportDialog.qml, qml/Hics/Files/RecoveryDialog.qml
  (только элемент отчёта), qml/Hics/Files/PropertiesDialog.qml,
  qml/Hics/Files/PlacesSidebar.qml и обработчики из REQ-ENG-065.
- verification_evidence — docs/implementation/audits/criteria/REQ-UX-003.json,
  docs/implementation/audits/fast29-cancel.md, qa/report-cancel/run.sh,
  qa/report-cancel/probe.cpp, qa/permissions-progress/run.sh,
  qa/restore-progress/run.sh и scripts/model_contracts.py.
- remaining — Подтвердить момент появления прогресса, доступность отмены,
  защиту от поздних результатов и повтор в обеих панелях. Для двух прежних
  script-проверок требуются реальные продуктовые GUI-сценарии. Показ окна
  TRASH или смена VIEWS сами по себе не подтверждают отмену.

## Привязка проверок

Полные идентификаторы находятся в probes соответствующего критерия. Добавлено
10 условий ENG и 5 условий UX, все NOT RUN. Команды ниже читают те же списки.
Сценарии GUI дают контрольный путь. Для нового действия обязательна отдельная
проверка отмены, если существующий сценарий до него не доходит.

| Условия | Доказательство и обязательный контроль |
|---|---|
| ENG 3–4 | XBEL, GIO, saved, execution и recent. Проверить отмену в рабочем потоке и отдельно передачу токена из Qt. |
| ENG 5–7 | Ручной F5, шаблон, корзина, отчёты, перенос и конфликт. Нельзя принять частичную выдачу или решение о замене на основании отказа. |
| ENG 8–11 | Откат, MIME, сохранение настроек и закладок, ZIP и TAR. После отмены проверить файл, право на повтор и сохранность параллельного запроса. |
| ENG 12–13 | Пробы системных служб и сводная проверка всех строк. Независимые пробелы перечислены ниже. |
| UX 1–3, 4 | script:trash-cancel и script:listing-cancel удерживают системный ответ. Дополнить проверкой каждой панели и отложенного F5. |
| UX 5 | gui:RECENT, gui:PATTERN и script:model-contracts. Повторить на задержанном чтении. Синтетическая занятость не измеряет длительность чтения. |
| UX 6 | gui:REPORT, gui:RECOVERY и qa/report-cancel/run.sh. Проверить кнопку, Escape, позднюю доставку и сохранность файла. |
| UX 7 | gui:TRASH, gui:PERMISSIONS, gui:ACL, gui:MIME и сценарии восстановления и прав. Проверить завершившуюся запись после Stop. |
| UX 8–9 | gui:PLACES, gui:PREFERENCES, gui:CONFLICT_DECISIONS, затем весь перечень. Для каждой задержанной операции сохранить время первого кадра и фактический результат. |

## Одна заявка интегратору

Рабочий каталог hics-files. Использовать установленные Qt 6 Quick и Test,
компиляторы C/C++, pkg-config, strace, bwrap, dbus-run-session, Weston,
FUSE 3 и пользовательские пространства имён по требованиям штатных сценариев.
Пакеты Rust берутся из локального кэша Cargo по Cargo.lock. Приложение и CLI
должны быть из общей сборки того же SHA. Для visual/run.py нужен дисковый
каталог с запасом не менее размера приложения плюс 2 ГиБ на прогон.

```bash
set -euo pipefail
export TMPDIR=/var/tmp/dpfm/tmp CARGO_TARGET_DIR=/var/tmp/dpfm/target-base CARGO_INCREMENTAL=0
app="$CARGO_TARGET_DIR/debug/hics-fm-app"
out="/var/tmp/dpfm/fast29-$(date +%s%N)"
mkdir -m 700 "$out"
git rev-parse HEAD | tee "$out/revision"
python3 -B - <<'PY' | tee "$out/rust.log"
from collections import defaultdict
import json
from pathlib import Path
import subprocess
groups = defaultdict(set)
for key in ("REQ-ENG-065", "REQ-UX-003"):
    data = json.loads(Path(f"docs/implementation/audits/criteria/{key}.json").read_text())
    for item in data["criteria"]:
        for probe in item.get("probes", []):
            if probe.startswith("rust:"):
                _, package, name = probe.split(":", 2)
                groups[package].add(name)
for package, tests in sorted(groups.items()):
    cmd = ["cargo", "test", "--locked", "--offline", "-p", package, "--lib",
           "--", "--exact", *sorted(tests)]
    print(*cmd, flush=True)
    run = subprocess.run(cmd, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    print(run.stdout, flush=True)
    run.check_returncode()
    missing = [t for t in tests if f"test {t} ... ok" not in run.stdout.splitlines()]
    if missing:
        raise SystemExit(f"{package}: missing PASS {missing}")
PY
test -x "$app"
python3 -B scripts/model_contracts.py "$app" "$out/model"
for f in listing-cancel trash-cancel restore-progress permissions-progress report-cancel; do
    bash "qa/$f/run.sh" "$app" "$out/$f"
done
bash qa/listing-cancel/run.sh "$app" "$out/mounted-cancel" fuse
bash scripts/test-mount-probe-app.sh "$app"
bash scripts/test-gvfs-deadline.sh "$app" "$out/gvfs"
for locale in ru en; do
    python3 -B scripts/visual/run.py --binary "$app" --output "$out/$locale" --locale "$locale" \
      --cases RECENT PATTERN REPORT RECOVERY MIME TRASH PERMISSIONS ACL PLACES PREFERENCES CONFLICT_DECISIONS VIEWS
done
```

На выделенном гостевом стенде polkit с доступным /dev/kvm и каталогом Btrfs
формы /var/tmp/dpfm/ownership-… применяется отдельная команда из той же заявки.
HICS_OWNERSHIP_BUILD и его подкаталог tmp готовит владелец стенда.

```bash
TMPDIR="${HICS_OWNERSHIP_BUILD:?}/tmp" bash scripts/test-ownership-guest.sh
```

Не засчитывать пустой набор, пропуск, сбой fixture или один только код 0.
В новой пробе отчёта должны появиться две строки PASS report cancellation
для button и escape, visible_ms до 200 включительно, по одному pending.png
и неизменный JSON. Перехват удерживает возврат первого реального чтения
временного файла, затем отдельно удерживает повтор. Проверяется, что первый
дескриптор закрыт без второго блока и что поздний ответ не сбрасывает повтор.
Замер касается доступности элементов Qt в offscreen, физическое отображение
кадра и поведение под нагрузкой требуют отдельных наблюдений.

## Что блокирует приёмку

1. В crates/hics-fm-qt/src/index_search.rs:96–121, 218–249, 418 и 445–468
   остаются save_definition с update, recent_target и clear_index. Владелец
   Qt должен связать сохранение с отдельным токеном и действием отмены,
   передать проверку в saved::update_until, recent_target_until и clear_index_until.
   После успешного persist состояние сохранённого поиска надо обновить.
   Отмена очистки между слотами не возвращает уже удалённый каталог.
2. Без отдельной привязки остаются REQ-OPS-942 (разбор последствий сбоя),
   REQ-SRC-022 и REQ-INT-040 (udisks2), REQ-NET-003 и REQ-NET-016 (повтор
   подключения), REQ-NET-003 и REQ-NET-024 (сетевые потоки), REQ-NET-039
   (замороженный hard mount с дедлайном 30 с без размонтирования),
   REQ-NET-164 и REQ-NET-059 (MTP), REQ-NET-068 (S3 multipart), REQ-ARCV-059
   (явная FUSE-сессия архива). Это отдельные владельцы и стенды. Например,
   scripts/test-mtp-batch.sh проверяет выдачу пакета, а не отмену переноса.
   Остановка чтения на тестовом FUSE не проверяет создание архивной сессии.
3. scripts/acceptance_contract.py проверяет наличие gui: в PASS про кнопку.
   В UX 1 и 3 есть только script:. До реальной повторной проверки сохраняются
   старые записи и явная диагностика строгого режима. Объявление met,
   изменение плана и привязка итоговых квитанций принадлежат интегратору.

## Дополнение после c2f00f9c. Проект критериев REQ-UX-003

Привязки восьми строк из пункта 2 выше добавлены в 0e899a41. Для проекта
реестра заменить «без отдельного теста» на «с новыми привязками, результат
не подтверждён». К verification_evidence добавить qa/cancel-routes/ux.py,
qa/cancel-routes/run.py, crates/hics-fm-storage/examples/cancel_routes.rs и
два smoke-фрагмента из crates/hics-fm-qt/cpp, smoke_listing_cancel.inc
и smoke_purge_cancel.inc. Сохранять отдельные результаты каждой пробы.

Ниже замена только строк 1 и 3 для следующей ревизии. Исходная матрица
и протокол предыдущей сборки остаются без изменений. Для нового build
указать SHA, SHA-256 приложения, платформу Qt, тип отрисовки и локали.
Статус NOT RUN до получения всех требуемых наблюдений. Ни один GUI-контроль
изолированно не доказывает отмену.

```json
[
  {
    "condition": "Отмена очистки",
    "route": "Открыть корзину из панели и подтвердить очистку. Удержать ответ первого unlinkat. Отменить кнопкой и отдельно через Escape.",
    "expected": "К 200 мс показан прогресс 0/3 и доступна отмена. До возврата нет подтверждённого удаления. После возврата итог 1/3, две оставшиеся пары неизменны.",
    "check": "Сопоставить gui:TRASH в ru и en с обоими режимами script:trash-cancel и замерами ux.py на одной сборке.",
    "observed": "На интеграционной ревизии не запускалось.",
    "probes": ["gui:TRASH", "script:trash-cancel"],
    "verdict": "NOT RUN"
  },
  {
    "condition": "Первичное чтение и ручной повтор",
    "route": "В представлении файлов открыть каталог и отдельно выполнить F5. При задержке statx отменить кнопкой и отдельно через Escape. Повторить открытие на удерживаемом readdir.",
    "expected": "К 200 мс видны прогресс и доступная отмена. Поздний ответ не заменяет отмену. Retry показывает child.txt. При F5 сохранены три исходные строки. Отдельный тайм-аут FUSE допускает повтор.",
    "check": "Сопоставить gui:VIEWS в ru и en, четыре режима script:listing-cancel и режимы 1, 2, 5 script:mounted-cancel на той же сборке. Сверить замеры ux.py.",
    "observed": "На интеграционной ревизии не запускалось.",
    "probes": ["gui:VIEWS", "script:listing-cancel", "script:mounted-cancel"],
    "verdict": "NOT RUN"
  }
]
```

Продуктовые сценарии TRASH и VIEWS проверяют обычные переходы. Для визуального
разбора сохранить JSON и PNG обеих локалей, пройти штатную проверку продукта.
Отдельно на реальном приложении удержать системный вызов дольше 200 мс.
В журнале каждого ручного режима должны быть ровно одна пара ready_ns и
frame_ns, флаги blocked, release, released, снимки и итоговая строка
его сценария. Проверять доступность действия по реальному нажатию.
Время отсчитывается до отправки события, готовность проверяется в
afterAnimating по видимости и размерам текста, доступности кнопки и закрытию
подтверждения. Следующий frameSwapped измеряется без участия сохранения PNG.
Это сигнал Qt, физический вывод на монитор он не подтверждает. Таймер
FileView.qml на 200 мс сам по себе не доказывает срок показа. Любое превышение
требует разбора. Не округлять до целых миллисекунд и не вычитать время кадра.

После команд из общей заявки в этом документе на том же дисковом out запустить
следующую команду с установленным Pillow. Она сверяет хеши, кадры, результаты
и восемь пар времён. Режим 5 проверяется исходным сценарием тайм-аута отдельно.
Проверка двух панелей из строки 4 остаётся самостоятельной.

```bash
python3 -B qa/cancel-routes/ux.py "$app" "$out" | tee "$out/ux-frame.log"
```

## Дополнение к той же заявке для восьми маршрутов

Команды выполняет интегратор из hics-files. Использовать app, out, TMPDIR
и профиль из общей заявки. Каждый блок независим. Сохранять stdout, stderr
и код возврата. Нужны dbus-daemon, dbus-python, PyGObject, OpenSSL, ssh-agent,
пакеты из локального Cargo.lock и зависимости общей заявки. Для гостевых
запусков нужны KVM, дисковый Btrfs, ядро с модулями и совпадающий с базой
pacman архив gvfs-mtp, проверяемый scripts/test-mounted-network.sh.

```bash
cargo build --offline --locked -p hics-fm-storage --example cancel_routes
client="$CARGO_TARGET_DIR/debug/examples/cancel_routes"
python3 -B qa/cancel-routes/run.py udisks "$client" "$out/udisks"
python3 -B qa/cancel-routes/run.py multipart "$client" "$out/multipart"
```

```bash
HICS_FM_TEST_NETWORK_PRESSURE=1 python3 -B scripts/batch-rename-smoke.py --flow storage --locale en --binary "$app" --output "$out/pressure"
cargo test --locked --offline -p hics-fm-storage --features network-acceptance --lib -- --exact metrics::leave::leave_stalled_connections native::ftp::cancel::leave_ftp_while_waiting_for_greeting native::ftp::cancel::leave_ftp_during_list_closes_both_channels
env -u HICS_SFTP_GUI_CASE -u HICS_SFTP_FREEZE -u HICS_ISOLATED_SFTP cargo run --locked --offline -p hics-fm-storage --example sftp_acceptance
```

```bash
env HICS_NATIVE_ONLY=0 HICS_NFS_SQUASH=0 HICS_NFS_BENCH=0 bash scripts/test-mounted-network.sh
env HICS_NATIVE_ONLY=1 HICS_NFS_SQUASH=0 HICS_NFS_BENCH=0 HICS_GVFS_MTP_PACKAGE="${HICS_GVFS_MTP_PACKAGE:?matching gvfs-mtp package}" bash scripts/test-mounted-network.sh
```

```bash
python3 -B qa/archive-mount/run.py "$CARGO_TARGET_DIR/debug/hics-fm-cli"
bash qa/report-cancel/run.sh "$app" "$out/review" review
```

Для GVfs и удерживаемого readdir брать результаты gvfs и mounted-cancel
из общей заявки без повторного запуска в существующий каталог. Точные
границы восьми проверок приведены в fast29-cancel.md. Наличие привязок,
успешная компиляция и пустая выборка тестов не дают допуска.

### Уточнение по общей сборке 305

Результаты интегратора для отчёта и сбой review приведены в fast29-cancel.md.
В проект implementation_evidence для исправления eff5bac9 добавить
crates/hics-fm-qt/src/recovery.rs и обработчик onAboutToHide в
qml/Hics/Files/RecoveryDialog.qml. После пересборки повторить
`bash qa/report-cancel/run.sh "$app" "$out/review-fixed" review`.
Нужен успешный повтор с исходным OpId после закрытия и неизменный файл.
Состояние поиска перепроверить на общей ревизии, где интегратор уже
подключил все три вызова. Эти сведения не меняют результаты прежней сборки.

## Проект включения в единую приёмку после 4e9d9fd1

Для интегратора подготовлен [патч двух точек входа](fast29-cancel-acceptance.patch).
Он не применён в этой ветке. Профиль scripts/cancel_admission.py добавляет
обязательные проверки только для REQ-ENG-065 и REQ-UX-003. Разбор PASS,
требование продуктового сценария, общая матрица CANCELLATION, прежние
минимумы, порядок сборки, проверка кадров и окончательное ревью сохраняются.
Строка NOT RUN не становится PASS при добавлении проверки в план. Сначала
требуются результаты. Старые строки 1 и 3 UX по-прежнему нельзя объявлять
подтверждёнными на другой сборке.

В профиль вынесены 134 дополнительных точных имени Rust. Отдельные запуски
нужны для функций, где обычное совпадение имени не даёт достаточного
доказательства. Локальный анализ проверяет имена по исходникам, исполнение
должно подтвердить полные пути через libtest. Для критериев ENG без запросов
GUI обязательный план проекта в этой ветке содержит 193 этапа, в том числе
161 Rust и 27 script. Для UX с проектом строк 1 и 3 получены 43 этапа,
в том числе 3 Rust и 24 script, и 14 продуктовых сценариев. Это результат
построения плана в памяти с пустым перечнем изменённых путей. Реальный
план зависит также от изменений интеграционного дерева и итоговой матрицы.

| Граница | Обязательная проверка и причина отказа |
|---|---|
| Отмена после отправки io_uring | script:cancel-io требует точного результата libtest с --show-output и отвергает SKIPPED, в том числе при EPERM и нулевом коде процесса. |
| Два одинаковых имени после публикации | script:cancel-create-file и script:cancel-mkdir запускают разные Cargo --test. Нужны оба результата. |
| Ожидание сети | script:cancel-connect требует три теста с network-acceptance. script:cancel-pressure требует заполнения очереди и успешной проверки жизненного цикла. |
| Обход поиска | script:cancel-search проверяет реальный корпус 500000 файлов, один точный тест и пять измерений после 5000 записей, каждое строго менее 100 мс. Нужно 30 ГиБ дискового места под /var/tmp/dpfm. |
| Тома и передача | script:cancel-peers вызывает qa/cancel-routes/peers.py для двух собственных частных узлов. script:cancel-s3 отдельно проверяет восстановление после потери ответа. script:cancel-sftp требует все три стадии отмены и завершение изолированной проверки. |
| Гостевые системы | script:cancel-nfs требует двух live по сторонам cancel и timeout, завершения локальной копии и возврата слотов. script:cancel-mtp требует остановки неопубликованной записи, повторного открытия и проверки нового поколения. Для polkit используется штатный script:ownership-kvm-policy. |
| Отчёт и разбор сбоя | script:report-cancel проверяет обе команды и visible_ms ≤ 200. script:review-cancel требует подавления ответа после закрытия окна и успешного повторного чтения. |
| Восстановление и права | script:restore-progress проверяет кнопку и Escape. script:permissions-progress требует mode, acl и acl-escape. Эти результаты подтверждают поведение отмены. Проба восстановления начинает проверку видимости после 220 мс, поэтому самостоятельно не подтверждает границу 200 мс. |
| Продукт и сроки | script:ux-cancel-frames идёт после listing-cancel, mounted-cancel и trash-cancel. Обязательны все девять журналов, включая тайм-аут FUSE, отметки задержки и снятия, прежние PNG, общий SHA-256 приложения и оба способа отмены. Дополнительная локаль для TRASH и VIEWS проходит штатные run, audit и product с той же политикой. Основная локаль остаётся в общей проверке кадров. |

### Включение на интеграции

Интегратор сообщил о переносе клиента в
`crates/hics-fm-storage/examples/cancel_routes.rs`. Команда нового профиля
использует именно `cargo build --offline --locked -p hics-fm-storage --example cancel_routes`.
Она заменяет прежнюю команду для hics-fm-qt из раздела выше на общей ревизии.
Клиент в этой ветке остался на старом пути. Не переносить его повторно.
Оба файла дельты в qa/cancel-routes и два файла scripts с кодом и тестами
профиля должны попасть в интеграционную ревизию вместе с подключением.
Существующие центральные обработчики с теми же именами необходимо сверить
до применения. При несовпадении контекста сохранить действующие проверки
и добавить недостающие ветви из патча вручную.

Из hics-files, только у интегратора, после проверки дельты и готовности
общего дерева

```bash
git apply --check --verbose docs/implementation/audits/fast29-cancel-acceptance.patch
git apply docs/implementation/audits/fast29-cancel-acceptance.patch
python3 -B scripts/test-cancel-admission.py --integrated
python3 -B scripts/test-cancellation-contract.py
python3 -B scripts/test-cancellation-routes.py
python3 -B scripts/check-cancellation-routes.py --gaps --details
python3 -B scripts/acceptance.py --plan
```

Первый тест с --integrated требует клиента в storage и фактического подключения
обоих планов, команд и разбора журналов. Статический --gaps отдельно
сопоставляет прямые имена и пути. Он не распознаёт все составные команды.
Например, для одного test-mounted-network.sh нужны обе гостевые пробы, а для
одного имени Rust в ops нужны два разных --test. Новая проверка профиля
сверяет такие наборы раздельно, не отключая прежнюю диагностику.
Свежая полная приёмка, протоколы и решение о met остаются у интегратора.
