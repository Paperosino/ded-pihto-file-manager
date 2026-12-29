# Проверка сбора бюджетов на базе 3f7640ae

- REQ-PLAN-003 и REQ-ENG-152. В §4 главы 19 найдено 59 имён и 34 маршрута. Сборщик проверяет фактические Btrfs и ext4. До записи каждой группы проверяет состав, значения, вердикт и сериализацию. Ошибка группы оставляет её в failures, сохраняет остальные группы и завершает запуск с ошибкой. Проверка пропущенных кадров теперь общая для полного отчёта, переносимых PR и major. Превышение в диагностике остаётся измерением, в major блокирует кандидата.
- REQ-PERF-006. Перед повтором маршрутов проверяется также ext4. Комплект требует заявленный режим записи, ровно 59 ожидаемых SVG и manifest.json в обычном каталоге. Бюджеты одного маршрута используют одну запись. Тестовые SVG не доказывают получение настоящих профилей.
- REQ-ARCV-076. Проверяющий ограничивает чтение JSON до 64 КиБ и JUnit до 4 КиБ, отклоняет ссылки и посторонний текст в вердикте. Штатный TMPDIR стенда для главы 19 расположен на Btrfs. Для архивного замера нужен ext4 на NVMe. Патч ci/fast29-archive.patch передаёт отдельный TMPDIR только процессу замера под qa.lock. Файл workflow выше разрешённого каталога, патч проверен через git apply --check и не применён.

## Локальная проверка из hics-files

Выполнены 46 тестов на фикстурах, проверка покрытия и git diff --check.

```bash
export TMPDIR=/var/tmp/dpfm/tmp CARGO_TARGET_DIR=/var/tmp/dpfm/target-base CARGO_INCREMENTAL=0
for test in chapter-bench chapter-flames chapter-pr major-gate archive-budgets; do
    python3 -B "scripts/test-$test.py" || exit 1
done
python3 -B scripts/chapter_bench.py --coverage
git diff --check
```

## Интегратору

Из корня дерева после переноса коммита, до фиксации workflow выполнить

```bash
git apply --check hics-files/ci/fast29-archive.patch &&
git apply hics-files/ci/fast29-archive.patch
cd hics-files
python3 -B scripts/test-archive-budgets.py
```

На чистой интегрированной ревизии выделенного стенда с perf, FlameGraph, Btrfs и ext4 NVMe выполнить из hics-files

```bash
set -eu
export TMPDIR=/var/tmp/dpfm/tmp HICS_CHAPTER_EXT4=/var/tmp/dpfm/ext4
export CARGO_TARGET_DIR=/var/tmp/dpfm/target-perf CARGO_INCREMENTAL=0
out=$(mktemp -d "$TMPDIR/fast29-XXXXXXXX")
flock /var/tmp/dpfm/qa.lock bash scripts/run-chapter-ci.sh "$out/chapter.json"
python3 -B scripts/supply_bench_pr.py --job dedicated "$(git rev-parse HEAD)" "$out/chapter.json"
flock /var/tmp/dpfm/qa.lock python3 -B scripts/chapter_profiles.py "$out/chapter.json" "$out/graphs"
python3 -B scripts/chapter_profiles.py --check "$out/chapter.json" "$out/graphs"
```

Статусы остаются partial. Нужны реальные опубликованные архивные измерения и JUnit одной попытки, профили текущего SHA, результаты всех PR-задач и полный прогон major с отказом при превышении. Сборки, удалённый CI и общая приёмка здесь не запускались.

## Вторая волна поверх 025bab38 · REQ-PERF-006 и REQ-PLAN-003

Маршрут sort вызывал весь T7. Даже сбой MIME прерывал измерение сортировки.
В самом view_budget превышение 120 мс на одном ключе прерывало цикл до
получения остальных ключей и медиан. Это касалось также повторов под perf.

Для §4 отдельный аргумент --chapter-sort запускает сортировку и проверку
порядка на 100 000 строках для Name, Size, Modified. После прогрева собираются
20 значений каждого ключа. В отчёт входят все три серии с медианой и p95.
Порог остаётся 120 мс по худшей медиане, превышение видно в диагностике и
отклоняет major. Старые отчёты без series читаются по прежней схеме.
Общий сборщик маршрутов сохраняет pending и failures для PR и выделенного
стенда, в том числе при некорректном типе данных одного маршрута.

В performance.yml обычный T7 собирает все examples самостоятельно. Режим
без аргументов и вызов с --message-format json из test-view-budgets.py
сохраняют проверку каждого запуска и preview. Убраны только три посторонних
examples из сборок главы 19. В files-nightly.yml вызывается nightly.py
с отдельным временным target. Nightly и workflow не изменены.

Локальные проверки второй волны (44 теста без реальных измерений)

```bash
for test in chapter-bench chapter-flames chapter-pr major-gate perf-gate; do
    python3 -B "scripts/test-$test.py" || exit 1
done
git diff --check
```

В дополнение к командам стенда выше интегратору проверить оба режима
после сборки release/examples/view_budget на чистой ревизии

```bash
"$CARGO_TARGET_DIR/release/examples/view_budget" --message-format json
python3 -B scripts/chapter_bench.py --run 'Сортировка 100 000 записей'
```

На локальном хосте отсутствуют perf, stackcollapse-perf.pl, flamegraph.pl и
/var/tmp/dpfm/ext4. Компиляция и запуск Rust не входили в разрешённую
проверку. Фактические значения и профили новой ревизии не получены.

## Исправление после аудита 9dba4a94

