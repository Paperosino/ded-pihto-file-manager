# REQ-KBD-001 · Ctrl+4 при открытой панели

База 1e63a04c. Сверено с 97194f2f, HicsFileManager.qml, строки 585–589,
641–646, 6056–6058 и 6082–6092. §3.2 задаёт переход в превью,
§13 №60 и сочетание «Вид: Tree» различаются областью фокуса.
В qa/group-views/tree.cpp Ctrl+4 подготавливает дерево для проверки
выделения без открытой панели. У 1e63a04c есть Ctrl+Alt+O и zi, но нет
конфликта областей. Обе исходные фазы и маркеры запуска APP OUTPUT
сохранены. Дополнительный аргумент context выбирает четыре другие фазы.

## Раздельные проверки

Каждая фаза стартует с новым профилем при 1100×760 и 640×480.
Home и Ctrl+Alt+O открывают проверенный текст a.txt в списке.

| Фаза | Действия и проверяемый результат |
|---|---|
| region | Через Ctrl+L и Tab перейти к доступному элементу вне редактора, вида и панели. Ctrl+4 переносит фокус в sidePreviewPanel, сохраняя режим списка и строку. Escape возвращает фокус списку при открытом превью. Down показывает содержимое b.txt. |
| tree | Из списка Ctrl+4 открывает видимый treeViewport с двумя строками, фокус остаётся в виде. Ctrl+2 и Home возвращают список и содержимое a.txt. |
| address | В редактируемом адресе Ctrl+A, x, Ctrl+4, y должны сохранить фокус поля и дать xy. Escape возвращает список и прежнее превью. |
| rename | После F2 те же клавиши проверяют newFolderName и активное переименование. Escape отменяет черновик. |

Контроль редактора запоминает даже промежуточный уход фокуса.
После каждого процесса скрипт сверяет исходные файлы и требует отдельные
PNG и единственный маркер фазы. Управление только клавишами. Сценарий
не проверяет другие модальные диалоги или весь объём REQ-KBD-047.

## Проверки интегратору

Локально выполнены план REQ-KBD-001, clang-format, g++ -fsyntax-only
с Qt 6.12.1 и -Wall -Wextra -Werror, bash -n, контроль аргументов двух
режимов и git diff --check. GUI не запускался. Нужна сборка с 97194f2f
или её интегрированным эквивалентом. Использовать окружение и зависимости
из fast29-side-preview.md под qa.lock с новым каталогом доказательств.

```bash
set -euo pipefail
export TMPDIR=/var/tmp/dpfm/tmp CARGO_TARGET_DIR=/var/tmp/dpfm/target-base CARGO_INCREMENTAL=0
cargo build --offline --locked -p hics-fm-app
out=$(mktemp -d "$TMPDIR/fast29-side-context.XXXXXXXX")
printf '%s\n' "$out"
git rev-parse HEAD >"$out/revision"
app="$CARGO_TARGET_DIR/debug/hics-fm-app"
bash qa/keyboard/side-preview.sh "$app" "$out/context" context
bash qa/keyboard/side-preview.sh "$app" "$out/base"
```

Для context требуются код 0 и строки

```text
PASS side-preview 1100x760 Ctrl+4 region Escape tree address rename
PASS side-preview 640x480 Ctrl+4 region Escape tree address rename
```

Для base действуют исходные маркеры. В кадрах region проверить видимый
индикатор фокуса до и после Escape. Отдельно проверить читаемость
редакторов и дерева на малом окне. Статус приёмки не менялся.
