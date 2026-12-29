# REQ-KBD-001 — §13, строка 76, Ctrl+Alt+L

База 0887c006. В docs/spec/14-keyboard.md закреплено сочетание для создания ссылки в представлении. tests/keyboard/EXCEPTIONS.md указывает на отсутствие доказательства реальной цели. Центральные таблицы и статусы оставлены интегратору.

## Решение

Команда createLink создаёт символические ссылки в активном локальном каталоге. Тип и место указаны в меню выделения и палитре. Выбрана символическая ссылка, поскольку для неё можно проверить буквальный путь назначения. Отдельная операция жёстких ссылок сохраняется в исходном диалоге. Сочетание использует keysFor, fileShortcutScope и реестр действий. Автоповтор отключён.

Для выделения с идентификаторами источников PasteJob.inspectDrop асинхронно получает снимок каталога. Обработчик отклоняет недоступную цель, смену панели или адреса, открытый модальный диалог и занятую очередь. Вызов startFrozen с операцией link и keepBoth использует существующий link_batch, его проверку идентичности и подбор свободного имени. Оригиналы остаются на месте. Буфер обмена, очередь DnD, правила запрета обычного сброса в исходный каталог и файлы копирования не изменены.

## Проверки в ветке

Прошли следующие команды.

- bash -n qa/keyboard/create-link.sh
- g++ -fsyntax-only -fPIC -Wall -Wextra -Werror qa/keyboard/create-link.cpp $(pkg-config --cflags Qt6Quick Qt6Test)
- bash scripts/update-translations.sh --check
- python3 -B scripts/test-keyboard-transfers.py
- python3 -B scripts/check-interaction-map.py
- python3 -B scripts/delegate_budget.py
- git diff --cached --check

QJSEngine с подставными зависимостями исполнил тела create и onDropChecked из QML. Проверены повтор во время захвата, смена адреса, отказ записи, пустое выделение и параметры вызова startFrozen. В отдельной синтетической проверке на диске verify из create-link.py принял четыре символические ссылки и отверг дубликат, неверный путь, жёсткую ссылку, пропуск, изменение оригинала и относительный путь вместо ожидаемого абсолютного.

Общий python3 -B scripts/presentation_contracts.py остановился на требовании minor bump. Сравнение members через qmldom с 0887c006 подтвердило неизменность публичного API HicsFileManager. Расхождение с инвентарём относится к extractionUndoAvailable, undoLast и ExtractionPanel.returnFocusItem. Правки блока распаковки не включены.

## Оконная проверка интегратором

Из hics-files. Пересобрать APP с QML и переводами этой дельты. Нужны bwrap, g++, pkg-config, Qt6Quick, Qt6Test, Python 3 и дисковый каталог.

```bash
export TMPDIR=/var/tmp/dpfm/tmp
out=/var/tmp/dpfm/create-link-$(git rev-parse --short HEAD)-$$
bash qa/keyboard/create-link.sh "$APP" "$out"
```

В изолированном профиле QTest отправляет окну только Ctrl+A и Ctrl+Alt+L. Ожидается отчёт symbolicLinks с четырьмя публикациями без ошибок. После выхода приложения отдельный Python-процесс в том же пространстве монтирования сверяет lstat, readlink в байтах, inode по разыменованной цели, сохранность исходных файлов и вложенного содержимого. Среди исходных имён есть заранее занятое номерное имя, пробелы, кириллица, # и буквальное %20. Требуются код 0 и PASS keyboard Ctrl+Alt+L four literal link targets. Журнал create-link.log в out. Здесь GUI и Cargo-тесты не запускались. Успех приложения пока не подтверждён.