REQ-PERF-006, REQ-PLAN-003, REQ-ENG-152. До исправления удаление series при
value=120 и exceeded=false давало три ложных допуска в тестах major,
dedicated PR и hosted files. После исправления все три пути, сборщик и
планировщик профилей требуют ровно Name, Size, Modified и пересчитывают
сводки по 20 положительным целым значениям на ключ. Проверка полного T7
по-прежнему принимает также остальные показатели.

Исключение для чтения старого формата действует только в chapter_ci.py
--verify по SHA-256 исходных байтов фиксированного chapter-four.json.
Поля входного JSON его не включают. Проверка изменения кода относительно
измеренной ревизии сохраняется. Архив не изменён. Общая тестовая фикстура
подставляет синтетические серии на границе только в памяти.

Выполнены 47 тестов из пяти наборов второй волны и git diff --check.
Целевое воспроизведение трёх отказов выполняется командой

```bash
python3 -B scripts/test-major-gate.py Admission.test_major_rejects_missing_sort_series Admission.test_pr_reports
```

Эти проверки подтверждают отбраковку неполных отчётов. Реальные измерения
и приёмка по-прежнему требуют стенда.

## Сверка исходных замеров после 42fde2da

REQ-PLAN-003, REQ-ENG-152, REQ-PERF-006. На тестовой копии отчёта замена
итогов many-large, many-tiny, single-nvme и двух строк listing на предел
с exceeded=false проходила при неизменённых временах и счётчиках. Теперь
проверяются оба исходных времени для каждого отношения к cp, медиана пяти
тёплых замеров, сумма и состав вызовов strace. Проверка F5 стала общей для
обеих сред. Полный отчёт сохраняет все три измерения и последовательности
доставки снимков Qt. Для many-small проверяются дерево, 79 окон, все 5000
элементов, отсутствие fallback и время VFS. Лимиты главы 19 сохранены.

После 34 маршрутов остаётся pending=["environment"] до повторной проверки
среды. При изменении окружения остаётся отказ, при сбое самой пробы остаётся
незавершённый отчёт. Ни один из них не подходит для проверки PR, допуска
major или генерации профилей. Для PR и major нужны заново собранные отчёты.
Архив и центральные результаты приёмки не изменены.

Проверено 54 разных теста на фикстурах. Первый цикл прошёл с 53 тестами,
затем отдельно прошёл новый тест трассы F5. Также прошёл git diff --check.

```bash
for test in chapter-bench chapter-flames chapter-pr major-gate copy-perf; do
    python3 -B "scripts/test-$test.py" || exit 1
done
python3 -B scripts/test-chapter-bench.py Benchmarks.test_dedicated_f5_keeps_delivery_trace
git diff --check
```

### Единая заявка интегратору по четырём ID

На чистой интеграционной ревизии выполнить команды выделенного стенда
из первого раздела. До применения патча проверить, не перенёс ли интегратор
изменение TMPDIR в files-archive-budgets.yml самостоятельно. На стенде
проверить раздельные каталоги Btrfs и ext4 на NVMe, FUSE, strace, perf,
stackcollapse-perf.pl и flamegraph.pl. Получить из соответствующих запусков
CI следующие комплекты. Не смешивать попытки и SHA.

1. REQ-ARCV-076. Нужен Archive performance budgets со всеми 13 замерами,
   SHA-256 исходного archive.json из задания archive и опубликованным JUnit
   той же попытки. В ARCHIVE_DIR и VERDICT_DIR указать распакованные
   артефакты, в ARCHIVE_SHA256 исходную сумму до публикации.
2. REQ-PERF-006. Нужен chapter-profiles на проверяемом HEAD. REPORT и
   GRAPHS указывают на скачанный отчёт и каталог из того же комплекта.
3. REQ-PLAN-003. Нужны включённый HICS_CHAPTER_PR_ENABLED, выделенная
   одноразовая VM, успешная проверка 59 результатов и пять переносимых
   частей на одном merge SHA. В PR_DIR сложить JSON под именами ниже.
   Сверить происхождение артефактов и факт запуска на PR по журналам CI.
4. REQ-ENG-152. На изолированном кандидате с реальным изменением зависимости
   проверить полный major-updates, исходный HICS_PR_BASE, доверенный
   HICS_PERF_BASELINE, статус bench и dependency-admission, три отчёта и
   отказ в продвижении при нарушении. Не запускать повторно тяжёлые проверки,
   если есть полные результаты нужной ревизии. Отказ в продвижении сам по
   себе не доказывает откат уже применённого изменения.

Проверка выгрузок из hics-files в соответствующих checkout

```bash
python3 -B scripts/check-archive-budgets.py "$ARCHIVE_DIR/archive.json" \
    --published "$ARCHIVE_SHA256" "$VERDICT_DIR/result.xml"
python3 -B scripts/chapter_profiles.py --check "$REPORT" "$GRAPHS"
python3 -B scripts/supply_bench_pr.py "$MERGE_SHA" "$PR_DIR/dedicated.json" \
    "$PR_DIR/ui.json" "$PR_DIR/services.json" "$PR_DIR/files.json" \
    "$PR_DIR/progress.json" "$PR_DIR/million.json"
```

Команда задания bench внутри выделенной VM из major-updates.yml

```bash
python3 -B scripts/major_gate.py "$RUNNER_TEMP/major-$GITHUB_RUN_ID-$GITHUB_RUN_ATTEMPT.json" "$GITHUB_SHA"
```

Здесь не запускались сборки, GUI, измерения, удалённые задания или общая
приёмка. Наличие внешних артефактов и статусы публикаций не подтверждены.
Все четыре требования остаются partial до решения интегратора.
