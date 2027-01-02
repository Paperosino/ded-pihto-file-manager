# REQ-KBD-131 · §8.2 · REQ-NAV-104 и REQ-NAV-107

База 551775f7642da71674f086917377a0a81e899d4f. Ветка feat/fast29-layout-keys.
Проверены docs/spec/01-competitive-analysis.md, KeyEditor.qml,
HicsFileManager.qml, CopyDialog.qml, ShellBridge::openSpatialFolder.

В qa/folder-state/layout.cpp пресет выбирается мышью, каталоги и выделение
назначаются вызовами методов, Spatial использует dispatch и activateRow.
В qa/keyboard/split.cpp проверяется навигация обычной раскладки.
Новая автономная проба использует только события QTest::keyClick для действий
в окне. Объекты Qt читаются для проверки результата. После проверок процесс
завершается через qApp->quit(). У режимов отдельные HOME, XDG и журналы.

## Orthodox

Из исходного однопанельного окна Ctrl+Shift+P, keyboardedit, Enter.
Из списка сочетаний Shift+Tab до scheme-orthodox, Space. Требуются
orthodoxLayout и автоматически открытая вторая панель. После Escape
переход в правую панель при необходимости через F6, Ctrl+L открывает b,
Shift+F6 возвращает в левую, Ctrl+L открывает a. Ctrl+A выбирает payload.bin.
F5 должен предложить именно b. До подтверждения файла там нет.
Tab до copyStart, Space. Проверяются отчёт об одной копии без пропусков
и ошибок и неизменные пути обеих панелей. Python проверяет сохранённый
пресет без переопределений, исходные байты, байты назначения, разные
inode и сохранность соседнего файла.

## Spatial

В свежем профиле Ctrl+2 и команда сортировки по имени задают порядок
a, b, c. Ctrl+Shift+P, spatialmode, Enter включают режим. Home, стрелки
и Enter открывают каталоги. Каждое дочернее окно проверяет --new-window,
--spatial, экспонированное окно, модель каталога и собственную строку файла.
Родитель остаётся в HOME. Только после трёх ready родитель записывает
recheck. Все три процесса повторно проверяют свои окна и публикуют held.
После выключения Spatial клавишами Home и Enter открывают a в родителе.
По release дочерние окна ещё раз сверяют содержимое и записывают done.
Отдельная проверка требует четыре разных PID, три разных файла сессий,
совпадение всех трёх наблюдений каждого окна, ожидаемые пути и байты файлов.
Записи в spatial/proof публикуются переименованием после записи.

## Проверки и передача

Локально прошли первые три команды с Qt 6.12.1. Самотест отверг неверный
пресет, порчу данных, жёсткую ссылку, отсутствие обычного перехода,
повтор PID или сессии, чужую строку и пропущенное подтверждение.

```bash
bash -n qa/keyboard/layout-keys.sh
python3 -B qa/keyboard/layout-keys.py --self-test
g++ -std=c++20 -Wall -Wextra -Werror -fsyntax-only -fPIC qa/keyboard/layout-keys.cpp $(pkg-config --cflags Qt6Quick Qt6Test)
bash qa/keyboard/layout-keys.sh "$APP" "$OUT"
```

Последняя команда у интегратора под общей блокировкой QA из hics-files.
Нужны готовый APP, новый OUT на диске, Qt6Quick, Qt6Test, pkg-config,
g++, Python 3.11+, bwrap с пространствами имён, en_US.UTF-8 и GNU timeout.
Сохранить SHA, digest APP, оба журнала и обе фикстуры. Нужны код 0 и строки

```text
PASS keyboard layout orthodox and independent evidence
PASS keyboard layout spatial and independent evidence
```

Запуск приложения не выполнялся. Проба Qt offscreen не оценивает физический
ввод и фокус композитора Wayland. Общие сценарии и статусы не изменены.
