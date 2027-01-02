# REQ-TEST-073 · маршруты §13 №60, 70 и 103

База df854f23 уже содержит файлы пробы из fcc4cf97 без отличий.
Повторный перенос не потребовался. Сравнение обеих таблиц до и после
показало изменения только в трёх строках из 126. Исходные пять столбцов
сверены с docs/spec/14-keyboard.md. Изолированных строк осталось 95,
нажатий 103. Теперь 16 строк проверяются на приложении и 15 остаются
исключениями. Инвентарь исключений equivalence.py изменён на те же три
номера. Это не присваивает met ни одному требованию.

В kbd10/status от 29.12.2026 07:47 МСК строки 6–13 подтверждают оба
кода выхода 0 на переданном прогоне cf406. Прочитаны четыре итоговые
строки двух журналов и 12 отдельных probe.log. Старые данные не менялись.
Результаты относятся к исходным пробам. Общий extended.sh с новой картой
здесь не запускался.

## Условия приёма

extended.sh с pipefail сохраняет stdout обоих вызовов через tee.
Для каждого размера 1100x760 и 640x480 требуются в этом порядке
точные строки каждого набора

```text
PASS side-preview 1100x760 Ctrl+Alt+O Home Down Home focus pixels Vim zi
PASS side-preview 640x480 Ctrl+Alt+O Home Down Home focus pixels Vim zi
PASS side-preview 1100x760 Ctrl+4 region Escape tree address rename
PASS side-preview 640x480 Ctrl+4 region Escape tree address rename
```

В каждом каталоге фазы нужен единственный маркер
`side-preview verified РАЗМЕР ФАЗА` без сообщений об ошибках.
№60 требует preview-context со всеми фазами region, tree, address,
rename. №70 и №103 используют side-preview с фазами reference и keyboard.
Проверяются оба размера и оба набора вместе. Маркер модального Space
не засчитывается. Пробы продолжают проверять кадры и файлы при запуске.

На базе тест partition остановился на openNewWindow. Для него, list
и columns форматирование перенесло часть выражения onActivated на
следующую строку. Чтение обработчика теперь сохраняет строки продолжения
с большим отступом до sequences, по-прежнему требует ровно одну пару.
Другие назначения, контексты и ожидаемые действия не изменены.

## Проверки

Из hics-files с дисковым TMPDIR выполнены

```bash
export TMPDIR=/var/tmp/dpfm/tmp
bash -n qa/keyboard/extended.sh
python3 -B tests/keyboard/keymap_test.py
python3 -B tests/keyboard/km_test.py Results.test_combined_gate
python3 -B qa/keyboard/equivalence.py --self-test
PYTHONPATH=qa/keyboard python3 -B -c 'from pathlib import Path; import keymap; keymap.check_preview(Path("/var/tmp/dpfm/integrate-b4a0255c/kbd10"))'
git diff --check
```

Прошли 9 тестов карты, комбинированная синтетическая проверка,
самопроверка исключений 15/15 и чтение kbd10. Для всех 14 журналов
комбинированная проверка отклоняет пустой вывод, повтор, иной размер,
чужой маркер и добавленную ошибку. Дополнительно проверены подмены
фаз reference/keyboard, region/tree, address/rename и трёх имён маршрутов.
GUI и Cargo не запускались.

## Обязательная синхронизация у интегратора

В этой ветке центральные scripts/acceptance.py и scripts/test-oracles.py
не изменялись. На df854f23 в audit_keymap и его положительном тесте
ещё указаны 13 маршрутов и 18 исключений. До их синхронизации центральная
проверка отклонит новый вывод. Для этой дельты ожидаются ровно

```text
PASS §13 application routes 4 14 15 28 29 39 60 67 70 86 87 103 104 112
PASS §13 isolated Qt rows=95, keys=103, separate application rows=16, exceptions=15
```

При объединении с другими изменениями карты пересчитать по общей
ревизии. Базовые 105 и 106 не меняются. После синхронизации на общей
ревизии под qa.lock с Qt6Quick, Qt6Test, PySide6, bwrap и собранными
hics-fm-app и hics-fm-preview провести штатный script:keyboard-extended.
Для адресной диагностики вместо повторного запуска того же этапа

```bash
set -euo pipefail
export TMPDIR=/var/tmp/dpfm/tmp CARGO_TARGET_DIR=/var/tmp/dpfm/target-base CARGO_INCREMENTAL=0
python3 -B scripts/test-oracles.py
out=$(mktemp -d "$TMPDIR/fast29-side-map.XXXXXXXX")
bash qa/keyboard/extended.sh "$CARGO_TARGET_DIR/debug/hics-fm-app" "$out/keyboard-extended" | tee "$out/script_keyboard-extended.log"
python3 -B qa/keyboard/keymap.py --extended "$out/keyboard-extended"
```
