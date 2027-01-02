# Метаданные и привязка открытий к дескриптору

База 8730ad82. REQ-SEC-020, REQ-SEC-021, REQ-VFS-032, REQ-VFS-033.
Граница REQ-META-060 сохранена. Изменения только в hics-fm-meta.
Статусы, ТЗ, общий VFS, Qt и движок операций не менялись.

## Наблюдения и изменения

- В own::edit_inspected после admit использовался symlink_metadata по
  пользовательскому пути. При переименовании родителя и установке ссылки
  на тот же каталог конечный dev/ino и ctime сохраняются. Теперь Target
  повторно проверяет всю цепочку от удерживаемого корня через openat2 с
  BENEATH, NO_MAGICLINKS и NO_SYMLINKS. Исчезновение или перенаправление
  во время допуска даёт Conflict. Ошибка после записи сохраняет Written.
  Исходная проверка снимка и проверка атрибута после записи остаются.
- Обычный файл сначала закрепляется O_PATH без перехода по ссылке. Второй
  openat2 с NOFOLLOW, NONBLOCK и NOCTTY получает читаемый fd относительно
  того же dirfd. До чтения сверяются тип, устройство, inode и mount ID.
  Подмена не даёт работать с чужими данными. Для каталога открывается
  точка от закреплённого fd. Для дочерних записей RenamePlan сохранён
  NO_XDEV. Повторы EAGAIN выполняет штатный resolution::retry, максимум
  три повтора. Палитра тегов использует тот же маршрут.
- В рабочем коде meta нет открытия через procfs и вызовов xattr по пути.
  Список имён, чтение и запись используют flistxattr, fgetxattr, fsetxattr.
  Вход через ссылку отвергается, обход тегов её пропускает. Исключение
  из §6.3 главы 08 для копирования O_PATH-симлинка в backend-local не
  расширялось. Переданный в record_open дескриптор остаётся источником
  статистики открытия.
- Для meta.sqlite и index.sqlite3 каталог проверяется через state_directory.
  Создание относительно каталога исключительное, существующая база
  проверяется через O_PATH. До и после подключения сверяются каталог,
  файл, владелец, режим, число ссылок файла и типы служебных файлов.
  Восстановление обрезанного индекса миниатюр повторно сверяет writable
  fd и отсутствие журналов перед set_len.

## Локальные проверки

На диске Btrfs проведена изолированная проверка поведения ядра. При
замене каталога ссылкой на переименованный оригинал прежний lstat
действительно видит прежние dev, ino и ctime_ns. После замены имени файла
маркер остался доступен по fd, у нового объекта его нет. Это синтетический
сценарий на уровне ОС. Реализация Rust здесь не запускалась.

```bash
findmnt -no FSTYPE -T crates/hics-fm-meta
python3 -B - <<'PY'
import os, tempfile
from pathlib import Path
with tempfile.TemporaryDirectory(dir="crates/hics-fm-meta") as d:
    base = Path(d).resolve()
    parent = base / "parent"
    parent.mkdir()
    path = parent / "file"
    path.write_bytes(b"original")
    with path.open("rb") as f:
        fd = f.fileno()
        os.setxattr(fd, "user.hics.marker", b"before")
        a = os.fstat(fd)
        parent.rename(base / "moved")
        parent.symlink_to(base / "moved")
        b = path.lstat()
        assert (a.st_dev, a.st_ino, a.st_ctime_ns) == (b.st_dev, b.st_ino, b.st_ctime_ns)
        path.rename(base / "saved")
        path.write_bytes(b"replacement")
        assert "user.hics.marker" in os.listxattr(fd)
        assert "user.hics.marker" not in os.listxattr(path)
        assert os.getxattr(fd, "user.hics.marker") == b"before"
PY
rustfmt --edition 2024 --check crates/hics-fm-meta/src/{cache,file,own,rename,thumbs}.rs
git diff --check
```

Форматирование и diff прошли. Статический просмотр до тестовых модулей
подтвердил наличие трёх fd-вызовов xattr и флагов WALK, отсутствие
resolution::read_pin, прямых путей procfs, symlink_metadata и пустого
ResolveFlags. Внешние границы ниже этим не проверяются.

## Передача интегратору

Из hics-files в общей очереди QA на диске выполнить на интеграционной
ревизии. Выделить TMPDIR и CARGO_TARGET_DIR по правилам стенда.

```bash
set -eu
cargo clippy --locked --offline -j1 -p hics-fm-meta --all-targets -- -D warnings
cargo test --locked --offline -j1 -p hics-fm-meta
cargo build --locked --offline -j1 -p hics-fm-cli --bin hics-fm-cli
cli="$CARGO_TARGET_DIR/debug/hics-fm-cli"
python3 -B scripts/test-own-metadata.py "$cli"
python3 -B scripts/test-metadata-patches.py "$cli"
python3 -B scripts/test-tag-rename.py "$cli"
```

В выводе libtest проверить шесть новых тестов, а также существующие
metadata_rejects_redirects_and_keeps_original_inode, тесты tag_rename,
opened_xattr и восстановления индекса. Для трассы META_TEST обозначает
путь к libtest данной ревизии из Cargo JSON.

```bash
trace=$(mktemp "$TMPDIR/fast29-meta-XXXXXXXX")
strace -f -qq -s 512 -o "$trace" -e trace=open,openat,openat2,statx,flistxattr,fgetxattr,fsetxattr \
    "$META_TEST" file::tests:: own::tests:: cache::tests:: --test-threads=1
```

**Нужна синхронизация внешнего оракула.** В scripts/test-path-boundaries.py
строки 13–17 пока требуют thread-self/fd и открытие числового компонента
с resolve=0 для meta. Этот скрипт вне границы правок. Для случая meta
ожидать успешные O_PATH и читающий O_NONBLOCK на одном относительном
имени root/original с одинаковым dirfd и строгими флагами, затем открытие
точки каталога. Отклонять числовое переоткрытие через procfs с resolve=0.
Другим пакетам оставить их проверки. После синхронизации выполнить

```bash
python3 -B scripts/test-path-boundaries.py --meta "$META_TEST" --storage "$STORAGE_TEST" --local "$LOCAL_TEST"
```

SQLite по-прежнему получает имя с SQLITE_OPEN_NOFOLLOW через rusqlite.
Проверки до и после вызова не исключают кратковременную подмену с возвратом
исходного имени внутри SQLite. Само переоткрытие обычного файла и проверка
идентичности также раздельны. Открытие объекта, подменённого между ними,
может произойти до отказа, но данные и xattr до сверки не читаются.
Смена имени между последней проверкой и fsetxattr не перенаправляет запись
с удерживаемого inode. Результат после публикации требует проверки.
Сборка, libtest, CLI, трассировка и полная приёмка переданы интегратору.
