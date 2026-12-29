# REQ-KBD-001 · раскрытый список режимов FilterBar

На базе 5bb09a4e в qa/keyboard/regex.cpp и view-more.cpp стрелки меняют режим при закрытом списке. В smoke_active_pane.inc список открывается мышью. Дополнительная проба qa/keyboard/filter-combo.sh проверяет полностью клавиатурный маршрут с уже применённым запросом.

Ctrl+F, ввод ab, Tab через Aa к filterMode. Space открывает меню, Down меняет только highlightedIndex. Escape закрывает только меню и сохраняет запрос, фокус режима и строки. Повторное открытие и Enter применяют выбор. После перехода через четыре режима стрелки вверх и Enter явно возвращают Plain. Shift+Tab дважды возвращает ввод. Escape закрывает фильтр и возвращает фокус списку файлов. Повторный Ctrl+F должен показать пустой запрос.

Проверяются полные URI по роли entryUri независимо от сортировки. Для ab из четырёх записей Plain и Regex должны показать ab и cab, Glob только ab, Fuzzy дополнительно a1b. При сбросе возвращается и other. Последовательные подтверждения дают разные подмножества даже при неизменной строке ввода.

Интегратору нужны APP проверяемого SHA, g++ с C++20, Qt6Quick, Qt6Test, pkg-config, bwrap с разрешёнными пространствами имён, en_US.UTF-8 и Python 3. Из hics-files выполнить в очереди QA:

```bash
set -eu
out=$(mktemp -d /var/tmp/dpfm/tmp/filter-combo-XXXXXXXX)
flock -w 900 /var/tmp/dpfm/qa.lock bash qa/keyboard/filter-combo.sh "$APP" "$out/run"
```

Код 0 и `PASS keyboard filter popup cancel plain glob regex fuzzy and reset`. Сохранить filter-combo.log и просмотреть highlight.png, fuzzy.png и reset.png. Это отдельная проверка английского offscreen-профиля. Она не доказывает покрытие всех контролов KBD-001.

Локально прошли bash -n qa/keyboard/filter-combo.sh и g++ -std=c++20 -Wall -Wextra -Werror -fsyntax-only -fPIC qa/keyboard/filter-combo.cpp $(pkg-config --cflags Qt6Quick Qt6Test). Python3 -B сверил имена из фикстуры с ожидаемыми наборами через подстроку, fnmatchcase, re.search и последовательность a.*b. GUI не запускался. Реестр и общие сценарии не менялись.
