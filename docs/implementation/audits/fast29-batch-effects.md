# REQ-KBD-001 · четыре действия массового переименования

База 5673c54d. В batch-coverage9.md оставались четыре действия без прямой пробы
эффекта. Строки qml/Hics/Files/BatchRenameDialog.qml совпадают с 68c9cb64.
В qa/keyboard/batch-pattern.sh добавлен вариант effects. Обычный запуск
по-прежнему выбирает range и regex. Приложение и общая схема не менялись.

## Действия и проверяемые результаты

Вход в каждом отдельном профиле через Ctrl+A и Ctrl+Shift+R в списке двух файлов.
qa/keyboard/batch-pattern.cpp:100–113 проверяет выбор и фокус поля шаблона.
Строки 114–166 проверяют обе строки плана, verdict и разрешение Apply.
Для списка вариантов используются Tab или Shift+Tab до нужного контрола,
Space, Home, нужное число ↓ и Enter. Проверяются highlightedIndex и currentIndex.
Для флажка используются Tab и Space. Все клавиши поступают через QTest в окно,
без присвоения фокуса тестом, вызова функций QML или симуляции мыши.

| Строка QML | Профиль и строки C++ | Действие | Ожидаемые имена после Apply |
|---|---|---|---|
| 307 | scope 167–172 | Ввести new. Проверить new.txt и new.bin, затем выбрать Extension вместо Name. | 12-alpha.new, 34-bravo.new |
| 445 | translit 184–208 | Выбрать режим Letter case без изменения регистра. Проверить Unchanged, включить Transliterate для 12-еж.txt и 34-щука.bin. | 12-ezh.txt, 34-shchuka.bin |
| 465 | case 184–189 | Из Letter case с Unchanged выбрать UPPERCASE при области Name. Расширения должны остаться строчными. | 12-ALPHA.txt, 34-BRAVO.bin |
| 480 | conflicts 173–182 | Ввести joined и выбрать Name and extension. Block даёт две Conflict. Exclude даёт две Excluded. В обоих случаях Apply недоступен. Выбрать Add a suffix. | joined, joined (2) |

Логика преобразований находится в crates/hics-fm-core/src/batch_rename.rs,
передача параметров, построение JSON и допуск изменений в
crates/hics-fm-qt/src/batch_rename.rs:733–838. Для конфликтов итоговая запись
проверяется при Suffix. При Block и Exclude проверяется отсутствие записи,
поскольку конфликтуют оба элемента. Смешанная группа с частичным исключением
в этот сценарий не входит.

## Независимая сверка

После проверки видимого плана Tab и Space на Apply, затем Escape при открытом
диалоге, возврат фокуса списку и один Ctrl+Z. В qa/keyboard/batch-pattern.py:25–133
отдельный процесс допускает следующий этап только после сверки каталога и журнала.
До применения должны сохраниться имена и пустой журнал. После применения и
отката проверяются точный набор двух имён, тип, единичная ссылка, исходные
байты, устройство и inode каждого файла. Прямая и обратная записи содержат
согласованные URI, шаги и связь undo_of. После выхода проверка повторяется.
В каждом логе строки DISK сохраняют проверенное соответствие имён и пар
устройство/inode, включая промежуточный результат до отката.

## Проверки

Локально выполнены

```bash
python3 -B scripts/acceptance.py --plan --requirements REQ-KBD-001
python3 -B qa/keyboard/batch-pattern.test.py -v
bash -n qa/keyboard/batch-pattern.sh
g++ -std=c++20 -Wall -Wextra -Werror -fPIC -fsyntax-only qa/keyboard/batch-pattern.cpp $(pkg-config --cflags Qt6Quick Qt6Test)
git diff --check
```

Прошли четыре Python-теста с дисковыми файлами и синтетическими квитанциями.
Включены подмены области, регистра расширения, транслитерации и номера суффикса
при сохранении inode. Проверены ранняя запись, подмена inode и повреждения
обратного журнала. Неизвестный третий аргумент отклоняется с кодом 2.
Это проверка анализатора. Приложение и GUI локально не запускались.

## Заявка интегратору

Из hics-files под штатной блокировкой QA. Нужны дисковый TMPDIR, файловая
система с учётом регистра, g++, pkg-config, Qt6Quick, Qt6Test, Python 3,
bwrap и разрешённые пользовательские пространства имён. APP должен относиться
к проверяемой интеграционной ревизии.

```bash
APP="$CARGO_TARGET_DIR/debug/hics-fm-app"
OUT=$(mktemp -d "$TMPDIR/batch-effects.XXXXXXXX")
bash qa/keyboard/batch-pattern.sh "$APP" "$OUT/effects" effects
```

Нужны код 0 и ровно по одной строке

```text
PASS keyboard batch-pattern scope preview apply undo
PASS keyboard batch-pattern case preview apply undo
PASS keyboard batch-pattern translit preview apply undo
PASS keyboard batch-pattern conflicts preview apply undo
```

Сохранить scope.log, case.log, translit.log, conflicts.log из OUT/effects и
журналы undo.jsonl. У первых трёх последовательность DISK — baseline, preview,
applied, restored. Для conflicts — blocked, excluded, preview, applied, restored.
Эти четыре результата относятся только к четырём указанным действиям.
Нужны отдельная привязка маршрутов и фактические результаты общей сборки.
