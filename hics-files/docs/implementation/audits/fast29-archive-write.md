# REQ-KBD-131 §8.2.4 и REQ-ARCV-172 · явное добавление в архив

База дельты 53f0e6cc поверх 862b2a6c. Первая проба ошибочно требовала
изменения ZIP через обычную вставку в виртуальном каталоге. В журналах
/var/tmp/dpfm/integrate-b4a0255c/kbd7/archive-write/{add,replace}.log
до и после Ctrl+V видны volumeReadOnly=1, notice=1, writableLocation=0,
pasteEnabled=0. Повторное чтение двух исходных ZIP через Python zipfile
подтвердило сохранность keep.dat (CRC 205666962) и исходного change.bin
во втором архиве (CRC 1885819234). Это данные первой ревизии.

В docs/spec/16-archives.md §9.1, §9.4 и §10.1 режим каталога допускает
только чтение. Добавление требуется для ZIP и несжатого TAR. При переписывании
нужно подтверждение с оценкой объёма. Привязка Ctrl+V не предписана.
В исходном Qt были создание TAR и AES ZIP, но отсутствовал явный вызов
Edit::Add, доступный через crates/hics-fm-cli/src/archive_edit.rs.

## Реализация

В одной локальной папке выделить два обычных файла, один из них с расширением
.zip или .tar. В меню выделения или через Ctrl+Shift+P выбрать «Добавить файл
в существующий архив…». Диалог показывает источник, архив и суммарный размер.
Фокус на отмене. Esc отменяет, Tab до «Добавить файл» и Space подтверждают.
Фоновая операция использует edit::apply(Edit::Add), канал отмены и отчёта
существующей операции с архивом. Повторяющееся имя отклоняется без замены.
Произвольная запись, FUSE, обычная вставка, backend-archive и реестр не менялись.

До запуска повторно проверяются выделение и папка. На рабочем потоке оба пути
открываются через openat2 без симлинков, проверяются тип и LocalIdentity.
Дескрипторы удерживаются до окончания apply. API apply заново разрешает пути
и проверяет собственные дескрипторы. Это оставляет интервал между проверкой
выделения и открытием внутри backend. Сквозная привязка исходных двух
идентификаторов внутри транзакции потребовала бы расширения API backend.
Не заявлены добавление зашифрованных записей, Undo и замена члена из GUI.
Добавление не допускает два возможных архива, вложенный путь, ссылки и
имена вне UTF-8. CLI replace проверяется отдельно от клавиатурного сценария.

## Локальные проверки

Прошли 26 синтетических случаев, синтаксис C++, разбор QML, rustfmt,
переводы, проверка сообщений утверждений и diff. Новых запусков GUI,
Cargo build/test, серверов или CI здесь не было.

```sh
export TMPDIR=/var/tmp/dpfm/tmp
python3 -B qa/keyboard/archive-write.py --self-test
g++ -std=c++20 -Wall -Wextra -Werror -fPIC -fsyntax-only qa/keyboard/archive-write.cpp $(pkg-config --cflags Qt6Quick Qt6Test)
/usr/lib/qt6/bin/qmlformat -s qmlformat.ini qml/Hics/Files/HicsFileManager.qml >/dev/null
rustfmt --edition 2024 --config skip_children=true --check crates/hics-fm-qt/src/model.rs crates/hics-fm-qt/src/model/namespace_edits.rs
bash scripts/update-translations.sh --check
python3 -B -c 'import sys,runpy;sys.path.insert(0,"scripts");g=runpy.run_path("scripts/check-test-suite.py");print(*g["check_assertion_messages"](),sep="\n")'
git diff --cached --check
```

## Интегратору

Из hics-files, после разморозки и сборки на интеграционной ревизии. Если
каталоги уже изменились, объединить TS по исходным строкам и выполнить
bash scripts/update-translations.sh --write на объединённом QML. Нужны
Python 3, bwrap с пользовательскими пространствами имён, findmnt, timeout,
g++, pkg-config, Qt6Quick, Qt6Test и диск Btrfs или ext4.

```sh
set -e
export TMPDIR=/var/tmp/dpfm/tmp CARGO_INCREMENTAL=0
flock -n /var/tmp/dpfm/qa.lock cargo test --offline --locked -p hics-fm-qt archive_add_refuses_replaced_source_and_target
flock -n /var/tmp/dpfm/qa.lock cargo build --offline --locked -p hics-fm-app -p hics-fm-cli
out="/var/tmp/dpfm/archive-write-$(git rev-parse --short HEAD)-$$"
flock -n /var/tmp/dpfm/qa.lock python3 -B qa/keyboard/archive-write.py "$CARGO_TARGET_DIR/debug/hics-fm-app" "$out"
flock -n /var/tmp/dpfm/qa.lock python3 -B qa/keyboard/archive-write.py --cli "$CARGO_TARGET_DIR/debug/hics-fm-cli" "$out-cli"
```

Проверить фактическое выполнение Rust-теста подмены. GUI должен дать шесть
успехов. add/replace проверяют сохранность исходного ZIP при Ctrl+V, zip/tar
выполняют явную команду и проверяют новые байты и соседа, cancel и duplicate
требуют неизменного архива. Отдельно CLI должен дать два успеха для добавления
и замены ZIP. Для записи проверяются старый открытый fd, новый inode, единичный
IN_MOVED_TO, точный состав, размеры, байты и CRC ZIP либо чтение TAR через
tarfile. Проверяется публикация имени, без имитации сбоя питания.
Без интеграционного прогона фактическая приёмка остаётся открытой.
