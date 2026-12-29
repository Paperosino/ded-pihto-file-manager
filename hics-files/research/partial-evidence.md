# Проверка открытых требований на ветке perf/research-389fa273

Более поздние [проверки Release](release-checks.md) дополняют этот срез.

База 389fa273. Изменения модели ec8480eb и 30676fdd, проверка отчётов
и геометрии c8f5cbc8. См. [Qt и память](reorder-cache.md) и
[повторные операции](projection.md). Субагенты проверили сортировку,
фильтр, выделение, бюджеты копирования, старта и памяти, затем по одному
аудитору на PR, nightly и RTL, зависимости, major и миграцию.
Ведущий внёс изменения, выполнил замеры и проверил результаты.

Все 12 ID остаются partial. План acceptance.py --plan --requirements
с перечисленными ниже ID дал DIAGNOSTIC only. Протоколы met не создавались.
Проверки запускались из hics-files в отдельных systemd-run --user --scope
с MemorySwapMax=0, до 2 ГиБ ведущему и до 256 МиБ каждому аудитору.
Диск Btrfs, отдельные TMPDIR и CARGO_TARGET_DIR, один job, offline.
Воспроизведение в отдельном каталоге на диске:

```bash
export TMPDIR=$(mktemp -d "$PWD/perf.XXXXXXXX")
export CARGO_TARGET_DIR="$TMPDIR/target" CARGO_BUILD_JOBS=1 CARGO_NET_OFFLINE=true
export CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --locked --offline -j1 -p hics-fm-testkit
kit="$CARGO_TARGET_DIR/debug/hics-fm-testkit"
export HICS_F01_SEED=3841
"$kit" verify many-small
mkdir "$TMPDIR/trace"
strace -ff -o "$TMPDIR/trace/p" -e trace=execve,ioctl,copy_file_range "$kit" verify many-small
grep -L '^execve(' "$TMPDIR"/trace/p.* | xargs -r grep -hc 'FICLONE.* = 0$'
cargo test --locked --offline -j1 -p hics-fm-testkit
cargo test --locked --offline -j1 -p hics-fm-vfs --lib
python3 -B scripts/core_isolation.py
python3 -B scripts/test-copy-perf.py
python3 -B scripts/test-oracles.py Oracles.test_window_budget_cannot_be_hidden Oracles.test_warm_renderer_budget_and_complete_frames
python3 -B scripts/test-ci-reports.py
python3 -B scripts/test_nightly.py
python3 -B scripts/visual/test_policy.py
python3 -B research/test_reports.py
python3 -B scripts/test-supply.py Supply.test_dependencies Supply.test_ci
python3 -B scripts/test-major-gate.py
python3 -B scripts/test-vfs-budgets.py
rm -rf "$TMPDIR"
```

## PERF

- REQ-PERF-171. Один debug verify на 30676fdd, 5000 × 4096 байт.
  VFS 582,797435 мс, cp 250,384302 мс, rsync 1920,716511 мс.
  VFS/cp 2,33. Требуется медиана 30 прогонов release на выделенном
  стенде ≤120 мс и ≤1,5× cp. Нельзя сравнивать этот запуск с прежними
  245,21 мс release как регрессию. Инвентаризация §7.2 прервана на
  подготовке тестов из-за отсутствия HICS_FM_TEST_SECOND_FS.
- REQ-PERF-172. Нужен замер F5 с прогрессом ≤250 мс, прежнее значение
  1489 мс и 87 синхронизаций. Verify обходит UI, журнал и Undo.
  Ослаблять гарантии записи по такому замеру нельзя.
- REQ-PERF-176. Прежние первый кадр 653,72 мс и интерактивность 716,46 мс
  выше 400 мс. Требуется эталонный Wayland. Проверены два теста оракулов
  кадров и окна, новых измерений старта нет.
- REQ-PERF-177. Прежние окна 716,62 / 1077,67 мс для 0 / 10 000 файлов
  выше 120 мс, вкладки 18,74 / 30,41 мс. Новый процесс через startDetached
  сохраняет отдельный профиль окна. Замена его общим процессом требует
  проверки изоляции и восстановления сессий.
- REQ-PERF-201. Оба verify вернули 79 окон, 5000 элементов, fallback=0.
  В отдельном strace у двух рабочих потоков VFS 2248 + 2752 успешных
  FICLONE. Ещё 5000 у процесса cp исключены по execve. Время под трассировкой
  не используется. Из 10 тестов оракула копирования и 4 testkit прошли все.
  Бюджет 120 мс не подтверждён.

