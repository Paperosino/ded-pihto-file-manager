# REQ-PERF-171 и REQ-PERF-201. Пофайловое копирование на базе 87149eb3

## Наблюдение

В доступных результатах интеграции trace363 фиксирует O_TMPFILE и успешный
FICLONE в тесте private_window_rejects_growth_before_rename_can_hide_it.
Там меняется источник, а фильтр не включает ftruncate и fchmod.
Эта трасса не измеряет пофайловую публикацию. Свежей серии many-large
с этими вызовами и таймингами в результатах блока не найдено.

В hics-fm-testkit/src/main.rs функция sample направляет 1000 файлов
по 5 МиБ в copy_file с private_data, поскольку предел окна равен 1 МиБ.
На базе в copy/execute.rs условие verified.is_some() для этих вызовов
всегда ложно. Даже после полного клонирования анонимного файла с правами
0600 выполнялись set_len, set_permissions, metadata и отдельный statx
для published_identity. Это следует из ветвления кода.

## Изменение и границы

Пофайловый путь проверяет ФС открытого анонимного файла через
batch_filesystem. В окне остаётся уже имеющаяся проверка. На Btrfs,
ext4 и XFS с быстрым ответом и без сохранения метаданных и строгой
синхронизации verify_private_stage подтверждает длину, права и inode.
При других правах нужен chmod и повторный снимок. Неполная маска
требует дочитать недостающие поля. Хвост из дыр по-прежнему требует
установить длину. Сохраняются проверка EOF у одиночной копии, обе
ранние проверки источника, принудительное обновление перед публикацией,
отмена и публикация без перезаписи. Direct и именованная стадия исключены.

При 1000 успешных клонах с полными полями и исходным режимом 0600
расчёт даёт минус 1000 ftruncate, 1000 fchmod и 1000 чтений metadata
при добавлении 1000 fstatfs. Время fstatfs зависит от ФС. При медленном
ответе или отказе используется полный путь с расходом на дополнительную
пробу. Для many-small с 79 принятыми окнами экономии не ожидается.
Зачёт порогов и ускорение по этим расчётам не установлены.

## Проверки интегратору

Из hics-files под общей блокировкой QA на дисковой Btrfs с поддержкой
клонирования, cp, rsync, strace и локальным кэшем Cargo. Для сравнения
на базе и кандидате собрать соответствующий testkit и выполнить verify
с тем же seed. Нужен запас под источник, копию и трассы.

```bash
set -euo pipefail
export TMPDIR=/var/tmp/dpfm/tmp CARGO_TARGET_DIR=/var/tmp/dpfm/target-base CARGO_INCREMENTAL=0
cargo test --locked --offline -p hics-fm-backend-local --lib copy::execute::tests::
cargo test --locked --offline -p hics-fm-backend-local --test copy --test copy_window --test copy_metadata
cargo build --locked --offline --release -p hics-fm-testkit
kit="$CARGO_TARGET_DIR/release/hics-fm-testkit"
out=$(mktemp -d "$TMPDIR/fast29-vfs-cost.XXXXXXXX")
printf '%s\n' "$out"
git rev-parse HEAD >"$out/revision"
export HICS_F01_SEED=87
for name in many-large many-small; do
    mkdir "$out/$name"
    strace -ff -qq -s 512 -e trace=execve,clone,clone3,openat2,statx,newfstatat,fstat,fstatfs,ftruncate,fchmod,ioctl,copy_file_range,linkat -o "$out/$name/calls" "$kit" verify "$name" >"$out/$name/verify.json"
done
python3 -B crates/hics-fm-backend-local/tests/copy_window_trace.py "$out/many-small"
```

Для many-large требуются fallback=1000, windows=items=0, проверенные байты
и 1000 публикаций VFS. Считать операции только по fd анонимной стадии от
openat2 до linkat в потоках testkit с CLONE_THREAD, исключив cp и rsync.
Проверить также private_single_verifies_sparse_tail_and_publication_identity
и private_policy_excludes_metadata_and_sync. Время сравнить отдельно без
strace на принятом эталонном стенде с 30 повторами bench many-large и
bench many-small. При регрессии из-за fstatfs пересмотреть допуск.
Локально выполнены план приёмки, контроль диагностик REQ-TEST-006,
форматирование и git diff --check. Rust, трассы и замеры переданы
интегратору. Статусы требований не менялись.

## Сверка после восстановления f2527977

На ext4 прошли 70 тестов copy:: библиотеки, 11 интеграционных тестов
copy и строгий Clippy hics-fm-backend-local. В том числе проверены
разреженный хвост, идентичность публикации и исключение каждого флага
сохранения метаданных или строгой синхронизации. Ветка одиночной копии
проверяет файловую систему выходного дескриптора. Прямая запись и
именованная стадия исключены. Это не измерение ускорения и не подтверждение
выполненного FICLONE на ext4.
