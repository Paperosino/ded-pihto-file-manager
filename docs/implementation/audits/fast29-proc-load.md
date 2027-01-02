# Фоновая индексация и procfs на 5673c54d

REQ-SEC-020, REQ-SEC-021, REQ-VFS-032, REQ-VFS-033.
В background::paused прямое чтение абсолютного имени /proc/loadavg заменено
на resolution::load_average. Корень procfs закрепляется через endpoint с
проверкой PROC_SUPER_MAGIC. Общий для loadavg, mounts и mountinfo proc_file
открывает лист относительно fd с BENEATH, NO_MAGICLINKS, NO_SYMLINKS,
NO_XDEV и NOFOLLOW. Повторы EAGAIN ограничены тремя через retry.
Из первых 128 байт берётся законченное поле минутной нагрузки. Если
получить его нельзя, сохраняется прежний переход к проверке питания.
Бюджет чтения mountinfo, монитор и инвалидация не менялись.

Локально python3 -B с ctypes на Linux x86_64 проверил openat2 с масками
14 для proc и 15 для листа, fstatfs и чтение конечного числа из loadavg.
Для self/stat получен ELOOP, для ../etc/passwd получен EXDEV.
Это проба ядра. Rust и strace на данной ветке не запускались.

## Интеграционная проверка

Из hics-files в очереди QA на итоговом SHA с дисковым TMPDIR.
VFS_LIBTEST указывает на исполняемый файл из первой команды.

```bash
set -euo pipefail
cargo test --offline --locked -p hics-fm-vfs --lib --no-run
cargo check --offline --locked -p hics-fm-search --lib
out=$(mktemp -d "$TMPDIR/proc-load.XXXXXXXX")
echo "$out"
sha256sum "${VFS_LIBTEST:?}"
for test in resolution::tests::load_average_uses_confined_proc_entry mounts::tests::mount_tables_use_one_proc_task_and_refuse_redirects; do
    strace -f -qq -s 256 -o "$out/$test.trace" -e trace=open,openat,openat2,fstatfs,close "$VFS_LIBTEST" --exact "$test" --test-threads=1 | tee "$out/$test.log"
    grep -Fx "test $test ... ok" "$out/$test.log"
done
```

Проверить оба открытия loadavg относительно проверенного procfd с четырьмя
флагами, оба отрицательных случая и прежние относительные mounts/mountinfo.
Пропуск, абсолютный лист, потеря флагов или более трёх повторов недопустимы.
В этой пробе нет гонки rename или проверки всех операций внутри тома.
Она не устраняет числовой переход с resolve=0 на старом ядре.
