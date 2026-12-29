# REQ-KBD-131 и REQ-NAV-103 · независимые курсоры

База e3904a9c. Уточнение к §8.2.2 в матрице journal-e3904a9c.
В qa/keyboard/split.cpp уже проверялись независимые переходы назад
и вперёд, повторное открытие и открытие в соседней панели в обе стороны.
Для Ctrl+A сохранён единственный ребёнок child у каждого родителя.

После исходных переходов справа открыт left/child. Слева через Ctrl+L
открывается right/child. Подкаталоги содержат соответственно три и четыре
разных файла. Home и End меняют курсор активной панели. После F6 и Shift+F6
сверяются фокус, оба пути, размеры моделей, оба currentIndex и полные
локальные пути из entryUri. В split/split.log ожидаются пять строк
«split cursors secondary focus» со следующими парами индексов с нуля.

| Фокус | Левая панель | Правая панель |
|---|---|---|
| Правая | 3 right-4.txt | 0 left-1.txt |
| Правая | 3 right-4.txt | 2 left-3.txt |
| Левая | 3 right-4.txt | 2 left-3.txt |
| Левая | 0 right-1.txt | 2 left-3.txt |
| Правая | 0 right-1.txt | 2 left-3.txt |

Локально прошли bash -n qa/keyboard/split.sh, git diff --check и
`g++ -fsyntax-only -fPIC $(pkg-config --cflags Qt6Quick Qt6Test) qa/keyboard/split.cpp`.
Сравнение с базой подтвердило сохранение последовательности исходных
переходов и обоих маркеров PASS. Сборка и GUI не запускались.

Повтор интегратору из hics-files под штатной блокировкой QA с APP
и новым каталогом OUT на диске.

```bash
set -euo pipefail
bash qa/keyboard/split.sh "$APP" "$OUT/split"
grep -F 'split cursors secondary focus' "$OUT/split/split.log"
test "$(grep -Fc 'split cursors secondary focus' "$OUT/split/split.log")" -eq 5
```

Ожидаются rc=0 и оба прежних PASS split. Для общей приёмки нужен также
script:keyboard-extended на единой сборке. Проба не доказывает независимость
настроек вида и восстановление курсоров после перезапуска. Статусы не менялись.
