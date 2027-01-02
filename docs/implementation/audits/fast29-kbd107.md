# REQ-KBD-001 · глава 14 §13 №107

База 0887c006. Глава 14 §10 разрешает Ctrl+Enter для разрешённого опасного
действия. REQ-KBD-044, 066, 067 и REQ-OPS-062 требуют отдельного подтверждения
с перечислением, безопасного начального действия и запрета обычного Enter.
Выбран один конкретный контекст, PermanentDeleteDialog после Shift+Delete.
Команда доступна только при полностью открытом диалоге, непустом перечне
и фокусе на видимой, доступной кнопке Delete forever. На Cancel она недоступна.
Автоповтор отключён. Обе формы Ctrl+Enter/Return вызывают click() этой кнопки.
Сохраняются writeAllowed, проверка снимка sourcesJson, повторная проверка
volumeReadOnly владельцем и защита идентичности в операции. Общего разрешения
для других опасных диалогов нет. Компонент ToolbarButton не изменён.

## Независимая проба

Из hics-files в очереди интегратора с bwrap, Qt6Quick, Qt6Test, Python 3,
pkg-config, g++, en_US.UTF-8 и новым выходным каталогом на диске выполнить

```bash
set -e
export TMPDIR=/var/tmp/dpfm/tmp CARGO_TARGET_DIR=/var/tmp/dpfm/target-base CARGO_INCREMENTAL=0
cargo build --offline --locked -p hics-fm-app
bash qa/keyboard/danger-confirm.sh "$CARGO_TARGET_DIR/debug/hics-fm-app" "/var/tmp/dpfm/danger-confirm-$(git rev-parse --short HEAD)"
```

Каждая фаза имеет собственные bwrap --unshare-all, HOME и XDG. Только две
созданные пробой записи в HOME. Проверяются фокус Cancel, показ имени,
URI и inode снимка, отсутствие отправки на Cancel и на опасной кнопке
с Enter/Return без Ctrl или с Ctrl+Shift. После Tab каждая разрешённая форма
должна передать ровно один исходный снимок, удалить только a.test,
вернуть фокус и оставить корзину пустой. В swap внешний процесс моделируется
заменой файла до подтверждения. Требуются явный отказ The source has changed.,
сохранность исходника, замены и соседнего файла. Ожидается код 0 и
PASS keyboard danger-confirm cancel swap return enter.

## Границы проверки

Пройдены bash -n qa/keyboard/danger-confirm.sh, Qt 6.12.1 qmlformat -s
qmlformat.ini с непустым идентичным выводом, git diff --check и

```bash
g++ -std=c++20 -Wall -Wextra -Werror -fsyntax-only -fPIC qa/keyboard/danger-confirm.cpp $(pkg-config --cflags Qt6Quick Qt6Test)
```

Дисковая проверка на синтетических каталогах приняла четыре штатных результата
и отвергла 16 искажений (нет метки, дубль, ошибка QML, изменение соседа).
Сборка и GUI не запускались. met не присваивался.

python3 -B tests/keyboard/keymap_test.py на этом срезе дал 8 успешных тестов
и ошибку test_partition для openNewWindow. В неизменённом keymap.py:96
регулярное выражение требует одну строку onActivated, тогда как в исходном
HicsFileManager.qml:6395–6396 условный dispatch разделён переносом.
git diff --exit-code 0887c006 для этих файлов и tests/keyboard прошёл.
№107 остаётся исключением общей карты до включения пробы интегратором
в согласованный набор с обновлением CASES, EXCEPTIONS, keymap, equivalence
и центральных ожидаемых меток. Самостоятельная проба не меняет эти счётчики.
