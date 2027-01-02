# Файловый буфер: форматы и экспорт выделения

Текущий срез — **экспорт copy intent, pure parser и API асинхронного приёма Wayland**, а не готовое copy/paste. Ctrl+C/стандартная команда Copy Qt (в Linux также Ctrl+Insert), кнопка панели и контекстное меню публикуют выделение в системный Clipboard через Qt. PRIMARY не меняется. Вставка/вырезание/DnD/применение parsed intent пока не подключены. Физическое копирование по-прежнему доступно движку как API, см. [COPY.md](COPY.md).

Код: `dpfm-core/src/clipboard.rs`, `dpfm-qt/src/clipboard.rs`, `cpp/folder_model_shim.*`, `FileView.qml`, `DpfmWindow.qml`. Основание: 13-interaction §6.2, §6.11, §7.1–7.3; 14-keyboard.

## Публикуемые данные

| MIME, порядок | Содержимое |
|---|---|
| text/uri-list | canonical ASCII file URIs, CRLF, final CRLF |
| x-special/gnome-copied-files | `copy` + LF + URI на каждый элемент, **без final LF** |
| application/x-kde-cutselection | ровно ASCII `0` |
| text/plain | абсолютные пути через LF; для неоднозначного текста — encoded URI |

Codec также умеет Cut (`cut` / `1` согласованно), но GUI Cut не предлагается до реализации move/cleanup. Cut marker никогда не считается разрешением удалить источник. Собственный JSON не используется как единственный формат; HICS-specific ids/base/origin payload ещё не реализован.

