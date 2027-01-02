# Ночная матрица, RTL и время PR

База 3f7640ae. Все три требования остаются partial. Локальные тесты используют искусственные данные. Реестр, эталоны и внешние запуски не менялись.

## REQ-TEST-120 и REQ-TEST-122

Раньше в XML оставалось только имя пробы direction. Теперь гости 05 и 12 возвращают по четыре PNG, четыре JSON геометрии, два маркера Qt, манифест и статус сравнения. Поле binary обозначает копию nightly_launch.py, application содержит SHA-256 приложения, вычисленный в госте после пробы. Агент и сводная проверка сверяют состав и хеши файлов. Регистр и внешние пробелы в имени runner не создают отдельный стенд. Нужны положительные номера запуска и попытки и полный SHA. Отчёт гостя не удостоверяет подлинность самого стенда или бинарника.

На checkout проверяемой ревизии указать REPORTS с четырьмя XML одной попытки и OUT с новым путём на диске. Повторный разбор требует Pillow и NumPy, сверяет чистоту входов, HEAD, SHA запуска, загрузчик, QML, локаль Qt, порядок колонок, индикаторы и заново сравнивает области кадров с локальной библиотекой через штатную политику.

```bash
python3 -B scripts/nightly.py --verify "$REPORTS"/nightly-*.xml
python3 -B scripts/visual/nightly_replay.py "$(git rev-parse HEAD)" "$OUT" "$REPORTS"/nightly-*.xml --require-match
```

Для Development опустить --require-match. UNREVIEWED и DIFF не доказывают совпадение. Строгий режим требует MATCH обоих гостей и ранее утверждённую библиотеку rtl-ar с настроенным HICS_VISUAL_SIGNERS. Результаты доступны в guest-05 и guest-12 под OUT. Для закрытия нужны реальные 24 конфигурации на четырёх агентах и проверка изображений. Локальный прогон этого не подтверждает.

## REQ-TEST-010

Строгий вход supply_duration.py проверяет имена и успех обязательных одиночных заданий, полный первый запуск core с elapsed, повторы имён и положительные интервалы успешных заданий. Для chapter-pr допустим штатный skipped при отключённом стенде. При включённом HICS_CHAPTER_PR_ENABLED добавить --require-chapter, для обновления зависимостей добавить --require-major-bench.

```bash
python3 -B scripts/supply_duration.py "$EXPORT" "$HEAD_SHA" "$REPOSITORY" "$PR_NUMBER" --expect - --warm-cache
```

EXPORT содержит runs.json и файлы <run_id>.json со всеми jobs первой попытки одного PR. REPOSITORY имеет вид owner/repo. Вместо дефиса перечислить дополнительные сработавшие workflow без расширений. Флаг --warm-cache допустим только после отдельной проверки восстановления кэша по журналам. Нужен реальный экспорт. От первого старта до завершения кода допускается 1320 с, всего 1500 с. Код 1 означает превышение, 2 означает непригодную выборку или неподтверждённый кэш.

## Локальные проверки из hics-files

```bash
export TMPDIR=/var/tmp/dpfm/tmp CARGO_TARGET_DIR=/var/tmp/dpfm/target-base CARGO_INCREMENTAL=0
python3 -B scripts/test_nightly.py
python3 -B scripts/visual/test_direction.py
python3 -B scripts/test-pr-duration.py
python3 -B scripts/test-supply-duration.py
git diff --check
```

Проверены повреждение вложений, потеря арабского отчёта, повтор runner, чужая ревизия, повторный разбор синтетических кадров с реальной политикой без библиотеки, замена загрузчика, пропущенные и переименованные задания, границы бюджетов. GUI, SSH и remote CI не запускались.

## Вторая волна REQ-TEST-120

На базе 79f661dc проверен маршрут files-nightly.yml от рабочего каталога hics-files через Git, передачу по stdin и команды гостя до сводного задания. Независимый аудитор Codex обнаружил пустую выдачу архива и повтор DPR. Оба дефекта подтверждены локально по Git и исходникам.

