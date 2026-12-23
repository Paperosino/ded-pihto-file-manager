# Нативный clipboard: изолированная проверка и открытый gate

Исторический checkpoint 27.11.2026: полная native interoperability **не была принята**. Offscreen probes проверяют codec/lifetime; этот fixture запускает настоящий Qt Wayland platform plugin и независимый headless Weston.

## Текущий проверенный backend, 28.11.2026

`/tmp/hics-native-transport-passed/result.json` — **passed**. Stock Qt peer
(отдельный PID, отсутствие HICS extension проверено) передаёт cut, приложение
выполняет настоящий FolderModel Copy, затем тот же peer передаёт copy с другим
raw URI. Проверяются exact URI/cut flags, потеря собственного ownership и
повторное чтение после исторического Failed intent. Наконец проходит собственная
pending Copy/snapshot вставка. Это проверка транспорта. Следующий срез подключил пользовательский Paste
к журналируемой операции; его отдельные проверки и оставшиеся требования описаны
в [PASTE.md](PASTE.md). Full clipboard interoperability этим не доказана.

Используется приватный Qt 6.12.0 runtime: matching WaylandClient + QPA plugin,
собранные против установленного Core/Gui/GuiPrivate. Версия, владельцы/права,
строгая структура runtime и SHA библиотек/plugin/host проверяются перед загрузкой.
Расширение `hics_wayland_clipboard_receive_v1` получает точный выбранный Qt offer,
маршалит receive в переданный FD и не читает payload в GUI-потоке. Второй
`wl_data_device` удалён. QPointer MIME + intent generation/cancellation проверяются
до выдачи результата; неизменяемый собственный snapshot остаётся отдельным путём.

Сборка/запуск: [tooling README](../../tooling/qt-wayland-runtime/README.md).
Ничего не установлено и системный Qt не заменён. Stock runtime без extension
быстро возвращает понятную ошибку; negative capability gate это подтвердил.
Поддержка этой extension на Qt 6.9 и полный релизный packaging ещё не реализованы.

```sh
python3 scripts/native-clipboard-smoke.py \
  --weston-prefix /path/to/private/weston/usr \
  --peer-binary /path/to/native-clipboard-peer \
  --qt-wayland-runtime /path/to/qt-runtime/runtime \
  --output /tmp/FRESH-evidence
```

Producer очищает private LD/QPA/plugin paths и подтверждает, что extension у него
отсутствует. Публикация ждёт настоящего pointer Enter на каждом отправителе:
stock Weston fake seat иначе оставляет Qt старый serial и корректно отвергает
set_selection. Временное hide/show создаёт настоящий repick, никакие serial не
подделываются. Private protocol log подтвердил принятие обеих публикаций и отмену
предыдущего source. Первая локальная Copy без нового Enter была лишь snapshot
успехом; исправленный fixture доказывает и смену владельца композитором.

GUI-free runtime/staging — 10 tests PASS, два независимых standalone build и повторный
no-work build прошли. Native own/worker и старые codec/lifetime проверки также
сохраняются. Clipboard managers, реальные Nautilus/Dolphin/Thunar, внешний user Paste/
полный cut highlighting/lifecycle, delayed rendering всех крупных payload, native text-field paste,
все seat/owner-loss сценарии и HICS/Hyprland матрица остаются открытыми.

## История диагностики


## Воспроизведение

Нужен Weston 15 с headless/pixman/kiosk-shell/fake-seat. Установленный `/usr` либо доверенный распакованный prefix; script ничего не скачивает и не устанавливает.

```bash
python3 scripts/native-clipboard-smoke.py --weston-prefix /path/to/weston/usr --output /tmp/hics-native-fresh
```

Для протокольного журнала только приватной сессии: `--protocol-log`. Каталог output должен быть новым. Harness задаёт отдельные HOME/XDG_RUNTIME_DIR/config/cache/data/state, не наследует DISPLAY/host WAYLAND_DISPLAY/bus addresses, выбирает headless + pixman + fake seat и kiosk-shell. Запуск приложения поручен встроенному Weston `-- program`: readiness не заменяется sleep. При timeout завершается только собственная process group. Системные сервисы и shell не перезапускаются. Host clipboard не читается.

Native probe делает actual FolderModel Copy и сразу read(), пока форматирование pending. Проверяется exact URI selection и Copy flag; далее проверяется реальный QML frame. Result JSON содержит SHA256 приложения/композитора и status. Exit code Weston сам по себе недостаточен: он может вернуть 0 после неуспешного дочернего приложения; обязательны PASS marker и PNG.

## Наблюдение на stock Weston 15.0.1

Тестовый runtime распакован в `/tmp/hics-fm-weston-runtime/usr`, без установки. CachyOS package `weston-15.0.1-3.1-x86_64_v3.pkg.tar.zst`, SHA256 `61ac49a03321a006bd273f5e10190bb93934cfc7742f4db6fede698c0e0fb308`. Detached signature проверена gpgv по преобразованному системному CachyOS keyring: Good signature, signer `882DCFE48E2051D48E2562ABF3B607488DB35A47`. Executable SHA256 `a68443d6d30cd7c00896e696c41d6136ddfb6d1dae923acc330f2cf3ca97e3b5`. Это конкретный runtime, не требование установить его пользователю.

