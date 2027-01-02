# REQ-KBD-131 · §8.2.2 · REQ-SRC-102

База b77d3c4e, ветка feat/fast29-offline-place. Сверены places.rs,
PlacesSidebar.qml, StorageDialog.qml, BookmarkEditor.qml и HicsFileManager.qml.
В qa/favorites/probe.cpp SFTP закрепляется кликом после программного
ввода адреса. qa/keyboard/bookmarks.cpp управляет локальными закладками.
В storage-auth.cpp подключение не запускается.

## Сценарий

Три отдельных процесса используют один новый профиль. В каждом запуске
bwrap --unshare-all изолирует сеть. Адрес sftp://127.0.0.1:2222/docs
принадлежит приватному loopback без слушателя. Никакой сервер, агент SSH
или пользовательская сессия не нужны. Сначала есть одна локальная закладка
и один каталог local с контрольным файлом. Проба использует QTest::keyClick
для всех действий в окне. Нет вызовов команд модели и назначения фокуса.

1. pin. F6 до placesList, Shift+Tab до storageButton, Space, ввести адрес,
   Tab до pinServerFavorite и Space. После сохранения кнопка отмечена
   и недоступна для повторного закрепления. Escape возвращает фокус файлам.
2. offline. После перезапуска F6 и стрелки выбирают сохранённую строку.
   Shift+F10, стрелки и Enter выполняют Open. Требуется восстановленный адрес
   и запрос signIn. Ввести тестовые данные клавишами, через Tab и Space
   активировать serverConnect. Подходит только offline, connection или
   refused со своим видимым сообщением в окне и сохранённой закладкой.
   Запрос входа сам по себе не проходит проверку. Сохраняется error.png.
   В исходной папке остаётся единственная строка file:///work/home/local.
   После Escape повторно открыть меню той же строки, выполнить Rename bookmark,
   подтвердить renamed через Enter и выполнить Move up.
3. remove. После перезапуска требуется та же запись на первом месте.
   Через клавиатурное меню выполнить Move down и Remove bookmark.
   Проверить фокус списка, локальную закладку и исходный файл.

После каждого выхода отдельный Python-скрипт проверяет журнал и документ
bookmarks.toml и сохраняет снимок. Он проверяет точный URI, отсутствие
дубликатов, стабильность ID, подпись, порядок, выборочную потерю записей
и неизменность содержимого контрольного файла.

## Проверки и границы

Первые три команды прошли локально с Qt 6.12.1. Самотест отклонил потерю
закладки, отсутствие ошибки, дублирование наблюдений, подмену ошибки
запросом входа, неверные ID, URI и порядок.

```bash
bash -n qa/keyboard/offline-place.sh
python3 -B qa/keyboard/offline-place.py --self-test
g++ -std=c++20 -Wall -Wextra -Werror -fsyntax-only -fPIC qa/keyboard/offline-place.cpp $(pkg-config --cflags Qt6Quick Qt6Test)
bash qa/keyboard/offline-place.sh "$APP" "$OUT"
```

Последняя команда у интегратора из hics-files под общей блокировкой QA.
Нужны готовый APP, новый OUT на диске, bwrap с разрешёнными пространствами
имён, Qt6Quick, Qt6Test, g++, pkg-config, Python 3.11+, GNU timeout и
en_US.UTF-8. Сохранить SHA, digest APP, журналы и TOML для каждой фазы,
просмотреть error.png. Требуются код 0 и все строки по порядку.

```text
PASS keyboard offline SFTP favorite pin
PASS keyboard offline SFTP favorite offline
PASS keyboard offline SFTP favorite remove
```

GUI здесь не запускался. Проба Qt offscreen не проверяет физический ввод
Wayland, удалённую авторизацию и работу реального SFTP-сервера.
Центральные статусы и другие пробы не изменялись.

## Исправление после kbd7

В kbd7/offline-place/pin.log проба завершилась на storageButton с фокусом
importBookmarksButton. При непустом списке обработчик placesSearch.Keys.onTabPressed
в PlacesSidebar.qml переводит фокус прямо в placesList, минуя storageButton.
Теперь проба проверяет фокус списка после F6 и доступной кнопки после Shift+Tab.
Остальные действия и проверка сохранённых данных сохранены. Локально проверены
синтаксис C++ и git diff --check. Все три фазы требуют нового прогона у интегратора.

## Исправление после kbd8

pin и offline прошли. После remove в config/hics-fm/bookmarks.toml осталась
ровно локальная закладка. В remove.log активный элемент ApplicationWindow.
В PlacesSidebar.updateRows сравнение activeFocusItem с окном не охватывало
его корневой Item. Теперь при исчезновении текущего id проверяются контейнеры
Window и ApplicationWindow. Если меню ещё видно, восстановление запрашивается
после closed. Активный контрол, скрытую и отключённую панель обработчик
не трогает. После проверки фокуса проба требует смены текущей строки
через Home либо End без повторного вызова F6.

Локально проверены /usr/lib/qt6/bin/qmlformat 6.12.1 с -s qmlformat.ini
(непустой результат совпадает с файлом), C++ -fsyntax-only и git diff --check.
Для интегратора после применения дельты поверх d10b801c нужна пересборка
приложения с обновлённым QML и полный прогон трёх фаз в новом профиле.

```bash
export TMPDIR=/var/tmp/dpfm/tmp CARGO_TARGET_DIR=/var/tmp/dpfm/target-base CARGO_INCREMENTAL=0
cargo build --offline --locked -p hics-fm-app
bash qa/keyboard/offline-place.sh "$CARGO_TARGET_DIR/debug/hics-fm-app" "/var/tmp/dpfm/offline-place-$(git rev-parse --short HEAD)"
```

Живой прогон исправления и проверка REQ-A11Y-017 здесь не выполнялись.