Формат GNOME проверен по [Nautilus clipboard source](https://raw.githubusercontent.com/GNOME/nautilus/master/src/nautilus-clipboard.c): текущий десериализатор отвергает пустые строки, поэтому writer не добавляет лишнюю строку после последнего URI. KDE marker проверен по [KIO paste.cpp](https://raw.githubusercontent.com/KDE/kio/master/src/widgets/paste.cpp) (setClipboardDataCut). Транспорт использует [QClipboard::setMimeData](https://doc.qt.io/qt-6/qclipboard.html), данные предлагает QPA Qt. Это source/API conformance, не принятые настоящие межпроцессные тесты Nautilus/Dolphin на Wayland (включая XWayland-клиентов через композитор).

Exact Linux bytes сохраняются в percent-encoded URI: пробелы, non-ASCII, invalid UTF-8, LF/CR и `%` не проходят через display name. Text fallback literal для обычного UTF-8 пути без control characters; raw bytes / control-containing path представлены encoded file URI, чтобы не получить replacement characters или фиктивные дополнительные строки. Для этого исключения REQ-SEL-054 ещё не объявляется полностью принятым; URI MIME остаётся authoritative.

## Парсер до файловой операции

FileClipboardOffer — borrowed значения MIME, полученные из **одного transport generation**. Сам parser не читает буфер и не открывает пути. Приоритет: URI-list → GNOME file list → plain absolute paths. GNOME/KDE intent проверяется независимо; разные flags или разные URI sets отвергаются, а не угадываются. Order берётся из URI-list, duplicate canonical URI удаляются с сохранением первой позиции. URI-list comments/empty lines допускаются на чтении; writer их не создаёт. Неисправный preferred format не заменяется незаметно plain-text fallback.

Поддержан только существующий local backend: file URI, пустой authority или localhost (ASCII case-insensitive), абсолютные текстовые пути. Scheme/authority canonicalize без изменения path bytes. NUL/%00, encoded path separator, decoded `..` component, query/fragment, raw controls в URI, relative text paths и unsupported schemes отвергаются до любых операций. URI-list без intent → Copy; KDE-only marker с URI-list также поддержан. Orphan cut marker без structured file MIME отвергается. Никаких DNS/network queries нет.

Это lexical validation, не filesystem authorization, не RESOLVE_BENEATH, не source snapshot и не защита от inode replacement при будущем paste. Для выполнения нужны VFS/backend preconditions, conflict policy и журнал. Document-portal FD offers и non-local backend routing ещё не подключены.

## Асинхронность и владение

На Qt thread берётся value snapshot выбранных cached URI в текущем порядке вида. Форматирование/валидация выполняются QtConcurrent worker → CXX → pure Rust. Worker не читает QObject/model/файлы/системный clipboard. GUI thread публикует готовый immutable QMimeData одной операцией. Не выполняется чтение foreign MIME payload через GUI thread. Для приёма добавлен отдельный WaylandClipboardReader; пользовательская Paste-команда к нему пока не подключена (см. ниже).

Все text/file writers одного процесса используют общий generation ticket. Новое copy intent и QClipboard::dataChanged инвалидируют старые задания. На модель допускаются одно активное задание и одно последнее ожидающее: повторный Copy заменяет ожидающее намерение вместе со snapshot выделения. Поздний worker не перезаписывает новый clipboard; busy охватывает callback/publication и переход к ожидающему заданию без ложного завершения. Внешнее изменение буфера инвалидирует оба задания. При QObject destruction worker сохраняет только value snapshot, соединение finished привязано к lifetime owner; незавершённая публикация при его разрушении не выполняется. Process-level completion после закрытия source view и clipboard persistence ещё требуют отдельного broker/lifecycle решения. QFuture result забирается через takeResult: watcher не сохраняет отдельный готовый payload после публикации. Qt владеет опубликованными данными и их дальнейшим transport lifetime.

Copy routing находится в существующем FileView key handler через [KeyEvent.matches(StandardKey.Copy)](https://doc.qt.io/qt-6/qml-qtquick-keyevent.html). Глобальный Ctrl+C shortcut не перехватывает скрытый type-ahead input; команды forwarded из него обрабатывает вид. IME composition и draft editor исключены. Адресная строка/редактор имени сохраняют native text copy. Ctrl+Shift+C (пути) и Ctrl+Alt+C (имена) остаются отдельными text-командами и также используют shared stale-result guard.

## Лимиты и открытые требования

Немедленный offer — не более **10 000 entries** (REQ-SEL-055), combined encoded formats — до **4 МиБ**. Это payload budgets, не утверждение о RAM footprint. Лимиты проверяются до публикации; oversized/malformed selection сохраняет прежний clipboard, список не обрезается молча. Сверх требуется delayed rendering, он ещё не реализован. Pure parser также ограничивает captured bytes и число входных строк до dedup; transport обязан ограничивать allocation до передачи slices.

Не реализованы: native acceptance external clipboard reader, paste/current-or-target-folder, Cut state/move, internal HICS JSON, clipboard update after our rename/move, document portal FD transfer, archive materialization, DnD, delayed rendering/clipboard persistence, selection streaming и hardware/native cross-app/keyboard-layout/large-selection latency gates. Строгая политика `..` может отказать экспорту из ещё не canonicalized навигационного URI; filesystem-based safe normalization остаётся VFS-задачей. Полное соответствие спецификации не объявляется.

## Проверки

Четыре pure Rust tests покрывают все допустимые single raw filename bytes, Copy/Cut multi-format roundtrip, safe text fallback, priority/order/dedup, comments/localhost/case, KDE-only/default Copy, malformed/conflicting markers, traversal/%00/unsupported URI refusal и byte/item limits. Это codec tests, не файловое копирование.

Actual QML smoke: Ctrl+C, Ctrl+Insert, toolbar mouse press/release; точные MIME bytes/order и отсутствие extra GNOME line; быстрые Copy → copy names → новое выделение → Copy сохраняют последнее намерение; simulated newer clipboard → active/pending jobs discarded; два simultaneous model writers → более поздний intent побеждает; 10 001 selected entries → прежний clipboard сохранён; после superseded job можно снова копировать. Address/draft text Ctrl+C не запускает file writer при сохранённом выделении файлов. Отдельный fixture с 5 entries включает raw non-UTF-8 и newline names. Native clipboard проверки работают только с собственными данными в private offscreen session; host clipboard и внешние приложения не читаются/не запускаются.

## Приём Wayland FD (API перед подключением Paste)

`cpp/clipboard_reader.*` использует публичный `QNativeInterface::QWaylandApplication` (проверен API Qt 6.9 и установленный Qt 6.12), один дополнительный read-only wl_data_device на соединении Qt и стандартный wl_data_device_manager версии не выше 3. Registry/offer callbacks идут через default queue Qt; собственного dispatch/read_events, blocking roundtrip, data-control, CLI clipboard helper или чтения PRIMARY нет. Подписка создаётся при старте, пока ещё можно получить selection event при фокусе окна. Native interface требует пересборки при смене Qt ABI; private Qt headers не используются.

`fileClipboardReader` — context API `read()/cancel()`, busy, ready(canonical URIs, cut), failed(message). Это ещё не Paste и не разрешение на удаление источника. Read требует фокуса окна; перед выбором selection offer выполняется асинхронный wl_display.sync. При смене seat устройство перестраивается; удаление seat/global manager инвалидирует offers. Чужой offer не получает ни finish, ни set_selection; собственное второе устройство лишь отслеживает lifetime DnD offers, не отправляет accept/finish/actions и не подменяет решения DnD Qt. Обработчик DnD ещё не реализован. До восьми одновременно живых offer wrappers, только пять разрешённых MIME names сохраняются. Поддержка multi-seat/hotplug/reconnect требует native acceptance; автоматическое переподключение Qt к погибшему композитору не принято.

Запрашиваются URI-list, GNOME, KDE из одного offer; text/plain (или UTF-8 variant) — только без структурного списка. До четырёх CLOEXEC pipes, read ends nonblocking. Worker начинает drain **до** receive requests: это существенно и для собственного Qt writer, который может синхронно писать в pipe. Worker читает через poll с отменой, EOF обязателен для каждого формата; максимум 4 МиБ суммарно, общий входной deadline 5 секунд с момента read(), включая ожидание исходящего Copy и sync; worker получает оставшееся время. Parse и выделение памяти под canonical URIs также вне UI thread. Busy охватывает terminal callback; поздний результат после смены selection/focus/dataChanged/cancel отвергается, включая повторный запуск из обработчика busyChanged. QObject destruction отменяет работу и отключает callbacks без ожидания worker на UI thread. Исходящие send callbacks Qt и native platform performance этим не объявляются принятыми.

Основание: [Wayland core protocol XML](https://gitlab.freedesktop.org/wayland/wayland/-/blob/main/protocol/wayland.xml), [Qt native interface](https://doc.qt.io/qt-6/qnativeinterface-qwaylandapplication.html), [Qt 6.9 native interface source](https://raw.githubusercontent.com/qt/qtbase/6.9.3/src/gui/kernel/qguiapplication_platform.h), [Qt default event queue dispatch](https://raw.githubusercontent.com/qt/qtwayland/6.9.3/src/client/qwaylanddisplay.cpp), [Qt blocking MIME reader](https://raw.githubusercontent.com/qt/qtwayland/6.9.3/src/client/qwaylanddataoffer.cpp), [Qt synchronous source sender](https://raw.githubusercontent.com/qt/qtwayland/6.9.3/src/client/qwaylanddatasource.cpp).

Проверка транспорта: `DPFM_SMOKE_CLIPBOARD_READER=1 python3 scripts/gui-smoke.py --output /tmp/clipboard-reader.png`. Четырнадцать захватов через настоящие Unix pipes проверяют большие данные сверх вместимости pipe, URI/GNOME/KDE и plain fallback, отказ malformed/conflicting preferred data, точную границу 4 МиБ и превышение суммарного бюджета, empty, timeout с работающим event loop, отмену до EOF/после EOF/из busyChanged, повторный запуск из terminal busyChanged и busy refusal с передачей владения FD. Отдельный сценарий уничтожает владельца до EOF и проверяет закрытие read end без позднего ready. Проверка закрытия использует identity канала (fstat), поскольку Qt может успеть переиспользовать номер FD. Это тест pipe drain → CXX → Rust parser и lifetime, **не** тест compositor selection callbacks, native keyboard focus, seats, foreign senders, Nautilus/Dolphin или portal offers.

Read теперь ждёт async protocol barrier перед захватом offer. Ожидание незавершённого нашего Copy writer теперь подключено через publication receipt. Перед подключением Paste всё ещё нужны сохранённый target/generation на всём пути до движка и native selection readiness/interoperability tests. Смена folder.location уже отменяет текущий capture, но это не доказывает отмену ещё не реализованной файловой вставки.

## Согласование offer через async sync (27.11.2026)

ClipboardBarrier посылает [wl_display.sync](https://wayland.freedesktop.org/docs/html/apa.html#protocol-spec-wl_display-req-sync) на соединении Qt и ждёт callback без блокировки GUI. Это упорядочивает уже отправленные Qt set_selection и создание нового read-only data_device перед выбором offer. Изменения selection/dataChanged во время ожидания собираются в свежем snapshot; после начала FD capture они отменяют запрос. Focus loss, явная cancel и удаление seat отменяют обе стадии. busy охватывает barrier → pipe → terminal callback без промежуточного idle. У запроса общий cancellation token; terminal busyChanged handler может безопасно удалить приёмник или начать следующий read без доставки старого ready. Смена location в QML вызывает cancel.

Сам sync не дожидается исходящего Copy worker. Теперь это отдельно делает publication receipt перед sync. Поддержка конкретным композитором второго data_device и сквозной Ctrl+C → Ctrl+V требуют native acceptance. Барьер также не делает URI разрешением файловой операции.

В DPFM_SMOKE_CLIPBOARD_READER добавлены восемь protocol-wire scenarios через socketpair и настоящий libwayland-client. Приватный минимальный server отвечает только на sync: fragmented done, timeout с event-loop heartbeat, late done после отмены, отмена queued done, owner deletion до/после done, повторный запуск с переиспользованием protocol id и busy refusal. Это проверка wl_callback lifecycle/ordering, а не полноценный композитор или native clipboard interoperability. Fixture выполняет prepare_read/read_events/dispatch_pending только на **собственном отдельном соединении**; соединением Qt управляет исключительно Qt. Первоначальный fixture использовал blocking dispatch, который ожидал полное событие и блокировал свой же таймер фрагментации; исправлено разделением чтения и dispatch_pending. Продуктовый код такой цикл не использовал.

## Ожидание исходящего Copy перед read (27.11.2026)

`clipboard_intent.*` заменяет прежний private generation clock общим GUI-thread tracker. Каждому Copy соответствует shared receipt с Preparing → Published/Failed. На модель остаются active + latest pending; между окнами действует прежнее правило latest intent wins. Notifications queued/coalesced, polling отсутствует. Reader захватывает конкретный pending receipt, удерживает busy и общий 5-second deadline, ждёт публикации, затем запускает sync и FD capture. При supersession, failed format/preflight, внешнем изменении буфера или уничтожении source model старый receipt становится Failed: ожидающий read не читает прежнее содержимое как результат неудавшегося Copy. Более новое Copy после начала read также инвалидирует старый запрос; receipt/identity повторно сверяются перед terminal delivery.

Published означает завершённый Qt setMimeData с одним соответствующим dataChanged. Вложенная замена из dataChanged handler или более новый Copy не считаются нашим успехом. Это Qt publication receipt, а не ACK от композитора/доказательство cross-app transfer. Существующая Wayland sync стадия по-прежнему нужна после publication. На native Qt callbacks возможны дополнительные platform notifications: их порядок и отсутствие ложной отмены требуют отдельной приёмки. Source closure сейчас отменяет незавершённую публикацию; process-level completion/persistence всё ещё не реализованы.

Lifetime: worker setup выполняется до clipboardChanged о начале работы; обработчик может уничтожить модель. После setMimeData используется QPointer guard, поскольку dataChanged handler также может удалить владельца. Reader timeout не отменяет исходящий Copy worker и не восстанавливает прежние clipboard bytes.

`DPFM_SMOKE_CLIPBOARD_READER` дополнен девятью publication scenarios: successful receipt, preflight failure с сохранением прежнего буфера, foreign replacement, stale ticket/latest publication, nested replacement внутри dataChanged, настоящий async FolderModel writer, уничтожение владельца до callback, в start signal и внутри publication. Это offscreen Qt собственных данных; native reader wait → sync → foreign transfer целиком пока не принят.

## Native gate

Добавлен `scripts/native-clipboard-smoke.py`. На stock Weston 15.0.1 обнаружены дополнительное own-ownership notification (исправлено по exact live QMimeData identity) и EOF из offer второго data_device (gate **FAIL**, переносимое решение не завершено). См. [NATIVE_CLIPBOARD.md](NATIVE_CLIPBOARD.md). Нативная interoperability и пользовательская вставка не объявляются принятыми.