* В hics-files старый `git archive HEAD:hics-files` выдавал ноль записей при коде 0. Новый вызов сохраняет заголовок коммита, пути Cargo.toml и scripts/nightly_guest.py начинаются в корне архива. Для 79f661dc получено 4275 записей с каталогами. Количество не используется как критерий.
* Гость сверяет SHA из архива до распаковки и передаёт его в receipt.revision. Нужны Git и дисковое место под tar на каждом госте. На агенте и при сводке проверяются SHA каждой строки и идентификатор запроса с именем runner. Повторяющиеся ключи JSON запрещены. В режиме --github-context проверяются также имена каталогов и XML после download-artifact. Для ручной сверки плоской выгрузки остаётся --verify без этого флага.
* gui-smoke.py в подробном режиме два раза печатает stderr успешного приложения. Гость теперь явно отключает повторный вывод. Проверка по-прежнему требует ровно одно измерение DPR.
* Проверены 15 тестов test_nightly.py и 4 теста visual/test_direction.py. В отдельной локальной пробе команда сводки приняла четыре синтетических XML в структуре download-artifact и отклонила подмену одного SHA. Тест каждого из 24 мест отдельно подменяет SHA в receipt. Проверка архива читает реальный поток Git без сборки и распаковки.

Команды для интегратора на проверяемом коммите из hics-files

```bash
set -eo pipefail
python3 -B scripts/test_nightly.py
python3 -B scripts/visual/test_direction.py
git archive --format=tar HEAD -- . | { git get-tar-commit-id; tar -tf - | wc -l; }
git diff --check HEAD^ HEAD
```

В сводном задании с переменными Actions и каталогом REPORTS после download-artifact выполнить `python3 -B scripts/nightly.py --verify --github-context "$REPORTS"/*/*.xml` и проверить успех всей матрицы. Проверка метки защищает от смешивания обычных выгрузок. Подлинность ответов скомпрометированного стенда она не устанавливает. SSH, гостевые сборки, реальный графический сеанс, Flatpak и получение артефактов с внешнего CI не проверялись. REQ-TEST-120 остаётся partial.

## REQ-TEST-120 · проверка повторного runner поверх 8d91d90f

В прежнем test_evidence замена только hostname нарушала привязку request и останавливала проверку раньше подсчёта уникальных исполнителей. Теперь execute создаёт первый XML со всеми шестью ответами для каждого написания имени второго runner. Проверяются точное совпадение, регистр, внешние пробелы и их сочетание. При неизменных SHA, запуске и попытке все четыре набора должны дойти до ошибки four different runners. Отдельная подмена только hostname должна дать mismatched guest receipt. Независимый аудитор подтвердил различие этих путей.

Команда `python3 -B scripts/test_nightly.py` прошла все 15 тестов. При проверке чувствительности на копии verify в памяти отключение strip или casefold ломало по два случая, замена len(runners) на len(agents) ломала все четыре. Рабочая проверка не изменена. Синтетические XML не подтверждают наличие четырёх физических стендов.

## REQ-TEST-122 · передача в сводное задание поверх 256f0716

В дереве 256f0716 нет файлов visual-baselines, в рабочем каталоге нет локальной библиотеки, HICS_VISUAL_SIGNERS здесь не задан. Проверить наличие внешних комплектов на стендах по этой копии нельзя. Независимо утверждённые эталоны RTL не подтверждены. Эталоны и ключи не создавались.

Гости 05 и 12 передают изображения, измерения и собственный статус. В исходном files-nightly.yml сводка только проверяет XML и хеши, не получает внешнее доверие и не запускает сравнение. Для интегратора подготовлен [патч workflow](../../../ci/fast29-nightly-rtl.patch). В пределах разрешённого каталога hics-files сам workflow не изменён. Из корня репозитория интегратору выполнить

```bash
git apply --check hics-files/ci/fast29-nightly-rtl.patch &&
git apply hics-files/ci/fast29-nightly-rtl.patch
```

