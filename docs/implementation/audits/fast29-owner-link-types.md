# REQ-KBD-001 — §13 №76 и выбор типа ссылки

База df854f2347d538a40186b146f097fcb1c719aaa3.

## Нормативная проверка

В docs/spec/14-keyboard.md строки 424 и 434 разрешают конфликт с сортировкой, строка 818 закрепляет «Создать ссылку» за Ctrl+Alt+L в виде. REQ-KBD-001 требует клавиатурного доступа ко всем функциям. В docs/spec/13-interaction.md строка 670 называет действие создания ссылки Symlink, строка 996 помещает действие в меню. Упоминание неподдерживаемого типа в строке 827 относится к схемам URI. REQ-OPS-025 и REQ-OPS-042 из docs/spec/07-file-operations.md регламентируют сохранение групп жёстких ссылок при копировании и перемещении.

Обязательного диалога выбора типа при Ctrl+Alt+L в этих требованиях нет. tests/keyboard/EXCEPTIONS.md указывает на пробел доказательства выбора и проверки цели. В продукте две разные команды. Прямой вызов Ctrl+Alt+L сохраняет создание символических ссылок рядом с оригиналами. Для обычных файлов на одном томе палитра → copyTo → папка назначения → «Создать жёсткие ссылки» явно выбирает второй тип. Доступность проверяют hardlink_destination и start_hardlinks. Каталог для жёсткой ссылки недопустим.

## Дельта

У пункта createLinkAction отсутствовала связь с ActionId, поэтому HicsMenuItem не мог показать текущее сочетание согласно REQ-SEL-921. Пункт использует window.contextCommands, локализованный заголовок, значок, доступность и назначение createLink. Сохранены штатное меню M3, передача фокуса после закрытия и существующие переводы. FileView, CopyDialog и движок не менялись.

Для второго маршрута прежний smoke в cpp/application.cpp вызывает openDirectory программно и нажимает copyHardlinks мышью. Новый необязательный режим hard у qa/keyboard/create-link.sh проходит путь с клавиатуры через палитру, поле назначения, Tab и пробел. Проверяются результаты подготовки цели, завершение именно hardlinks и состояние диска из независимого Python-процесса. Проверка сверяет оба обычных файла с исходными устройством и inode, изменение nlink с 1 до 2, точные имена и содержимое. Режим по умолчанию сохраняет четыре буквальные цели readlink и дополнительно проверяет отображение Ctrl+Alt+L в команде меню.

## Локальные результаты

Прошли следующие команды.

- bash -n qa/keyboard/create-link.sh
- g++ -std=c++20 -fsyntax-only -fPIC -Wall -Wextra -Werror qa/keyboard/create-link.cpp $(pkg-config --cflags Qt6Quick Qt6Test)
- bash scripts/update-translations.sh --check
- python3 -B scripts/delegate_budget.py
- python3 -B scripts/check-interaction-map.py
- git diff --cached --check

На диске с отдельными временными файлами verify_hard принял настоящую жёсткую ссылку и отклонил копию, симлинк, изменение байтов, третье имя, отсутствие результата и замену исходного inode. Это проверка эталона. Запуск приложения и Cargo-тесты здесь не выполнялись.

## Заявка интегратору

Из hics-files с APP после пересборки QML. Нужны bwrap, Python 3, Qt6Quick, Qt6Test, pkg-config, g++ и дисковая ФС с поддержкой ссылок.

```bash
export TMPDIR=/var/tmp/dpfm/tmp
out=/var/tmp/dpfm/link-types-$(git rev-parse --short HEAD)-$$
bash qa/keyboard/create-link.sh "$APP" "$out-symbolic"
bash qa/keyboard/create-link.sh "$APP" "$out-hard" hard
```

Требуются код 0 в каждом запуске, PASS keyboard Ctrl+Alt+L four literal link targets и PASS keyboard copyTo hard link and inode. Журналы create-link.log раздельны. Статусы требований и таблица исключений не менялись.
