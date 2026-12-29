# REQ-UX-003 · диагностика run419 и проект критериев

База 5673c54d366723ac0579b5cdbb57859d51371272, сравнение с 0786c475. ТЗ docs/spec/00-vision.md, строка 186. Статус partial сохранён. Источник — /var/tmp/dpfm/integrate-b4a0255c/cf419.log и каталог run419 рядом с ним.

## Причина остановки

В steps.json три успешные стадии. У каждой exit 0 и SHA-256 журнала совпал с записью.

- requirements — 15702a0218beabda50be5534ba48d223925c99ad9785df85764fe2ea09a7eb52
- format — e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855
- clippy — da9e261d2e897d3cc3433f66894e6e965df0fda7ad7931f7c5a13e6a2503502e

workspace завершился с кодом 1. В workspace.log зафиксирован FAIL Rust and QML source contracts, ENG-071 direct IO (UI-100/ARC-043). SHA-256 файла при чтении — 83e012005a83d0bec0b7b5e49f1bbfdd28bab4390e3ba8299e4607432cda9d6a. Воспроизведено совпадение qml_io на Qt.createComponent(Qt.resolvedUrl("TerminalPanel.qml")) в qml/Hics/Files/HicsFileManager.qml:5565. Это причина отказа статической проверки. Фактическое блокирование UI этим совпадением не установлено. Изменения терминала и политики проверки вне задачи.

## Границы проверки

В плане REQ-UX-003 ровно 46 стадий и 14 сцен. Изменение qml/Hics/Files/Theme.qml относительно 0786c475 включает normal и reduced. Ни build, ни один из четырёх Rust-тестов, ни один UX-маршрут не подтверждены этим запуском. Отсутствие результата не является отказом операции. Замеры cf414 не переносились. Режим --batch-rust диагностический и не создаёт протокол.

Не выполнялись следующие 42 стадии.

- build
- rust:hics-fm-qt:model::refresh::tests::deferred_refresh_preserves_manual_cancel_until_required_work_arrives
- rust:hics-fm-qt:model::refresh::tests::hard_refresh_keeps_space_probe_without_making_required_work_cancellable
- rust:hics-fm-qt:model::refresh::tests::navigation_revokes_the_previous_refresh_timer_even_with_the_same_serial
- rust:hics-fm-qt:trash_model::tests::purge_stop_reaches_waiting_worker_without_cancelling_siblings_on_cleanup
- script:archive-interrupt
- script:archive-mount
- script:cancel-mtp
- script:cancel-nfs
- script:cancel-peers
- script:cancel-pressure
- script:cancel-recent
- script:cancel-s3
- script:cancel-search
- script:cancel-sftp
- script:gvfs-deadline
- script:listing-cancel
- script:long-cancel
- script:model-contracts
- script:mount-probe-app
- script:mounted-cancel
- script:ownership-kvm-policy
- script:permissions-progress
- script:portal-trash
- script:report-cancel
- script:restore-progress
- script:review-cancel
- script:trash-cancel
- script:ux-cancel-frames
- fields
- hierarchy
- contrast
- motion
- translations
- capture
- audit
- product
- frames
- pointer
- revisions
- normal
- reduced

Сцены — ACL, CONFLICT_DECISIONS, MIME, PATTERN, PERMISSIONS, PLACES, PREFERENCES, RECENT, RECOVERY, REPORT, SPLIT, STORAGE, TRASH, VIEWS.

## Условия для следующего прогона