После применения сводный runner получает HICS_VISUAL_SIGNERS из одноимённой переменной Actions. Это список доверенных подписантов, закрытый ключ не нужен. Сводка одним вызовом проверяет GitHub-контекст всех четырёх XML и повторяет проверку порядка колонок и сравнение списков и копирования для обоих гостей. Для признания эталона нужны visual-baselines/rtl-ar/{list,copy}/frame.png, соответствующий manifest.json и независимая manifest.json.sig. Штатный catalog.verify проверяет подпись через ssh-keygen для visual-reviewer и hics-visual-v1. Гостевой MATCH не заменяет локальное решение. В Development отсутствие доверенной библиотеки даёт UNREVIEWED. Строгий запуск с --require-match описан выше. Сам по себе успех Development не закрывает REQ-TEST-122.

По замечанию независимого аудитора nightly_replay также сверяет HEAD с запрошенной ревизией и отклоняет изменения входных файлов до создания результата. Локально из hics-files прошли `python3 -B scripts/visual/test_direction.py` (5 тестов), `python3 -B scripts/test_nightly.py` (15 тестов) и проверка применимости патча. Отрицательный контроль передаёт четыре синтетических XML со статусами MATCH, получает два UNREVIEWED через реальную политику без библиотеки и проверяет отказ строгого режима. Гостевые измерения, удалённый CI и положительное сравнение с утверждёнными изображениями не выполнялись.

## Подготовка к интеграции поверх 4841ffa8

### REQ-TEST-010

