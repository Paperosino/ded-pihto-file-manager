# REQ-TEST-010, REQ-TEST-120, REQ-TEST-122 · пакет для интегратора

Все три условия открыты. В каталоге criteria файлы с именем ID и расширением json содержат исходные строки ТЗ и поля для каждой пробы. Исторический build и старые PASS относятся к прежним проверкам. Движок пропускает строки NOT RUN при построении плана. Внешние доказательства нужно получить отдельно.

## Сопоставление проб и результата

| ID | Пробы общей приёмки | Условие вне локальных тестов |
| --- | --- | --- |
| REQ-TEST-010 | script:core-isolation проверяет изоляцию ядра, script:ci-reports проверяет публикацию отчётов, script:supply включает тесты разбора времени | Первая попытка реального тёплого PR. Сохранить экспорт, журналы попадания в кэш, первый старт и оба окончания. Гейты кода ≤1320 с, вместе с perf ≤1500 с. |
| REQ-TEST-120 | script:nightly-receipts проверяет контракты гостя и планового запуска, script:ci-reports проверяет отчётность, script:direction и gui:VIEWS, gui:COPY дают локальный визуальный контроль | Успех расписания на интеграционной ревизии, 4 разных исполнителя по 6 строк §13, полный комплект XML без пропусков. |
| REQ-TEST-122 | script:direction проверяет геометрию, gui:VIEWS и gui:COPY дают кадры для ревью, script:interaction-lifecycle проверяет взаимодействие, script:nightly-receipts проверяет гостевые квитанции | Независимый MR и доверенные подписи трёх эталонов. MATCH в обеих сценах для ru/en/ar, естественное направление ar_SA, порядок заголовков и ячеек, строгий повтор гостевых кадров 05 и 12. DIFF и UNREVIEWED оставляют условие открытым. |

Точные команды проб из scripts/acceptance.py для сопоставления журналов с этапами. APP и out задаёт интегратор для этой сборки и внешнего каталога результатов. gui:VIEWS и gui:COPY выполняются общим визуальным маршрутом с ручной проверкой кадров.

```bash
python3 -B scripts/core_isolation.py
python3 -B scripts/test-ci-reports.py
python3 -B scripts/test-supply.py
python3 -B scripts/test_nightly.py
python3 -B scripts/visual/verify_direction.py "$APP" "$out/direction"
bash qa/interaction/lifecycle.sh "$APP" "$out/interaction-lifecycle"
```

## Внешние входы

Порядок применения двух патчей workflow, условные флаги PR, подготовка эталонов и строгий повтор кадров приведены в [профильном аудите](fast29-matrix.md). Патчи ещё требуют интеграции. Для PR зафиксировать соответствие HEAD_SHA проверенной голове PR и отдельно записать SHA интеграции. Для nightly REPOSITORY имеет вид owner/repo. Получить из Actions одной попытки ответы GET по путям ниже и отдельно скачать четыре артефакта compatibility. В REPORTS положить только четыре исходных XML. Сохранить ссылки на запуск, задания и артефакты. Сверка файлов проверяет согласованность данных, происхождение выгрузки подтверждает интегратор.

* RUN_JSON — `/repos/{owner}/{repo}/actions/runs/{run_id}/attempts/{attempt}`
* JOBS_JSON — `/repos/{owner}/{repo}/actions/runs/{run_id}/attempts/{attempt}/jobs?per_page=100`

```bash
python3 -B scripts/supply_duration.py "$EXPORT" "$HEAD_SHA" "$REPOSITORY" "$PR_NUMBER" --expect - --warm-cache
python3 -B scripts/nightly_schedule.py "$REPOSITORY" "$(git rev-parse HEAD)" "$RUN_JSON" "$JOBS_JSON" "$REPORTS"/nightly-*.xml
```

В первой команде заменить дефис после --expect перечнем сработавших условных workflow согласно аудиту. При отсутствии таких workflow оставить дефис. Общая проверка script:direction допускает диагностические статусы, поэтому отдельно сохранить результаты catalog.py verify и nightly_replay.py --require-match из аудита.

## Проект записей

Ниже полные записи с сохранением прежних ссылок. После получения доказательств интегратор вносит фактические наблюдения, ссылки на прогоны, build и вердикты в матрицы. Сверить план командой `python3 -B scripts/acceptance.py --plan --requirements REQ-TEST-010 REQ-TEST-120 REQ-TEST-122` при подготовке общей приёмки. Только интегратор принимает решение о met и очистке remaining с учётом единого протокола той же ревизии и ручного просмотра перед --finish. Этот проект не заменяет протокол.

