# REQ-KBD-131 и REQ-OPS-145 · новая папка с выделенным

База 551775f7642da71674f086917377a0a81e899d4f. docs/spec/01-competitive-analysis.md требует пять файлов внутри новой папки и откат. Существующая qa/file-actions/probe.cpp в режиме group активирует groupSelectionAction через меню мышью. Отдельная проба использует палитру и клавиатуру. Она не изменяет существующую приёмку.

## Маршрут

Пять файлов с пробелами в именах и разными бинарными данными. Ctrl+A должен выбрать пять строк и разрешить canGroupSelection. Ctrl+Shift+P открывает commandQuery. Вводится New folder with selection в нижнем регистре. До Enter проверяется selectedCode равный groupSelection. В редакторе newFolderName с непустым groupingSnapshot вводится bundle. После Enter требуется одна строка в исходном каталоге, фокус файлового вида и доступная групповая отмена перемещения.

Отдельный процесс Python сохраняет исходные идентичности в памяти до старта APP. Он проверяет точный состав обоих каталогов, тип, число ссылок, устройство, inode, размер и байты каждого файла. Только после проверки он разрешает пробе отправить одно Ctrl+Z в то же окно. Требуются пять исходных строк, фокус, отсутствие следующей отмены и повтора. Python проверяет исходный набор и отсутствие bundle после отмены и повторно при выходе APP. Ни одна операция не запускается вызовом метода модели. Ввод через QTest в offscreen не подтверждает физическую раскладку или нативный Wayland.

## Локальные проверки

Из hics-files с TMPDIR=/var/tmp/dpfm/tmp прошли

```bash
bash -n qa/keyboard/group-selection.sh
clang-format --dry-run --Werror qa/keyboard/group-selection.cpp
g++ -fsyntax-only -fPIC -Wall -Wextra -Werror qa/keyboard/group-selection.cpp $(pkg-config --cflags Qt6Quick Qt6Test)
git diff --cached --check
```

Синтетическая проверка функций prepare и verify на временном дисковом каталоге приняла оба корректных состояния. Отклонены отсутствие группировки, замена inode с теми же байтами, изменение байтов, скрытый лишний элемент и оставшаяся после отмены пустая папка. Эти результаты относятся только к эталону. Оконный сценарий здесь не запускался.

## Приёмка интегратором

Под штатной блокировкой QA с готовым APP, bwrap, g++, pkg-config, Qt6Quick, Qt6Test, Python 3 и en_US.UTF-8. Нужен свежий каталог на локальной файловой системе с временем рождения inode.

```bash
export TMPDIR=/var/tmp/dpfm/tmp
out=/var/tmp/dpfm/group-selection-$(git rev-parse --short HEAD)-$$
bash qa/keyboard/group-selection.sh "$APP" "$out"
```

Нужны код 0 и единственный маркер PASS keyboard groupSelection five original files and one Ctrl+Z. Журнал group-selection.log сохраняется в out. Сборку приложения, GUI, общую приёмку и статусы оставляю интегратору.
