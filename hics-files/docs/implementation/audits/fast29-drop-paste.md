# REQ-KBD-001 · FileDrop и вставка в локальную папку

База 5673c54d. В qa/drop-routing/run.sh прежние ctrl, shift и link относятся к
корзине. Новые file-copy, file-move и file-link в probe.cpp направлены на
fileDropTarget. Исходные режимы сохранены. Это проверка части строк 1, 2,
4–7, 9 из journal-coverage9.md на одном положительном локальном списке URI.

| Результат | FileDrop на фоне папки | Клавиатура | Контроль на диске |
|---|---|---|---|
| Копия | Ctrl | Ctrl+C, Ctrl+V | Новый обычный файл, отдельный inode, байты совпадают |
| Перенос | Shift | Ctrl+X, Ctrl+V | Исходный каталог пуст, файл назначения содержит исходные байты |
| Символическая ссылка | Ctrl+Shift | Ctrl+C, Ctrl+Shift+V, дважды вниз, Enter | lstat, readlink, цель указывает на источник в /work, оба пути создали одинаковый текст ссылки |

События Qt DragEnter, DragMove и Drop проверяют режим и подтверждение
CopyAction. Сторона клавиатуры в paste-keys.cpp открывает оба каталога
через Ctrl+L и Enter, выбирает файл Ctrl+A и читает фактический список
URL буфера. В меню проверяется фокус pasteMove → pasteCopy → pasteLink.
Нет назначения фокуса из пробы, вызова обработчиков QML или записи в буфер
тестом. Обе стороны ждут публикации в модели и освобождения операций.

После выхода приложения paired.py сверяет независимые профили, полный
состав каталогов, контрольный файл, бинарное содержимое с NUL и FF,
сохранность исходного inode для копии и ссылки. Абсолютный путь ссылки
интерпретируется внутри песочницы без перехода по нему на хосте.

## Проверки

Локально прошли синтаксис C++ и Bash, git diff --check. На временных
искусственных парах проверка диска приняла три правильных эффекта,
отклонила hardlink вместо копии, непустой источник переноса и ссылку
на другой файл. Приложение при этом не запускалось.

Команды из hics-files для интегратора под штатной блокировкой QA.
Нужны собранный APP, bwrap, g++, pkg-config, Qt6Quick, Qt6Test,
Python 3 и новый каталог OUT на диске. Вторая файловая система не нужна.

```bash
set -euo pipefail
export TMPDIR=/var/tmp/dpfm/tmp
bash -n qa/drop-routing/paired.sh
bash -n qa/drop-routing/run.sh
g++ -fsyntax-only -fPIC $(pkg-config --cflags Qt6Quick Qt6Test) qa/drop-routing/{probe,paste-keys}.cpp
git rev-parse HEAD
sha256sum "$APP"
bash qa/drop-routing/paired.sh "$APP" "$OUT"
sha256sum "$APP"
```

Требуются rc=0, одинаковый SHA-256 приложения, шесть журналов
OUT/{copy,move,link}-{drop,keys}/run.log и три строки
`PASS FileDrop and keyboard paste <режим> on disk` по одной для copy,
move и link. Offscreen с синтетическими событиями не проверяет обмен
внешних клиентов Wayland. Открыты портал, изменение данных при наведении,
защита от подмены цели, MIME-метка, ошибки, дерево, явный выбор папки,
HTTP(S), внешние маркеры cut, разные тома и Undo. Общие проверки и
реестр не менялись.