### Команды для согласованного слота

Чистый выделенный стенд, отдельный дисковый TMPDIR и target, SOCK —
абсолютный путь к отдельному сокету Wayland. Переменную HICS_F01_RUNNER
задаёт владелец выделенного стенда. Локальный warm-профиль сам по себе
не удостоверяет эталонное оборудование. Проверки запускать последовательно.

```bash
cargo build --locked --offline -j1 --release -p hics-fm-testkit -p hics-fm-app
BIN="$CARGO_TARGET_DIR/release/hics-fm-app"
HICS_F01_SEED=3841 "$CARGO_TARGET_DIR/release/hics-fm-testkit" bench many-small > "$TMPDIR/series.json"
python3 -B scripts/check_copy_series.py "$TMPDIR/series.json" bench
bash qa/folder-state/layout.sh "$BIN" "$TMPDIR/probe" profile-normal
python3 -B qa/folder-state/batch-trace.py "$BIN" --parent "$TMPDIR"
python3 -B scripts/view-perf.py "$BIN" --warm-wayland "$SOCK" --opengl --strict-warm
for n in 0 10000; do
    python3 -B scripts/test-live-window.py "$BIN" --wayland "$SOCK" --strict --entries "$n"
done
cargo test --locked --offline -j1 -p hics-fm-qt --lib view_store::tests::legacy_tab_profile_round_trip_preserves_duplicate_slots -- --exact
```

## TEST

- REQ-TEST-010. Прошли 299 тестов ядра с проверкой системных вызовов,
  43 VFS, проверка отчётов 46 заданий и 138 XML. Внешняя проверка
  research/check_reports.py требует явных целочисленных run_id и
  run_attempt. Штатный расчёт допускает отсутствие попытки. Нужны данные
  тёплого PR по всем обязательным заданиям, включая perf, для 22 / 25 минут.
- REQ-TEST-120. Прошли 13 тестов nightly. Внешняя проверка дополнительно
  отвергает ненулевой errors, пустые имена и повтор исполнителя после
  удаления краевых пробелов. Два теста research/test_reports.py используют
  синтетические данные. Нужны 24 реальные конфигурации с четырёх runner
  одной попытки. Проверки запускаются вручную, CI не изменён.
- REQ-TEST-122. До правки test_direction_requires_three_distinct_aligned_rows
  падал на пропущенном смещении. После правки прошли 11 тестов visual policy,
  включая перекрытие, несовпадение центров и ложные маркеры прогресса.
  Требуются живые кадры и отдельно утверждённые эталоны rtl-ar, rtl-ru,
  rtl-en. Синтетические проверки геометрии не заменяют их.

Для имеющихся выгрузок, с независимой проверкой происхождения артефактов:

```bash
python3 -B research/check_reports.py --run "$RUN" --attempt "$ATTEMPT" pr jobs.json
python3 -B research/check_reports.py --run "$NIGHTLY" --attempt "$TRY" nightly "$SHA" shard-{1..4}.xml
```

## ENG

- REQ-ENG-147. cargo-deny отсутствует в PATH. Две локальные проверки
  политики прошли. Нужны четыре секции на PR и локальный повтор
  `cargo +1.99.0 deny --locked --offline check advisories bans licenses sources`.
- REQ-ENG-149. Все девять пар имя/версия из 18 строк remaining файла
  docs/qa/deny-20261227.json присутствуют в package текущего Cargo.lock
  (SHA-256 bd8e0113e6253956f2b7fca81403b742462e99344e35ff6fb9cbb23976959e6a).
  Снимок относится к другому lock. Точное число текущих срабатываний
  неизвестно. Нужны база, устранение или рассмотрение каждого предупреждения
  и независимый `cargo +1.99.0 audit --no-fetch --json`. cargo-audit
  отсутствует в PATH. Исключения не добавлялись.
- REQ-ENG-152. Прошли 10 тестов major и 7 VFS с 26 проверками отказа.
  Отдельные 13 бюджетов VFS требуют измерений с привязкой к SHA кандидата.
  Для полного сценария нужны специальные ФС, включая запрещённый здесь tmpfs,
  реальный major-PR и проверка отказа защиты ветки.
- REQ-ENG-162. Версия workspace 0.1.0, тегов нет. Тест схемы 1 создаёт
  профиль сам. Для migrate_from_previous_major нужен подлинный файл
  предыдущего MAJOR с установленным происхождением. Синтетический файл
  не добавлялся. Тест схемы включён в команды общего слота.
