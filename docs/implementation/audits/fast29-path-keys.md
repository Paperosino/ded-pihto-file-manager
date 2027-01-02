# REQ-KBD-131 и REQ-KBD-132 · путь через палитру

База b77d3c4e. В crates/hics-fm-qt/cpp/smoke_palette.inc шаги 18–20 проверяют выбор path и folder.location для ~/folder. Отдельная проба добавляет сверку открытого через Ctrl+L адреса, полных URI всех строк и истории. В HicsFileManager.qml функция routed различает глобальный поиск через / и переход внутри Home через ~/. Проверяется второй маршрут.

В новом профиле Tab не требуется. Ctrl+K открывает палитру, клавиатурные события посимвольно вводят ~/projects/field notes. До выбора проверяются исходная папка и выбранный код path. Escape оставляет исходные строки. Повторный ввод и Enter должны открыть именно вложенную папку с пробелом. У соседней field notes old тоже есть alpha.txt. Одинаковое число строк в Home и в цели исключает проверку по одному счётчику. Нужны полный адрес и точные пути двух элементов. Alt+Left возвращает исходное содержимое. После каждого просмотра адреса Escape возвращает фокус списку. В конце сравниваются содержимое и имена дерева Home с исходной копией.

Интегратору из hics-files нужны APP проверяемого SHA, g++ с C++20, Qt6Quick, Qt6Test, pkg-config, bwrap с пользовательскими пространствами имён, en_US.UTF-8, Python 3 и GNU diff.

```bash
set -eu
out=$(mktemp -d /var/tmp/dpfm/tmp/path-keys-XXXXXXXX)
flock -w 900 /var/tmp/dpfm/qa.lock bash qa/keyboard/path-keys.sh "$APP" "$out/run"
```

Ожидаются код 0 и `PASS keyboard palette path cancel navigate address rows and back`. Сохранить probe.log и проверить четыре кадра в run/profile — cancel.png, palette.png, destination.png, back.png. Локально прошли bash -n qa/keyboard/path-keys.sh и g++ -std=c++20 -Wall -Wextra -Werror -fsyntax-only -fPIC qa/keyboard/path-keys.cpp $(pkg-config --cflags Qt6Quick Qt6Test). GUI не запускался. Проба не охватывает произвольные URI, физическую раскладку или поиск по действиям. Общие functional, acceptance и статусы не изменены.