- Сопоставить один и тот же SHA-256 APP с манифестами и кадрами. Для script:ux-cancel-frames требуются ровно 16 режимов listing-cancel (1–4, 6–9, 11–14, 21–24), mounted-cancel (1, 2, 5) и trash-cancel (1, 2). Для каталогов 175000000 ≤ ready_ns ≤ frame_ns ≤ 200000000, для корзины 0 < ready_ns ≤ frame_ns ≤ 200000000. Таймаут 5 не заменяет кнопку или Escape. В двух панелях проверять идентичность панели и соседнюю модель. Для Ctrl+Shift+R сверять выбор 0/1 и единственное применение повтора.
- Для script:restore-progress проверить button и escape, ACK до снятия барьера и целостность обеих частей корзины. Для script:permissions-progress проверить mode, acl, acl-escape и состоявшуюся запись. Для script:report-cancel проверить button и escape. Каждый из семи кадров должен уложиться в 200000000 нс. Для script:review-cancel подавление запоздалой доставки не измеряет первый кадр.
- Каталог шаблонов имеет отдельную пробу qa/template-cancel/run.sh, которая не входит в этот план. Для авторизации владельца, остановки до записи прав, предпросмотра, страниц и экспорта отчёта, пользовательских данных, сетевых и архивных операций нужны измерения реального действия при удержании дольше 200 мс. Сцена GUI, проверка политики, прекращение фоновой задачи или синтетическое состояние занятости по отдельности этого не подтверждают.
- Динамические стадии из cancel_admission.mandatory входят в план независимо от verdict. Их имена приведены в check и списке стадий. Названия всех девяти исходных условий сохранены. Проект JSON ниже не заменяет действующую матрицу до проверки интегратором.

## Повторная сверка без запуска продукта

Из hics-files на указанной базе. Проверены контрольные суммы, привязка плана, состав критериев и ссылки на пробы. Команды для интегратора после устранения блокера — python3 -B scripts/acceptance.py --plan --base 0786c475 --requirements REQ-UX-003 и python3 -B scripts/acceptance.py --base 0786c475 --requirements REQ-UX-003 в подготовленной среде общей приёмки. Не использовать --batch-rust как основание для met.

```sh
python3 -B - <<'PY'
from pathlib import Path
import hashlib, json, runpy, subprocess, sys
sys.path.insert(0, "scripts")
import acceptance, acceptance_contract, cancel_admission
root = Path("/var/tmp/dpfm/integrate-b4a0255c")
run = root / "run419"
key = "REQ-UX-003"
rev = "5673c54d366723ac0579b5cdbb57859d51371272"
trace = (root / "cf419.log").read_text().splitlines()
assert trace.count(rev) == 1 and any(x.startswith("DIAGNOSTIC only") for x in trace)
plan = json.loads((run / "plan.json").read_text())["plans"][key]
steps = json.loads((run / "steps.json").read_text())
passed = []
failed = {}
for name in plan["stages"]:
    if name not in steps:
        continue
    step = steps[name]
    if step["status"] != "PASS":
        failed[name] = step
        continue
    log = run / (name.replace(":", "_") + ".log")
    with log.open("rb") as stream:
        assert step["exit"] == 0 and hashlib.file_digest(stream, "sha256").hexdigest() == step["log"], name
    if name.startswith("script:"):
        acceptance.audit_script(name, log.read_text())
    passed.append(name)
missing = [s for s in plan["stages"] if s not in steps]
print("PASS", len(passed), "FAIL", failed, "NOT RUN / pending", len(missing))
print("Остановка общего прогона", {s:v for s,v in steps.items() if v["status"] != "PASS"})
audit=Path("docs/implementation/audits/fast29-ux003-run419.md")
m=json.loads(audit.read_text().split(chr(96)*3+"json"+chr(10))[1].split(chr(96)*3)[0])
a=m["criteria"]
row=next(x for x in json.loads(Path("docs/implementation/requirements.json").read_text())["requirements"] if x["id"]==key)
checker=runpy.run_path("scripts/check-cancellation-routes.py")
errors=checker["matrix_errors"](key,m,row,runpy.run_path("scripts/visual/run.py")["CASES"],Path("scripts/acceptance.py").read_text())
assert not errors,errors
paths=subprocess.check_output(["git","diff","--relative","--name-only","0786c475",rev],text=True).splitlines()
assert acceptance_contract.plan(key,m,paths)==plan
assert {p for x in a for p in x["probes"]}<=set(plan["stages"])|{"gui:"+s for s in plan["cases"]}
print("matrix",len(a),len(plan["stages"]),len(plan["cases"]))
PY
```