Независимая сверка с workflow подтвердила, что при изменениях hics-files/** раньше можно было потерять четыре запуска. Теперь для opened/synchronize строгий вход требует files-acceptance-evidence с семью заданиями, files-integration, files-review и files-task-gate. Для files-fuzz проверяются все 12 пар цели и манифеста, для pseudolocale обязателен pseudo-l10n. Эти два workflow условны. При совпадении их фильтров перечислить их в --expect, даже если они отсутствуют в выгрузке. Имена заданий матриц выведены из YAML, реальная выгрузка ещё нужна для сверки. Задание elapsed должно следовать за revisions, workspace и budgets и выполнить оба шага измерения.

В исходном files-pr-core.yml нет восстановления кэша между запусками. [Патч для интегратора](../../../ci/fast29-pr-cache.patch) кэширует только архивы registry/cache Cargo с отдельными ключами по системе, архитектуре, заданию и Cargo.lock. Контейнер workspace получает этот каталог через bind mount. При точном попадании pr_cache.py до запуска Cargo проверяет архивы прямых внешних зависимостей hics-fm-core по контрольным суммам Cargo.lock. Кэш не содержит target и не доказывает прогрев каждой зависимости или других workflow. Первое холодное выполнение остаётся диагностикой. При --warm-cache строгий вход требует успешного восстановления, подтверждения содержимого и профильного шага в указанном порядке в каждом из трёх заданий. Одного флага или успешного завершения job недостаточно. Журналы восстановления и подлинность выгрузки нужно проверить независимо.

### REQ-TEST-122

verify_direction.py запускает test_direction.py перед реальным приложением. Два синтетических сравнения ar дублировали строку PASS RTL comparison policy, которую scripts/acceptance.py требует ровно один раз для каждой локали. Вывод искусственной пробы теперь остаётся внутри теста. Проверено, что её stdout пуст, а тесты и проверки отрицательных результатов продолжают выполняться.

### Проверки и границы

* `python3 -B scripts/test-supply-duration.py` — 11 тестов. Отдельно проверены выпадение workflow и вариантов матрицы при согласованных total_count, пропуск шагов кэша, порядок elapsed и изменение содержимого архива. `python3 -B scripts/test-pr-duration.py` — 2 теста интервалов.
* `python3 -B scripts/visual/test_direction.py` — 5 тестов. `python3 -B scripts/test-acceptance.py Acceptance.test_direction_needs_native_arabic_and_ltr_control` — один адресный тест контракта вывода. Предыдущий прогон `python3 -B scripts/test_nightly.py` на 4841ffa8 — 15 тестов.
* Оба патча прошли git apply --check. На тексте workflow после применения в памяти проверены ci_reports.render, порядок шагов и bash -n для внешнего и внутреннего сценариев workspace и сводки nightly. Файлы workflow в этом дереве не изменялись. Docker, Actions cache, GUI и стенды не запускались.
* В трёх профильных матрицах дополнены только открытые строки NOT RUN. Перечисленные probes проверяют локальные контракты. Они не подтверждают внешнее исполнение. Ранее записанные build и PASS относятся к прежним проверкам.

### Одна заявка интегратору

Из корня репозитория после переноса изменений применить оба патча один раз и зафиксировать workflow на интеграционной ревизии. Если патч RTL уже перенесён, исключить его из обеих команд.

```bash
git apply --check hics-files/ci/fast29-pr-cache.patch hics-files/ci/fast29-nightly-rtl.patch
git apply hics-files/ci/fast29-pr-cache.patch hics-files/ci/fast29-nightly-rtl.patch
```

1. Для PR сохранить полные runs.json и страницы jobs первой попытки, как в [описании экспорта](test010-0901.md), журналы кэша и head SHA. На реальном тёплом запуске выполнить строгую команду REQ-TEST-010 выше. Условные --expect, --require-chapter и --require-major-bench сверить с изменёнными путями и настройкой стенда. SHA головы PR и SHA последующей интеграции записать раздельно.
2. Для REQ-TEST-120 приложить успешную матрицу и четыре XML одной плановой попытки интеграционного SHA. На соответствующем чистом checkout из hics-files повторить строгий разбор XML. Для REQ-TEST-122 нужны отдельно утверждённые rtl-ru, rtl-en и rtl-ar и доверенный HICS_VISUAL_SIGNERS. При их отсутствии зафиксировать отсутствие эталона и не выдавать кандидата за утверждённое изображение.
3. При наличии эталонов, приложения той же ревизии и четырёх XML в одном каталоге выполнить под общей блокировкой. APP задаёт путь к бинарнику, REPORTS — к XML. Затем интегратор выполняет единую приёмку и сверяет SHA перед решением о статусе.

```bash
set -eu
export TMPDIR=/var/tmp/dpfm/tmp CARGO_TARGET_DIR=/var/tmp/dpfm/target-base CARGO_INCREMENTAL=0
export HICS_VISUAL_MODE=release HICS_VISUAL_LOCK=release HICS_VISUAL_STABLE=rtl-ru,rtl-en,rtl-ar
: "${APP:?}" "${REPORTS:?}" "${HICS_VISUAL_SIGNERS:?}"
for lang in ru en ar; do
    python3 -B scripts/visual/catalog.py verify "visual-baselines/rtl-$lang"
done
out=$(mktemp -d "$TMPDIR/fast29-matrix-XXXXXXXX")
flock -w 900 /var/tmp/dpfm/qa.lock python3 -B scripts/visual/verify_direction.py "$APP" "$out/direction"
python3 -B scripts/visual/nightly_replay.py "$(git rev-parse HEAD)" "$out/replay" "$REPORTS"/nightly-*.xml --require-match
```

## 29 декабря, сверка с расписанием и проект приёмки

[Матрицы и проект записей трёх ID](fast29-matrix-admission.md) сохраняют исторические ссылки и partial. В scripts/nightly_schedule.py добавлена автономная проверка экспорта одной попытки. Входы и пути API указаны в проекте. Команда из hics-files на чистой интеграционной ревизии после получения всех файлов:

```bash
python3 -B scripts/nightly_schedule.py "$REPOSITORY" "$(git rev-parse HEAD)" "$RUN_JSON" "$JOBS_JSON" "$REPORTS"/nightly-*.xml
```

* python3 -B scripts/test_nightly.py — 16 тестов прошли. Новая синтетическая выгрузка проверяет совместно четыре XML и пять заданий, включая отказы при событии push, повторном runner_id, несовпадении имени, SHA или попытки, пропущенной публикации и отсутствии шага сводки.
* Локальный python3 -B с импортом scripts/acceptance_contract.py и вызовом plan(key, matrix, []) для каждого ID разобрал три матрицы. Сверены spec по source и line, все ссылки на файлы, сохранение прежних полей JSON, имена probes в проекте. Пока строки NOT RUN открыты, план 010 не включает script:supply, план 122 не включает script:nightly-receipts. В плане 120 есть script:nightly-receipts и script:ci-reports. Ни одна из этих проб сама не получает живой экспорт.
* git show HEAD:.github/workflows/files-nightly.yml — расписание 17 1 * * * UTC. Следующий плановый старт 29 декабря в 04:17 МСК после границы 04:00. В дереве нет выгрузок нужной попытки и тёплого PR. git ls-files 'visual-baselines/**' не вернул файлов. Доступ к внешним эталонам не подтверждён. Удалённые задания, GUI, сборку, полную приёмку и утверждение эталонов не выполнял.

## 29 декабря, после 04:00 МСК · REQ-TEST-120 и REQ-ENG-152

Срез GitHub только через GET. Оба workflow активны. Репозиторий Paperosino/ded-pihto-file-manager видит 0 исполнителей через actions/runners. В [единственном запуске расписания](https://github.com/Paperosino/ded-pihto-file-manager/actions/runs/52253519077) от 28 декабря 08:06:33 UTC на f637b7eee81c9e00b428feed971168a1eafc9145 четыре задания compatibility (1) … (4) остались queued с runner_id=0. Набор меток каждого задания соответствует агенту. Это другая ревизия, результатов нет.

У major-updates нет запусков. В actions/variables репозитория 0 переменных. Workflow main требует HICS_CHAPTER_PR_ENABLED=true, группу hics-pr-isolated и метку hics-chapter-pr-ephemeral. Для main API показывает protected=false, пустые обязательные статусы и пустой список применяемых правил. Нет подтверждения блокировки слияния при нарушении бюджета. Для приёмки нужны фактический major PR на выделенном исполнителе, полные измерения, проверка обязательности dependency-admission и доказательство отклонения регрессии. Статус публикации сам по себе не подтверждает содержание измерений или откат.

Команды повторной диагностики без изменения репозитория:

```bash
repo=Paperosino/ded-pihto-file-manager
gh api --method GET "repos/$repo/actions/runners?per_page=100" --jq .total_count
gh api --method GET "repos/$repo/actions/variables?per_page=100" --jq .total_count
for w in files-nightly major-updates; do
    gh api --method GET "repos/$repo/actions/workflows/$w.yml/runs?per_page=3" --jq '[.total_count,(.workflow_runs[]|[.id,.status,.event,.head_sha])]'
done
gh api --method GET "repos/$repo/actions/runs/52253519077/attempts/1/jobs?per_page=100" --jq '.jobs[]|[.name,.status,.runner_id,.labels]'
gh api --method GET "repos/$repo/branches/main" --jq '[.protected,.protection.required_status_checks.contexts]'
gh api --method GET "repos/$repo/rules/branches/main" --jq '[.[]|.type]'
```

Отрицательные тесты до правки воспроизвели ложный успех при несогласованных имени задания и метке агента, отсутствии назначенного runner, другой группе или метке, отсутствии проверки отчётов или публикации, нарушении порядка шагов. Теперь nightly_schedule.py сверяет имя с агентом. Для успешного bench в supply_duration.py обязательны ID исполнителя, группа, метка и три успешных шага по порядку. В проверке major PR обязательно передавать --require-major-bench к строгой команде PR выше, иначе штатный пропуск для PR без изменения зависимостей допустим.

После исправления python3 -B scripts/test_nightly.py — 16 тестов, python3 -B scripts/test-supply-duration.py — 12 тестов, git diff --check прошёл. Изменений на GitHub, сборок, GUI, запуска стендов и решения met не было.
