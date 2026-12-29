# REQ-KBD-131 и REQ-KBD-001. История и клавиатурные маршруты

База тестов `acede379`. Продуктовый кандидат DSH прочитан из `dsh03.patch` (0acde939..0758243c) вместе с журналом dsh-keyboard-20261229.md. В этой ветке продуктовый патч отсутствует. Независимую сверку маршрутов выполнил kbd_routes. Оба требования остаются partial.

## Что проверяет собранное приложение

Две отдельные фикстуры в qa/keyboard/extended.sh запускают штатный бинарник с чистыми профилями, без подмены QML и включения Vim. qa/keyboard/history.cpp использует ввод QTest с клавиатуры. Состояние после перехода проверяется по адресу вида, адресу активной модели, URI единственной строки, готовности и фокусу.

- §13, строка 39. Из HOME пройти в a и a/b. В обычном режиме прочитать historyJson, проверить все три URI и курсор. Проверить отказ goHistory для −1 и 3, переходы на 0 и 2 и сохранность ветки вперёд. В Columns переходы выполняются стрелками через активные колонки. Сверяются columnsHistory и columnsHistoryIndex. Отдельная модель каталога в кэше Columns не должна менять адрес из-за принудительного goHistory.
- В обоих режимах Alt+Down открывает меню. Требуются три видимых пункта в порядке посещения с правильной отметкой текущего. Home и Escape сохраняют исходный адрес. Home и Enter выбирают первый адрес, Alt+Right возвращает средний, End и Enter в меню выбирают последний, Alt+Left возвращает средний. Закрытие возвращает фокус виду.
- Строки 86 и 87. Ctrl+F1 показывает имя сфокусированного поля адреса и возвращает ему фокус после Escape. Ctrl+M и F10 открывают меню приложения с пятью разделами. Проверяются клавиатурное перемещение и возврат фокуса.
- Для строк 10, 77, 120, 121, 123–126 режим window извлекает реальный Shortcut и проверяет команду диспетчера. Проверка не доказывает применение настроек, запись архива, очистку корзины или печать на принтере. Строка 126 ведёт в команду листа PDF. 18 исключений остаются явными.

## Результаты ветки

- `python3 -B tests/keyboard/km_test.py` — 12 тестов прошли. Синтетическая проверка валидатора отклоняет повтор либо потерю маркера истории для каждого режима.
- `python3 -B qa/keyboard/equivalence.py --self-test` — пять встроенных проверок прошли, включая 18/18 исключений. Полный статический аудит продукта остаётся отдельной проверкой.
- `python3 -B tests/keyboard/keymap_test.py` — 8 из 9 на исходной ветке. test_partition отклоняет отсутствующий clearTrash. После совмещения фрагментов HicsFileManager.qml из патча с исходником только в памяти Python по уникальному контексту прошли 9 из 9. Это проверка извлечения исходного кода. Сборка и GUI не запускались.
- `bash -n qa/keyboard/preview.sh`, `bash -n qa/keyboard/extended.sh` и `git diff --check` прошли.

Кандидат DSH сам использует activeFolder вместо истории Columns. Динамическая проба требует продуктового исправления. При расхождении её нельзя заменять проверкой обычной папки. Нужна проверка интеграционного SHA.

## Интегратору

В scripts/acceptance.py (audit_keymap) и scripts/test-oracles.py (test_keymap_requires_both_routes_and_isolated_keys) синхронизировать две ожидаемые строки расширенного набора. Ниже записан контракт, он не является выводом прогона:

```text
PASS §13 application routes 4 14 15 28 29 39 67 86 87 104 112
PASS §13 isolated Qt rows=95, keys=103, separate application rows=13, exceptions=18
```

Контракт базового набора 105 и 106 прежний. После объединения с продуктом выполнить из hics-files под общей блокировкой QA. OUT — отдельный новый каталог на диске для журналов.

```bash
export TMPDIR=/var/tmp/dpfm/tmp CARGO_TARGET_DIR=/var/tmp/dpfm/target-base CARGO_INCREMENTAL=0
python3 -B tests/keyboard/keymap_test.py
python3 -B tests/keyboard/km_test.py
python3 -B scripts/test-oracles.py Oracles.test_keymap_requires_both_routes_and_isolated_keys
python3 -B qa/keyboard/equivalence.py --self-test
python3 -B qa/keyboard/equivalence.py
cargo test --locked -p hics-fm-core --test history_seek
cargo build --locked -p hics-fm-app
APP="$CARGO_TARGET_DIR/debug/hics-fm-app"
test -x "$CARGO_TARGET_DIR/debug/hics-fm-preview"
mkdir "${OUT:?}"
bash qa/keyboard/all.sh "$APP" "$OUT/basic"
bash qa/keyboard/extended.sh "$APP" "$OUT/extended"
```

Записать код выхода каждой команды отдельно. Статические UNCOVERED не скрывать. Для раздельной диагностики при падении до запуска истории использовать новые пути `bash qa/keyboard/preview.sh "$APP" "$OUT/history" history` и `bash qa/keyboard/preview.sh "$APP" "$OUT/history-columns" history-columns`. Отдельные пробы не заменяют полную матрицу §8.2 и приёмку у интегратора.

## Вторая волна поверх da266638. Активация подменю, строка 87

Сверка с DSH и независимый разбор submenu подтвердили порядок разделов и команд. Отдельная отмена Ctrl+M и F10 через Escape сохранена. Затем в обычном режиме из `/work/home/a` проба открывает Ctrl+M → Go → Forward клавишами Home, ↓ × 3, →, Home, ↓, Enter. Ожидается `/work/home/a/b` со строкой `leaf`. F10 → Go → Back возвращает в `/work/home/a` со строкой `b`. В обоих случаях перед Enter проверяются выбранный actionId, фокус, доступность и исходный курсор. После нажатия обязательны единственный сигнал triggered, закрытие цепочки меню, правильная модель, история с сохранённой веткой вперёд и возврат фокуса в вид.

Контракт строки 87 заменён на `PASS application menu Ctrl+M F10 cancel Go forward back focus`. Итоговые строки §13 и число маршрутов не меняются. Тест `python3 -B tests/keyboard/km_test.py Results.test_combined_gate` отклоняет старый маркер простого перемещения. Он прошёл, как и `bash -n qa/keyboard/preview.sh` и `git diff --check`. Это проверка валидатора. Компиляция и GUI остаются у интегратора. На объединённом бинарнике запустить `bash qa/keyboard/preview.sh "$APP" "$OUT/history-submenu" history` в новом каталоге либо общий extended.sh из предыдущего раздела. До проверки на собранном приложении фактическое выполнение команд не подтверждено.