## Проект для audits/criteria/REQ-UX-003.json

```json
{
  "version": 1,
  "id": "REQ-UX-003",
  "spec": "| REQ-UX-003 | Любая операция длительностью > 200 мс MUST показывать прогресс и MUST быть отменяемой. | MUST |",
  "build": "5673c54d366723ac0579b5cdbb57859d51371272 · cf419, диагностика --batch-rust без квитанций",
  "review": "Проверены план и журналы по steps.json. От команды до первого frameSwapped с видимым прогрессом и доступной отменой должно пройти не более 200000000 нс. Для чтения каталога готовность не ранее 175000000 нс. После остановки проверить запоздалый результат и повтор. Общий PASS стадии не распространяется на непроверенные действия.",
  "criteria": [
    {
      "condition": "Отмена очистки",
      "route": "Приостановка первого unlinkat, кнопка либо Escape",
      "expected": "Дождаться результата начатой операции и остановить очередь",
      "observed": "Нет подтверждённого результата для этого маршрута на 5673c54d.",
      "probes": [
        "script:trash-cancel",
        "gui:TRASH"
      ],
      "check": "script:trash-cancel 1–2, script:ux-cancel-frames и gui:TRASH.",
      "verdict": "NOT RUN",
      "reason": "run419 завершился на workspace до профильных стадий."
    },
    {
      "condition": "Остановка при ожидании",
      "route": "Отмена дочернего токена в очереди",
      "expected": "Не начать следующую мутацию",
      "observed": "Нет подтверждённого результата для этого маршрута на 5673c54d.",
      "probes": [
        "rust:hics-fm-qt:trash_model::tests::purge_stop_reaches_waiting_worker_without_cancelling_siblings_on_cleanup"
      ],
      "check": "rust:hics-fm-qt:trash_model::tests::purge_stop_reaches_waiting_worker_without_cancelling_siblings_on_cleanup",
      "verdict": "NOT RUN",
      "reason": "run419 завершился на workspace до профильных стадий."
    },
    {
      "condition": "Первичное чтение и ручной повтор",
      "route": "Кнопка либо Escape при задержке statx с последующим возвратом ответа",
      "expected": "Сброс при первичной отмене, сохранение снимка при F5",
      "observed": "Нет подтверждённого результата для этого маршрута на 5673c54d.",
      "probes": [
        "script:listing-cancel",
        "gui:VIEWS"
      ],
      "check": "script:listing-cancel 1–4, script:ux-cancel-frames и gui:VIEWS.",
      "verdict": "NOT RUN",
      "reason": "run419 завершился на workspace до профильных стадий."
    },
    {
      "condition": "Время до появления прогресса в двух панелях",
      "route": "Открыть каталог или вызвать F5 в каждой панели. Удержать statx, отменить кнопкой или Escape. Режимы 11–14 и 21–24.",
      "expected": "175000000 ≤ ready_ns ≤ frame_ns ≤ 200000000. Соседняя модель, URI, курсор и выделение сохранены. Отменённый F5 не теряет снимок, повтор дочитывает каталог. Первичное открытие допускает повтор после позднего ответа.",
      "observed": "Нет подтверждённого результата для этого маршрута на 5673c54d.",
      "check": "script:listing-cancel и script:ux-cancel-frames, отдельные метки LISTING_ARMED, CANCEL_ACTION и PASS isolated для каждой панели, gui:SPLIT и gui:VIEWS.",
      "probes": [
        "script:listing-cancel",
        "gui:VIEWS",
        "gui:SPLIT",
        "rust:hics-fm-qt:model::refresh::tests::deferred_refresh_preserves_manual_cancel_until_required_work_arrives",
        "rust:hics-fm-qt:model::refresh::tests::navigation_revokes_the_previous_refresh_timer_even_with_the_same_serial"
      ],
      "verdict": "NOT RUN",
      "reason": "run419 завершился на workspace до профильных стадий."
    },
    {
      "condition": "Повтор запроса и закрытие диалога",
      "route": "Недавние и выделение по шаблону при ожидающем ответе",
      "expected": "Проверить порог 200 мс на настоящем запросе, затем отмену, отсутствие позднего выбора и повтор. Синтетическая занятость проверяет только переходы состояний.",
      "observed": "Нет подтверждённого результата для этого маршрута на 5673c54d.",
      "check": "script:cancel-recent, script:model-contracts, gui:RECENT и gui:PATTERN. Для каждого реального запроса отдельно снять ready_ns и frame_ns.",
      "probes": [
        "gui:RECENT",
        "gui:PATTERN",
        "script:model-contracts"
      ],
      "verdict": "NOT RUN",
      "reason": "run419 завершился на workspace до профильных стадий."
    },
    {
      "condition": "Возврат, поиск и сохранение отчёта",
      "route": "Во время поиска, смены страницы или экспорта отменить запрос, затем повторить.",
      "expected": "Прогресс и отмена к 200 мс, без поздней смены страницы или частичной публикации файла. Повтор успешен.",
      "observed": "Нет подтверждённого результата для этого маршрута на 5673c54d.",
      "check": "script:report-cancel, gui:REPORT и gui:RECOVERY. Для поиска, диапазона страниц и экспорта нужны отдельные прерывания.",
      "probes": [
        "gui:REPORT",
        "gui:RECOVERY"
      ],
      "verdict": "NOT RUN",
      "reason": "run419 завершился на workspace до профильных стадий."
    },
    {
      "condition": "Корзина, права, ACL и определение MIME",
      "route": "Открыть корзину, запросить MIME, отменить каждый запрос отдельно. Для прав проверить остановку до записи и после неё, включая ACL.",
      "expected": "Видимая отмена и прогресс к 200 мс, подтверждение реального результата, соседнее чтение продолжается.",
      "observed": "Нет подтверждённого результата для этого маршрута на 5673c54d.",
      "check": "gui:TRASH, gui:MIME, gui:PERMISSIONS, gui:ACL и script:permissions-progress. Поздняя отмена не доказывает остановку до записи.",
      "probes": [
        "gui:TRASH",
        "gui:MIME",
        "script:trash-cancel",
        "gui:PERMISSIONS",
        "gui:ACL"
      ],
      "verdict": "NOT RUN",
      "reason": "run419 завершился на workspace до профильных стадий."
    },
    {
      "condition": "Восстановление из корзины до возврата чтения",
      "route": "qa/restore-progress/run.sh, button и escape",
      "expected": "0 < ready_ns ≤ frame_ns ≤ 200000000. Подтверждение остановки пока чтение удержано, сохранность данных и метаданных, отсутствие восстановленной цели.",
      "observed": "Нет подтверждённого результата для этого маршрута на 5673c54d.",
      "check": "Обязательная script:restore-progress из cancel_admission.mandatory, gui:TRASH. Проверить progress.png, stopping.png и одну ACK restore stop while reading в каждом режиме.",
      "probes": [
        "gui:TRASH"
      ],
      "verdict": "NOT RUN",
      "reason": "run419 завершился на workspace до профильных стадий."
    },
    {
      "condition": "Права и ACL после состоявшейся записи",
      "route": "qa/permissions-progress/run.sh, mode, acl и acl-escape",
      "expected": "0 < ready_ns ≤ frame_ns ≤ 200000000. Видна остановка, кнопка недоступна после команды. Итоговый режим 0700, содержимое неизменно, нет ложного отката.",
      "observed": "Нет подтверждённого результата для этого маршрута на 5673c54d.",
      "check": "Обязательная script:permissions-progress из cancel_admission.mandatory, gui:PERMISSIONS и gui:ACL. Проверить три журнала, pending.png и stopping.png.",
      "probes": [
        "gui:PERMISSIONS",
        "gui:ACL"
      ],
      "verdict": "NOT RUN",
      "reason": "run419 завершился на workspace до профильных стадий."
    },
    {
      "condition": "Прерывание записи пользовательских данных",
      "route": "Закладки GTK и XBEL, настройки, пресеты и сравнение конфликтов на медленном носителе",
      "expected": "Видимый прогресс и доступная отмена при превышении 200 мс. После остановки возможен повтор без потери прежнего состояния.",
      "observed": "Нет подтверждённого результата для этого маршрута на 5673c54d.",
      "check": "gui:PLACES, gui:PREFERENCES и gui:CONFLICT_DECISIONS. Сопоставить результаты с исходным состоянием на диске после остановки.",
      "probes": [
        "gui:PLACES",
        "gui:PREFERENCES",
        "gui:CONFLICT_DECISIONS"
      ],
      "verdict": "NOT RUN",
      "reason": "run419 завершился на workspace до профильных стадий."
    },
    {
      "condition": "Принудительное обновление",
      "route": "Ctrl+Shift+R, 0 или 1 выделенный объект, кнопка и Escape",
      "expected": "Сохранить снимок и выбор, при повторе применить результат ровно один раз.",
      "observed": "Нет подтверждённого результата для этого маршрута на 5673c54d.",
      "probes": [
        "script:listing-cancel",
        "gui:VIEWS",
        "rust:hics-fm-qt:model::refresh::tests::hard_refresh_keeps_space_probe_without_making_required_work_cancellable"
      ],
      "check": "script:listing-cancel и script:ux-cancel-frames, отдельная метка hard-refresh и selected для каждого режима.",
      "reason": "run419 завершился на workspace до профильных стадий.",
      "verdict": "NOT RUN"
    },
    {
      "condition": "Чтение отчёта",
      "route": "Кнопка и Escape при чтении",
      "expected": "Видимая отмена, без поздней публикации, успешный повтор.",
      "observed": "Нет подтверждённого результата для этого маршрута на 5673c54d.",
      "probes": [
        "gui:REPORT"
      ],
      "check": "script:report-cancel, button и escape.",
      "reason": "run419 завершился на workspace до профильных стадий.",
      "verdict": "NOT RUN"
    },
    {
      "condition": "Обзор восстановления",
      "route": "Закрытие при удержании чтения",
      "expected": "Показать прогресс, остановить чтение, исключить поздние строки.",
      "observed": "Нет подтверждённого результата для этого маршрута на 5673c54d.",
      "probes": [
        "gui:RECOVERY"
      ],
      "check": "script:review-cancel и отдельный замер первого кадра.",
      "reason": "run419 завершился на workspace до профильных стадий.",
      "verdict": "NOT RUN"
    },
    {
      "condition": "Смонтированный каталог",
      "route": "Режимы 1, 2 и 5",
      "expected": "Отмена кнопкой и Escape, повтор после отмены и отдельно после таймаута.",
      "observed": "Нет подтверждённого результата для этого маршрута на 5673c54d.",
      "probes": [
        "script:mounted-cancel",
        "gui:STORAGE"
      ],
      "check": "script:ux-cancel-frames и script:mounted-cancel, проверить retried.",
      "reason": "run419 завершился на workspace до профильных стадий.",
      "verdict": "NOT RUN"
    },
    {
      "condition": "Копирование и архивы",
      "route": "Длительная передача, открытие архива и прерывание обработки",
      "expected": "Измерить первый кадр каждого действия, остановить через UI, проверить отсутствие незавершённой публикации.",
      "observed": "Нет подтверждённого результата для этого маршрута на 5673c54d.",
      "probes": [
        "script:long-cancel",
        "script:archive-interrupt",
        "script:archive-mount",
        "gui:STORAGE"
      ],
      "check": "Для каждого пути дополнить проверку остановки работника измерением интерфейса.",
      "reason": "run419 завершился на workspace до профильных стадий.",
      "verdict": "NOT RUN"
    },
    {
      "condition": "Удалённые ресурсы и поиск",
      "route": "Долгий запрос, прерывание, повторное открытие",
      "expected": "Доступная отмена в пределах 200 мс, исключить устаревшие ответы.",
      "observed": "Нет подтверждённого результата для этого маршрута на 5673c54d.",
      "probes": [
        "gui:STORAGE",
        "script:mount-probe-app",
        "script:gvfs-deadline"
      ],
      "check": "Сопоставить script:cancel-mtp, script:cancel-sftp, script:cancel-peers, script:cancel-nfs, script:cancel-s3, script:cancel-search, script:cancel-pressure с действиями UI.",
      "reason": "run419 завершился на workspace до профильных стадий.",
      "verdict": "NOT RUN"
    },
    {
      "condition": "Получение каталога шаблонов",
      "route": "Диалог создания из шаблона, медленный ответ, кнопка и Escape.",
      "check": "qa/template-cancel/run.sh, UX003 templates для обоих действий, повтор с новыми данными.",
      "expected": "Кадр к 200 мс, отменённый ответ не заполняет список. Повтор успешен.",
      "probes": [
        "gui:VIEWS"
      ],
      "verdict": "BLOCKED",
      "reason": "План run419 не содержит самостоятельного измерения этого маршрута. Общая сцена не удостоверяет порог.",
      "observed": "Нет подтверждённого результата для этого маршрута на 5673c54d."
    },
    {
      "condition": "Отмена ожидания авторизации владельца",
      "route": "Открыть изменение владельца, оставить запрос авторизации без ответа и отменить.",
      "check": "script:ownership-kvm-policy и gui:PERMISSIONS, отдельно проверить кадр и прекращение ожидания.",
      "expected": "Виден прогресс, отмена не приводит к смене владельца после ухода.",
      "probes": [
        "gui:PERMISSIONS"
      ],
      "verdict": "BLOCKED",
      "reason": "План run419 не содержит самостоятельного измерения этого маршрута. Общая сцена не удостоверяет порог.",
      "observed": "Нет подтверждённого результата для этого маршрута на 5673c54d."
    },
    {
      "condition": "Долгое декодирование предпросмотра",
      "route": "Открыть предпросмотр, прервать чтение и перейти к следующему объекту.",
      "check": "Сопоставить кадр с выбранным объектом и завершением прерванного запроса.",
      "expected": "К 200 мс видны прогресс и отмена. Старое изображение не заменяет новое.",
      "probes": [
        "gui:VIEWS"
      ],
      "verdict": "BLOCKED",
      "reason": "План run419 не содержит самостоятельного измерения этого маршрута. Общая сцена не удостоверяет порог.",
      "observed": "Нет подтверждённого результата для этого маршрута на 5673c54d."
    },
    {
      "condition": "Полное покрытие требования",
      "route": "Все применимые маршруты",
      "expected": "Сквозное подтверждение каждой операции",
      "observed": "3 PASS, workspace FAIL, 42 стадии не запускались. Замеров UX003 в run419 нет.",
      "verdict": "BLOCKED",
      "reason": "Диагностика не выдаёт квитанцию. Требуется отдельное доказательство полноты пользовательских маршрутов.",
      "probes": [
        "script:listing-cancel",
        "script:trash-cancel",
        "gui:TRASH",
        "gui:VIEWS"
      ],
      "check": "Проверить все применимые сценарии единого плана REQ-UX-003. Отдельные пробы не покрывают универсальный квантор."
    }
  ]
}
```
