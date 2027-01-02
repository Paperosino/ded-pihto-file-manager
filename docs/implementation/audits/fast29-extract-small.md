# REQ-ARCV-076 · малое окно ZIP STORE

База b2294248 содержит параллельную синхронизацию из 8032b774. По данным
интегратора extract_small занял 5604 мс при пределе 1200 мс. Это общий
результат до данной правки. В archive391.log строки 40 и 114–116 подтверждают
предыдущие тесты синхронизации, прогресса, ошибок CRC и остановки. Они не
подтверждают новую ревизию и не объясняют длительность fsync.

## Что удалось исключить

В archive_budgets.py функция extraction_cases создаёт обычный ZIP STORE
из 10 000 плоских записей по 4096 байт. При успешном sendfile для каждой
записи write_unpublished выделял и обнулял отдельный вектор проверки CRC.
Весь его используемый диапазон затем заполнялся read_exact_at. Изменение
оставляет буфер у stage_small до конца подготовки одного окна. При росте
требуемой длины выделяется новый буфер, при уменьшении читается только
нужный префикс. Верхняя граница длины в малом окне равна 16 КиБ.
В очередь синхронизации этот буфер не попадает.

Если все 10 000 записей идут этим путём и лимит открытых файлов позволяет
окно 256, получается 40 выделений буфера вместо 10 000. Это расчёт числа
созданий непустого вектора по коду. Ни время аллокатора, ни доля задержки
от него не измерены. На меньшем окне результат зависит от лимита fd.

Для каждого файла остаются отдельный CRC, чтение реального назначения,
проверки прерываний, заголовков и архива, set_time, fsync до linkat,
порядок публикаций и синхронизация каталога. Вне малого окна прежний
write_unpublished передаёт пустой локальный вектор на один вызов.
Размер блока и исходное выделение vec![0; limit] для одиночного файла
сохранены. Путь больших файлов не использует буфер окна. lib.rs не менялся.

## Проверки интегратору

Локально выполнены план REQ-ARCV-076, git diff --check, rustfmt и контроль
диагностики REQ-TEST-006. Rust-тесты и release-бенчмарк здесь не запускались.
На общей ревизии из hics-files под qa.lock с локальным Cargo-кэшем выполнить
тесты. Для бенчмарка нужен штатный изолированный стенд files-archive-budgets
с дисковой ext4, 7z, FUSE и зависимостями главы 16. HICS_CHAPTER_EXT4 задаёт
интегратор. Отчёт и stderr сохраняются даже при превышении бюджета.

```bash
set -euo pipefail
export TMPDIR=/var/tmp/dpfm/tmp CARGO_TARGET_DIR=/var/tmp/dpfm/target-base CARGO_INCREMENTAL=0
cargo test --locked --offline -p hics-fm-backend-archive --lib extract::tests::
cargo test --locked --offline -p hics-fm-backend-archive --test extraction small_zip_
cargo build --offline --locked --release -p hics-fm-cli --bin hics-fm-cli
cargo build --offline --locked --release -p hics-fm-backend-local --example hics-fm-bench
out=$(mktemp -d "$TMPDIR/fast29-extract-small.XXXXXXXX")
printf '%s\n' "$out"
git rev-parse HEAD >"$out/revision"
failed=0
TMPDIR="${HICS_CHAPTER_EXT4:?}" "$CARGO_TARGET_DIR/release/examples/hics-fm-bench" archive >"$out/archive.json" 2>"$out/archive.log" || failed=1
python3 -B scripts/check-archive-budgets.py "$out/archive.json" || failed=1
exit "$failed"
```

Требуются три проверки extract::tests и три small_zip_ без пропусков.
Новая проверка меняет длину и содержимое, включает пустую запись,
повреждение последнего байта и короткое чтение. Сравнить open_ns,
plan_ns, write_ns и total_ns на одном стенде, отдельно проверить
extract_small ≤ 1 200 000 000 нс и полный отчёт главы. Результат одной
пробы не закрывает REQ-ARCV-076. Реестр и пороги сохранены.
