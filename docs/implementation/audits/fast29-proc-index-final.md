# REQ-VFS-032 и REQ-VFS-033. Открытие индекса на e3904a9c

Проверка исходников не выявила повторного открытия сегментов через procfs.
В hics-fm-search/src/durable.rs все рабочие Index::open (124, 326, 814)
и Index::create (516) получают Catalog. Корневой каталог состояния открывает
resolution::state_directory. Внутри него durable/slot.rs:13–22 применяет
openat2 относительно родителя с BENEATH, NO_MAGICLINKS, NO_SYMLINKS и
NO_XDEV. Это граница внутри каталога, не утверждение о NO_XDEV при выборе
самого корня. Catalog::new дублирует fd. Catalog::file проверяет тип,
владельца и число ссылок. Segment::read_bytes читает с сохранённого fd
через read_exact_at. Изменять этот маршрут для удаления procfs оснований нет.

Три Index::open_in_dir в execution.rs:785,831 и lib.rs:1049 находятся под
cfg(test). Чтение /proc/self/status в durable.rs:879 служит измерителю RSS.
Оно не передаёт Tantivy имя сегмента. Старое слово mappings в имени теста
также не означает файловый mmap.

## Граница трассы

scripts/test-descriptor-trace.py проверяет подмену каталога, публикацию one
и pread64 исходного диапазона. В durable/directory.rs:199–228 вызывается
catalog.open_read напрямую. Этот случай не проходит через Index::open.
Для проверки именно этой границы можно использовать существующий малый
reader_rss с дочерним процессом (durable.rs:943). Дополнительная команда
нужна только при отсутствии такой трассы на интеграционной сборке.

```bash
set -euo pipefail
out=$(mktemp -d "$TMPDIR/index-open.XXXXXXXX")
echo "$out"
sha256sum "${SEARCH_LIBTEST:?}"
env -u HICS_FM_CATALOG_RSS_FULL -u HICS_FM_CATALOG_RSS_CHILD \
  timeout -k 5s 60s strace -ff -qq -s 256 -o "$out/calls" \
  -e trace=execve,open,openat,openat2,close,pread64,readlink,readlinkat \
  "$SEARCH_LIBTEST" --exact durable::tests::reader_rss::large_catalog --nocapture \
  2>&1 | tee "$out/result"
grep -E '^catalog_reader_small docs=32 bytes=[1-9][0-9]* segments=2 ' "$out/result"
```

SEARCH_LIBTEST должен указывать на libtest hics-fm-search нужного SHA.
Требуются успешное выполнение без пропуска, отдельный execve читателя,
открытие meta.json и файлов сегментов относительно закреплённых каталогов
с четырьмя флагами, позиционное чтение с полученных fd до close. Проверить
также потоки читателя и отсутствие переоткрытия через абсолютную либо
относительную таблицу self/fd или thread-self/fd. Одного маркера мало.
Эта проба не измеряет полный RSS и не закрывает другие операции VFS.

Локально выполнены сверка исходников через rg, проверка синтаксиса команды
и git diff --check. Сборка и трассировка не выполнялись. Статусы без изменений.

## Трасса отдельного читателя e3904a9c

Сервер Linux Mint 22.3, ядро 7.0.0-56, ext4, Rust 1.85.0. Для durable::tests::reader_rss::large_catalog использован малый сценарий без HICS_FM_CATALOG_RSS_FULL, 32 документа и два сегмента. Один тест прошёл, 96 отфильтрованы. SHA-256 исполняемого теста 1e1c97e17c90c784a7ca2060c449bd96872e1daa8bf31dbe30f85585b8a8a53e.

Второй execve создал читателя 1575533, поток теста 1575534. Дескриптор каталога 3 дублирован в 5, относительно него открыты meta.json дважды и 12 файлов сегментов. До закрытия учтены 72 успешных pread64, по 36 на сегмент. В двух потоках читателя повторного открытия сегментов через procfs не обнаружено. SHA-256 сохранённой трассы trace.tar.zst a5a1a035041bdfe271af68a09a8a2beb2f9330886cce8980ffda319ff2d14de3.

Серверный рабочий каталог, cgroup и служба удалены. Эта проверка касается только чтения существующего индекса. Она не доказывает покрытие inotify, других открытий O_PATH или бюджет памяти полного набора.
