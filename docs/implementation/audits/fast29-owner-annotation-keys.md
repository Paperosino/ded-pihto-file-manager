# REQ-KBD-131 · REQ-META-141 и REQ-META-142

База b77d3c4e39e9726bb961d03f1de6a059a75d904a. Проверены критерии docs/spec/01-competitive-analysis.md и доступные маршруты. qa/keyboard/surfaces.cpp уже проверяет создание поля и отдельно выбор встроенной колонки тегов. scripts/test-property-columns.py готовит данные через CLI. Новая проба связывает клавиатурное редактирование с выбором пользовательской колонки, независимым чтением диска и повторным открытием.

## Граница цвета тега

В AnnotationDialog.qml группа Tags содержит tag-add, tag-remove и tag-move. Команды записи цвета для имени тега в редакторе и палитре приложения на этой базе не найдено. crates/hics-fm-meta/src/own.rs, функция tag_colors, читает таблицу из tags.toml. crates/hics-fm-qt/src/properties.rs добавляет tagColors в данные свойств. places/tags.rs читает ту же палитру. PropertiesDialog.qml показывает тон прямоугольником внутри propertiesTagFlow. Атрибут user.hics.color относится ко всему файлу.

В отдельном профиле заранее задано соответствие orchid → purple в config/hics-fm/tags.toml. С клавиатуры добавляется только сам тег. После перезапуска проверяются имя, tone и цвет видимого дочернего элемента. Python требует побайтовой сохранности заранее заданной палитры. Это доказательство чтения после прогона, изменение цвета с клавиатуры остаётся открытым. Резервное хранение без xattr и tmpfs здесь не проверяются.

## Маршрут и эталон

1. В единственном файле sample.txt до запуска есть только контрольный пользовательский атрибут стенда. Через Alt+Enter, Tab, Backtab, Space и ввод QTest проверяются действия tag-add, field-create и xdg-rating. Записываются orchid, ticket со значением 7319 и рейтинг XDG 5.
2. Ctrl+2 и Ctrl+Shift+P открывают маршрут propertyColumn. Выбор propertyOption-field: и ввод ticket должны дать заголовок ticket, ячейку 7319 и совпадение их координат и ширины. Проверяется попадание ячейки в область списка.
3. После выхода Python проверяет исходный inode, байты, контрольный атрибут, user.xdg.tags, user.hics.fields, user.xdg.rating и запись views.json для file:///work/home с mode=details и propertyColumn=field:ticket.
4. Второй процесс обязан восстановить эту колонку без повторного выбора. После проверки цвета в свойствах выбирается встроенная колонка XDG rating, проверяются ячейка 5 и сохранённый ключ xdg-rating. Все атрибуты проверяются повторно.

## Пройдено локально

```bash
bash -n qa/keyboard/annotation-keys.sh
clang-format --dry-run --Werror qa/keyboard/annotation-keys.cpp
g++ -fsyntax-only -fPIC -Wall -Wextra -Werror qa/keyboard/annotation-keys.cpp $(pkg-config --cflags Qt6Quick Qt6Test)
git diff --cached --check
```

Эталон Python на временном дисковом каталоге принял два синтетических состояния. Отклонены устаревшая колонка, неправильные значения четырёх атрибутов и изменение файла палитры. Проверки приложения, визуальная приёмка и GUI здесь не выполнялись.

## Запуск интегратором

Готовый APP, локальный диск с user xattr, bwrap, g++, pkg-config, Qt6Quick, Qt6Test, Python 3 и en_US.UTF-8. Использовать обычную блокировку QA.

```bash
export TMPDIR=/var/tmp/dpfm/tmp
out=/var/tmp/dpfm/annotation-keys-$(git rev-parse --short HEAD)-$$
bash qa/keyboard/annotation-keys.sh "$APP" "$out"
```

Требуются код 0 и обе строки PASS keyboard annotation edit and disk evidence и PASS keyboard annotation reopen and disk evidence. Журналы edit.log и reopen.log остаются в out. Успех двух этапов не закрывает отсутствующую настройку цвета. Реестр и общие сценарии не изменялись.

## Дельта после kbd7, база db263206

REQ-KBD-131 и REQ-META-142. В annotation-keys/edit.log зафиксированы property=field:ticket и cell=7319. В profile/config/hics-fm/views.json для file:///work/home сохранены propertyColumn=field:ticket и mode=icons. Фокус typeAheadInput сам по себе не доказывает сбой. Ctrl+2 переключает представление, rememberProperty сохраняет только колонку. Добавлен отдельный вызов rememberView через клавиатуру с проверкой выбранного кода команды. Ожидание details на диске сохранено.

У Label в Qt 6.12.1 базовый класс QQuickText переопределяет boundingRect. Для сравнения позиций и ширины колонок используются прямоугольники размещения width × height, для проверки видимости в списке требуются и весь прямоугольник ячейки, и границы текста. Исходный журнал не содержит координат, поэтому причина отказа геометрии остаётся гипотезой. При повторном отказе журнал выводит заголовок, ячейку, область списка и обе геометрии.

Прошли g++ -fsyntax-only -fPIC -Wall -Wextra -Werror qa/keyboard/annotation-keys.cpp $(pkg-config --cflags Qt6Quick Qt6Test), bash -n qa/keyboard/annotation-keys.sh и git diff --cached --check. GUI повторно не запускался. Нужен прежний запуск интегратором на новом каталоге с проверкой обеих строк PASS. Продукт и реестр без изменений.