```json
[
  {
    "id": "REQ-TEST-010",
    "source": "docs/spec/22-testing-qa.md",
    "line": 141,
    "level": "MUST",
    "status": "partial",
    "implementation_evidence": [
      "scripts/ci_reports.py",
      "scripts/test-ci-reports.py",
      "scripts/acceptance_contract.py",
      "scripts/test-acceptance.py",
      "docs/implementation/CORE_ISOLATION.md",
      "scripts/core_isolation.py",
      "crates/hics-fm-core/src/size_format.rs",
      "crates/hics-fm-backend-local/tests/core_metadata.rs",
      "../.github/workflows/files-pr-core.yml",
      "docs/implementation/CI_AND_VISUAL_GUIDE.md",
      "scripts/supply_duration.py",
      "scripts/pr_cache.py"
    ],
    "verification_evidence": [
      "docs/implementation/audits/criteria/REQ-TEST-010.json",
      "script:ci-reports",
      "script:core-isolation",
      "script:supply",
      "scripts/test-supply-duration.py",
      "docs/implementation/audits/fast29-matrix.md"
    ],
    "remaining": "Нет реального PR с тёплым кэшем и временем всех обязательных заданий, включая perf. Лимиты 22 и 25 минут для критического пути не подтверждены."
  },
  {
    "id": "REQ-TEST-120",
    "source": "docs/spec/22-testing-qa.md",
    "line": 1269,
    "level": "MUST",
    "status": "partial",
    "implementation_evidence": [
      "scripts/visual/run.py",
      "scripts/visual/freshness.py",
      "../.github/workflows/workspace-acceptance.yml",
      "scripts/visual/direction.py",
      "scripts/visual/observer.cpp",
      "scripts/visual/test_direction.py",
      "scripts/visual/verify_direction.py",
      "scripts/nightly.py",
      "scripts/nightly_guest.py",
      "scripts/nightly_targets.py",
      "../.github/workflows/files-nightly.yml",
      "scripts/nightly_schedule.py",
      "scripts/nightly_launch.py",
      "scripts/nightly_rtl.py"
    ],
    "verification_evidence": [
      "docs/implementation/audits/criteria/REQ-TEST-120.json",
      "script:direction",
      "gui:VIEWS",
      "gui:COPY",
      "docs/qa/REQ-TEST-120-candidate.md",
      "script:nightly-receipts",
      "script:ci-reports",
      "scripts/test_nightly.py",
      "docs/implementation/audits/fast29-matrix.md"
    ],
    "remaining": "Нужны реальные результаты всех 24 конфигураций с четырёх runner одной попытки nightly."
  },
  {
    "id": "REQ-TEST-122",
    "source": "docs/spec/22-testing-qa.md",
    "line": 1271,
    "level": "MUST",
    "status": "partial",
    "implementation_evidence": [
      "scripts/visual/direction.py",
      "scripts/visual/observer.cpp",
      "scripts/visual/test_direction.py",
      "scripts/visual/verify_direction.py",
      "qa/interaction/lifecycle.cpp",
      "qa/interaction/lifecycle.sh",
      "qml/Hics/Files/PropertiesDialog.qml",
      "docs/implementation/INTERACTION_LIFECYCLE.md",
      "crates/hics-fm-ops/src/engine/move_undo.rs",
      "crates/hics-fm-qt/src/batch_rename.rs",
      "qml/Hics/Files/BatchUndoBar.qml",
      "scripts/visual/policy.py",
      "scripts/visual/test_policy.py",
      "scripts/nightly_rtl.py",
      "scripts/visual/nightly_replay.py"
    ],
    "verification_evidence": [
      "docs/implementation/audits/criteria/REQ-TEST-122.json",
      "script:direction",
      "gui:VIEWS",
      "gui:COPY",
      "script:interaction-lifecycle",
      "script:nightly-receipts",
      "scripts/test_nightly.py",
      "docs/implementation/audits/fast29-matrix.md"
    ],
    "remaining": "Нужны независимо утверждённые эталоны rtl-ar, rtl-ru и rtl-en отдельным MR. Снимки кандидата и проверка геометрии пройдены."
  }
]
```
