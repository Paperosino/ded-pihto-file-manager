# REQ-VFS-032 и REQ-VFS-033. Проверка повторного открытия в KVM

На базе `7e55a9dd` восстановлен режим `--local` из `3667aa25`. В слиянии
`d92ac2b2` оба файла сценария побайтно совпадают с `3667aa25`. Повторно
применять слияние не нужно. Исходная проверка связанного файла сохранена.
С базы `93502b91` в той же форме остались тесты в `namespace.rs`,
`copy/reopen.rs`, `sys/xattr_fd.rs` и анализаторы `xattr_trace.py`,
`copy_reopen_trace.py`. Манифесты и зависимости изменились, поэтому
свидетельства прошлых сборок относятся только к ним.

## Сверка сохранённых журналов

Имена ниже даны относительно `/var/tmp/dpfm/integrate-b4a0255c`.
Гостевые отчёты cf371 повторно проверены встроенным анализатором
исходного режима, без сохранённых итоговых строк. В обоих гостях один
VFS libtest с SHA-256 `0b8abaf4d6a94689c0649641da93cb1714f7b1541c87c5dd467a3af5b9f4c41c`
проверял два независимых курсора для существующего Cargo.toml.

| Отчёт | SHA-256 | Допустимый вывод |
| --- | --- | --- |
| `run371/6.18.68-1-cachyos-lts.log` | `3782b55f018bcbb083f897af26cfbf8ee7455633c1c1df17c5e1d1791fa1e6e8` | Libtest прошёл. Анализатор вернул 1, O_EMPTYPATH дал EINVAL, последовало числовое открытие с resolve=0. Строгое условие не выполнено. |
| `run371/7.4.0-3-cachyos.log` | `6ea96a07fa459776712eff9076b13a647273a6f00467c805e3a79114790fc786` | Libtest и анализатор прошли. Два прямых O_EMPTYPATH с обязательными флагами. |
| `run371/full.trace` | `74ca2b46ab13c4041e67b902111892c3e8dd8be4e9dbf43431e811dd5e3574ce` | На хосте шесть xattr-тестов по cf371.log. Повторный разбор и отрицательные контроли xattr_trace.py прошли. Гостевые xattr этим не проверены. |
| `guest349-6.18.68-1-cachyos-lts` | `9948deae85a63600b7644331cf9a893b647334475f560bf2a1abdbb747107817` | Два теста копирования прошли без пропусков. |
| `guest349-7.4.0-3-cachyos` | `7c46667d38120bcbc09dce4178f88b01bdf461aa653990bb0f2832f5aebf48de` | Два теста копирования прошли без пропусков. |

В cf349 проверены `native_sources_decline_before_local_prefix_and_resume_per_file`
и `mixed_mounts_fall_back_to_individual_source_observations` для ext4,
vfat и ntfs3. Это сведения для OPS-132. Они не подтверждают время F5,
повторное открытие удалённых файлов или удержание таблицы procfs в окне.
Проверка окна из `2c9c6434` зависит от реализации `bc4783fe`. В исходной
базе `7e55a9dd` соответствующего libtest нет.

## Отдельная приёмка режима --local

Из hics-files под qa.lock с TMPDIR=/var/tmp/dpfm/tmp передать абсолютный
путь LOCAL_LIBTEST к единственному исполняемому артефакту hics_fm_backend_local
с profile.test текущей сборки. OUT должен быть новым каталогом на диске.
Каждое ядро проверяется независимо даже при отказе на первом.

```bash
set -euo pipefail
umask 077
mkdir "${OUT:?}"
git rev-parse HEAD > "$OUT/revision"
sha256sum "${LOCAL_LIBTEST:?}" > "$OUT/binary"
rc=0
for release in 6.18.68-1-cachyos-lts 7.4.0-3-cachyos; do
    HICS_FM_TEST_GUEST_RELEASE="$release" bash scripts/test-proc-empty-path-guest.sh --local "$LOCAL_LIBTEST" 2>&1 | tee "$OUT/$release.log" || rc=1
    sha256sum --check "$OUT/binary"
done
exit "$rc"
```

Требуются шесть точных имён xattr, проверка вызовов через закреплённый
дескриптор, затем две пробы после удаления имени и подстановки ссылки
либо другого файла. Для строгого результата нужны код 0 и маркеры
`PASS guest verified symlink xattrs`, `GUEST ROUTES … copy direct direct cursors empty-path`
и `PASS strict guest detached copy and cursors` для указанного ядра.
Первый маркер подтверждает только xattr. Числовой резервный путь оставляет
строгое требование открытым. При восстановлении гостевые запуски не
выполнялись, статус требований не менялся.