Первый запуск: own publication затем dataChanged/selection notification привели к отмене pending read. Исправлено распознавание неизменившегося собственного MIME: tracker хранит QPointer на точный QMimeData; дополнительное уведомление того же живого объекта не считается новым содержимым. Уничтожение/замена объекта и reentrant clipboard replacement продолжают инвалидировать receipt. QObject address reuse не принимается за прежний объект. Metadata getter mimeData() не извлекает foreign payload.

Следующий native gate остаётся **FAIL**: compositor отправляет offer обоим data_device одного Qt-клиента (нашему read-only и Qt), но receive нашего offer завершается EOF без bytes. Protocol log показывает receive requests без соответствующих source.send events; все requested streams пусты. В [Weston 15.0.1 data-device.c](https://raw.githubusercontent.com/wayland-mirror/weston/15.0.1/libweston/data-device.c) data_offer_receive вызывает source.send только когда offer == source.offer; создание второго offer меняет эту связь. В проверенной сессии последним был offer Qt. Parser не должен маскировать это как успешное пустое выделение.

Это обнаруженная несовместимость текущего второго data_device с этим compositor, а не доказательство поломки всех Wayland-композиторов. [Hyprland core data-device source](https://raw.githubusercontent.com/hyprwm/Hyprland/main/src/protocols/core/DataDevice.cpp) использует другую модель source/offer; чтение исходника не заменяет проверку закреплённого HICS runtime.

## Что остаётся

Нужна переносимая стратегия async receive без нарушения clipboard/DnD Qt и фактическая проверка на HICS/Hyprland и других совместимых композиторах. Нельзя объявлять universal support на основании pipe или sync mocks. Не следует ослаблять parser, молча читать прежний payload, блокировать GUI foreign QMimeData::data(), добавлять private-field ABI hacks или патчить тестовый compositor и выдавать это за stock acceptance.

Проверка Nautilus/Dolphin/Thunar, non-local/portal transfers, pending Copy и cancellation при реальных focus/seat changes, native text-field paste, persistence/delayed rendering, пользовательский Paste → journaled operations и полный scope спецификации остаются открытыми. Внешние FM в этом fixture ещё не запускались.

Первичные материалы: [Weston running/backends/renderers](https://wayland.pages.freedesktop.org/weston/toc/running-weston.html), [Wayland protocol](https://wayland.freedesktop.org/docs/html/apa.html), [Qt Wayland MIME helper](https://raw.githubusercontent.com/qt/qtwayland/6.9.3/src/shared/qwaylandmimehelper.cpp).

Повторный прогон текущего кода: `/tmp/hics-fm-native-clipboard-final/result.json` — status failed, app SHA256 `b046fa49e70c2ba70504b422cce44cb6d9a67faed2a1d364c158ba407c4966d4`. Подробный private session log рядом. Все requested streams имеют zero bytes. Пакет Weston и host session не менялись.

## Повторное исследование и межпроцессный peer (28.11.2026)

В текущей среде `weston` отсутствует, прежний `/tmp/hics-fm-weston-runtime`
не сохранился. Поэтому приведённый выше журнал 27.11 — историческое
воспроизведение, а не результат нового запуска. Gate не переведён в PASS.

Повторно проверены установленные **Qt 6.12.0** headers и exports
`/usr/lib/libQt6WaylandClient.so.6`. Public
`QNativeInterface::QWaylandApplication` раскрывает display/seat, но не текущий
clipboard offer. Private `QWaylandInputDevice::dataDevice()` и
`QWaylandDataOffer::startReceiving()` экспортированы, однако необходимый
`QWaylandDataDevice::selectionOffer()` **не экспортирован**. Прямое подключение
private headers само по себе не даёт рабочего линка. Исходник Qt подтверждает,
что offer хранится в private `unique_ptr`; извлечение поля по offset либо
переобъявление layout не использовано. Native resources также не предоставляют
clipboard offer. В Qt 6.12 исходники Wayland перенесены в qtbase:
[QWaylandNativeInterface](https://github.com/qt/qtbase/blob/dev/src/plugins/platforms/wayland/qwaylandnativeinterface.cpp),
[QWaylandDataDevice](https://github.com/qt/qtbase/blob/dev/src/plugins/platforms/wayland/qwaylanddatadevice.cpp).
Эти ссылки на dev поясняют устройство; конкретный ABI проверялся по установленным
headers/exports, а не предполагался по dev.

Пересоздание второго `wl_data_device` после Qt может поменять победителя Weston,
но оставляет Qt со старым offer и ставит под угрозу обычную вставку текста/DnD.
Такое изменение не является исправлением. Нужен предоставляемый Qt доступ к
текущему offer/асинхронному receive с lifetime cancellation, либо проверенный
эквивалентный API. Одна лишь разблокировка `selectionOffer()` в зависимом Qt
потребовала бы отдельного решения по фиксации версии/сборке Qt и проверки
удаления offer; проект пока такую зависимость не вводит.

Добавлен **тестовый** независимый процесс `scripts/native-clipboard-peer.cpp`.
Он собирается без Cargo:

```sh
c++ -std=c++23 -fPIC scripts/native-clipboard-peer.cpp \
  -o /tmp/hics-native-clipboard-peer $(pkg-config --cflags --libs Qt6Gui Qt6Core)
```

Сборка проверена на Qt 6.12.0. Peer отказывается запускаться с platform,
отличным от `wayland`. JSON-lines stdin принимает `show`, `hide`,
`publish` с объектом `formats` (MIME → base64 сырых bytes), `read`, `clear`,
`quit`; stdout отдаёт readiness с PID/platform, события active/owner change и
ответы. `read` возвращает четыре файловых MIME без нормализации URI. Это
позволяет отличать copy/cut, сохранять `%`-encoding и проверять реальную передачу
между процессами. Команда `publish` подтверждает только локальный setMimeData;
подтверждением передачи может служить только последующий exact payload в
другом процессе. Синхронный QClipboard getter находится исключительно в
тестовом peer как oracle; продуктовый GUI этот путь не использует.

Peer подключён к автоматическому native gate через `--peer-binary`; используются
readiness, настоящее отображаемое QRasterWindow и focus events. Передача пока
**не принята**. Обе стороны copy/cut, потеря owner/выход peer, отмена pending
read и обычный Qt text-field paste после файловой передачи остаются в полном scope.

### Собственная вставка из snapshot

Свой eager `QMimeData` теперь сохраняется в immutable publication receipt **до**
передачи владения Qt. Подклассы с отложенным provider не читаются. После ожидания
pending Copy и Wayland sync reader декодирует ограниченный 4 МиБ snapshot в
worker; terminal delivery заново проверяет актуальный receipt, живой exact MIME
owner и cancellation. Это устраняет зависимость собственной вставки от
неработающего второго offer Weston, сохраняя отдельный foreign FD path.
Успех этого пути означает **own snapshot paste**, а не FD transfer между
процессами. Синтаксическая компиляция изменённых C++ выполнена; нативный runtime
и lifecycle regression после изменения проверяет основной агент.

`cpp/smoke_native_peer.inc` предоставляет независимый foreign gate для wiring
в SmokeProbe: отдельный PID/Wayland peer публикует cut с raw URI
`file:///tmp/hics-native%20peer%25%FF.txt`, уступает focus, приложение получает
bytes своим FD reader. Успех требует exact URI + cut. Текущая несовместимость
foreign offer должна давать FAIL; snapshot собственного Copy её не закрывает.

## Проверка интегратора 28.11.2026

Пакет Weston повторно получен по URL локальной package database и распакован
только в `/tmp/hics-weston-verified-runtime`. SHA256 архива и executable точно
совпали с указанными выше ранее проверенными артефактами; системной установки нет.

- `/tmp/hics-native-owned-current2/result.json`: **passed**, настоящее native
  pending Copy → sync → owned snapshot, PNG кадр проверен. Это не foreign receive.
- `/tmp/hics-native-foreign-current2/result.json`: **failed**. Отдельный Wayland
  PID действительно нарисовал окно, получил focus, опубликовал cut, уступил focus;
  приложение начало foreign FD read. Все четыре потока дали 0 bytes, parser
  отказал с `invalid file clipboard format`, GUI завершился с 254. Peer получил
  quit и завершился normal 0; process lifetime не подменён таймаутом. Это текущая
  воспроизводимая неисправность, а не успешный interoperability gate.
- Offscreen `HICS_FM_SMOKE_CLIPBOARD_READER=1` прошёл отдельный snapshot/worker
  контракт: exact raw MIME/cut, лимит 4 MiB, отмена и busy до terminal. Этот тест
  не подтверждает нативную потерю owner/seat.

Первый peer-прогон закончился timeout до read: у plain QWindow не было backing
buffer. Fixture заменён на QRasterWindow; этот диагностический дефект не выдаётся
за причину неисправности product receive. Текущий повтор достигает настоящего read.

## Изоляция сырого обмена в Weston

У фикстуры нет шины D-Bus и реального документа для передачи. Qt 6.12.1 может добавлять предложение FileTransfer для локальных URL автоматически. scripts/test-interprogram.py собирает peer из текущего дерева. Для теста сырого обмена HICS_PEER_RAW_URI отключает в тестовом QMimeData только обнаружение URL через hasFormat. Список форматов и передача байтов остаются у Qt. Проверка требует два receive text/uri-list в журнале протокола и точные URI обоих циклов. Это тест специально сформированного предложения. Непригодный ключ портала по-прежнему даёт ошибку приложения, автоматический откат к пути не добавлен.
