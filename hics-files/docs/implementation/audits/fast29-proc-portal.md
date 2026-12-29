# REQ-KBD-131 и маршрут REQ-INT-192 в Documents

База `862b2a6c9d4865c2f5b2d61f3a88a27058be5b44`. У штатного драйвера
Flatpak первый вызов выполнялся мышью, последующие команды шли через
`dispatch`, путь задавался свойством, старт копирования нажимался мышью.
Отдельный профиль `qa/portal/flatpak.py --keyboard` выбирает
`documents-keys.cpp` вместо `driver.cpp`. Обычная проверка Flatpak сохраняет
свои сценарии, включая TrashFile. Профиль клавиатуры заканчивается после
Documents. Он не заменяет штатную проверку.

## Что должно произойти

| Проба | Действия через окно Qt | Независимое наблюдение |
| --- | --- | --- |
| Открытие | Ctrl+Shift+P, externalFile, Enter. Сначала отмена и десять некорректных ответов, затем действующая выдача. | На отказах нет externalSelected и навигации. На успехе получен точный URI. В mock.py обработчик OpenURI.OpenFile проверяет O_RDONLY, отсутствие запроса записи, ask, совпадение устройства и inode с экспортом и байты portal proof. |
| Свойства | В палитре externalFolder, затем Ctrl+A, Alt+Enter, Escape. | У папки точный выданный URI и один элемент. Видны a b.txt и размер 12. После Escape фокус снова в списке. |
| Копирование | Ctrl+C отклонён с подсказкой «Копировать в». В палитре copyTo, Ctrl+A в поле пути, посимвольный ввод закрытого каталога назначения, Tab, Space. | До Space публикации нет. Отчёт даёт одну копию, ноль ошибок и пропусков, доступна отмена. После отзыва оба выданных пути не открываются. Внешний процесс проверяет содержимое, отсутствие симлинка и независимость копии от оригинала. |

Команды выбираются по стабильным кодам в строке поиска палитры.
Драйвер не выставляет фокус и не изменяет свойства QML. Каталог назначения
создаётся как пустая часть фикстуры. Настоящие Flatpak, Documents FUSE и
передача Unix fd работают в частном профиле. Ответы FileChooser и приём
OpenURI реализованы в `qa/portal/mock.py`. Приёмник проверяет fd, внешнее
приложение просмотра не запускается. Свойства и копирование проверяются
через выдачу папки. Проба не утверждает, что дескриптор, переданный в
OpenURI, становится входом команды копирования. Ввод синтезирует QTest
в режиме offscreen. Физическая клавиатура и композитор не проверяются.

## Воспроизведение интегратором

Из hics-files нужны собранные рядом hics-fm-app и hics-fm-cli одной ревизии,
установленный системный org.freedesktop.Platform//26.08, Qt6Quick и Qt6Test
с заголовками, g++, Flatpak, D-Bus, python-dbus, PyGObject, xdg-document-portal
и рабочий FUSE. Использовать короткий ASCII-путь на диске для временного
профиля и D-Bus. Внешнюю установку и сеть сценарий не запрашивает.

```bash
set -euo pipefail
export TMPDIR=/var/tmp/dpfm/tmp CARGO_TARGET_DIR=/var/tmp/dpfm/target-base CARGO_INCREMENTAL=0
out=$(mktemp -d "$TMPDIR/pk-XXXXXX")
python3 -B qa/portal/flatpak.py "$CARGO_TARGET_DIR/debug/hics-fm-app" "$out/run" --keyboard | tee "$out/log"
for frame in keyboard-command properties copy; do test -s "$out/run/$frame.png"; done
for probe in 'chooser OpenFile read-only fd' 'Alt+Return name and size' 'copyTo independent copy after revoke'; do
    test "$(grep -Fxc "PASS keyboard Documents $probe" "$out/log")" = 1
done
```

Требуются успешное завершение, три отдельные строки и три содержательных кадра.
Отсутствие стенда, пропуск, таймаут или прежняя трасса не подтверждают маршрут.

## Локальные границы

Прошли `bash -n qa/portal/package-test.sh`, компиляция flatpak.py в памяти
Python 3 с -B, `git diff --check` и синтаксическая проверка с Qt 6.12.1

```bash
g++ -std=c++17 -fPIC -fsyntax-only -Wall -Wextra qa/portal/documents-keys.cpp $(pkg-config --cflags Qt6Quick Qt6Test)
```

Отрицательный контроль Python с подменой запуска дочернего процесса и
отсутствующим keyboard-command.png завершился отказом до вывода клавиатурных
маркеров. Это проверяет только обработку отсутствующего кадра. GUI, Flatpak,
FUSE и сборка приложения локально не запускались. Результат прогона ожидается
у интегратора. Общий статус REQ-KBD-131 не менялся, REQ-INT-192 повторно
не принимался.
