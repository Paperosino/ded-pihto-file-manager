# REQ-KBD-131 · ручной повтор DAV по REQ-NET-163

База 862b2a6c. В smoke_batch_rename.inc для скачивания есть клики и явный forceActiveFocus перед Space. Отдельная проба использует только события клавиатуры для входа в окно сети, набора адреса, выбора анонимного доступа, подключения, скачивания и повтора. Проверяется существующее поведение NET-163, без изменения его статуса.

В bwrap --unshare-all приложение и сервер разделяют только приватную сеть с loopback. Используется test_tls из scripts/dav_fixture.py и временный центр сертификации через SSL_CERT_FILE. Нужны bwrap с разрешённым пользовательским пространством имён, Python 3, OpenSSL, g++ с C++20, Qt6Quick, Qt6Test, pkg-config и en_US.UTF-8. Интегратору из hics-files с приложением проверяемой ревизии:

```bash
set -eu
out=$(mktemp -d /var/tmp/dpfm/tmp/retry-network-XXXXXXXX)
flock -w 900 /var/tmp/dpfm/qa.lock bash qa/keyboard/retry-network.sh "$APP" "$out/run"
```

Сервер отдаёт 7 байт при полном Content-Length. До обрыва он требует обратный сигнал из события Qt при занятой модели. Продолжение bytes=7- получает 503. Проверяются состояние ожидания, отсутствие опубликованного файла и фокус на retryTransfer без его назначения из пробы. Shift+Tab и Tab перемещают фокус к отмене и обратно. Для нового запроса bytes=0-0 необходим отдельный сигнал при нажатии Space. Проверяются путь, If-Match, точное содержимое 32881 байта, отсутствие дублей и временных файлов в Home, содержимое соседа и возврат фокуса после Escape. Это проверка конкретной DAV-загрузки и обработки событий во время паузы. Она не измеряет FPS и не покрывает другие протоколы.

Требуются код 0 и `PASS keyboard DAV interrupted download waiting and manual retry`. Сохранить SHA, profile/app.log, profile/trace.log и просмотреть profile/waiting.png и profile/download.png. Любой пропущенный этап оставляет сценарий неподтверждённым.

Локально прошли bash -n qa/keyboard/retry-network.sh и g++ -std=c++20 -Wall -Wextra -Werror -fsyntax-only -fPIC qa/keyboard/retry-network.cpp $(pkg-config --cflags Qt6Quick Qt6Test). Python3 -B через runpy проверил обработчики с подставными ответами без сокета (207, 200 с семью байтами, 503, 200 с полным телом), сверку результата и восемь отказов — поочерёдно пропущенные шесть событий, усечение и повтор префикса. GUI, TLS и сервер не запускались. Общие сценарии и приёмка не изменены.

## Разбор kbd7 после 1a7a2cd6

В retry-network.log записан SIGABRT процесса /app, в profile/state/hics-fm/crashes/last-native.json тот же сигнал. В app.log нет сообщения с местом сбоя, trace.log пуст, файла partial нет. По исходникам воспроизводится ошибка порядка действий пробы. Она требовала storageModel и storageDialog до первого нажатия. В HicsFileManager.qml storageLoader имеет active: false и создаётся синхронно через ensureStorageDialog при открытии. На свежем профиле ранний qFatal прерывал процесс ещё до DAV.

Поиск обоих объектов перенесён после Tab до storageButton и Space. Для делегатов remoteList используется обход видимых элементов окна по childItems, как в smoke_batch_rename.inc. Ошибки самой пробы теперь записываются напрямую в stderr с выходом 91. Это не меняет обработку сигналов самого приложения. Сетевой сценарий и требования к результату сохранены. Повторный запуск остаётся интегратору в новом каталоге. Локально выполнены только проверка синтаксиса C++ с -Wformat-security и git diff --check, без GUI и сервера.

## kbd8 · вход через заполненный список мест

На 812c1ba5 в kbd8/retry-network/profile/app.log зафиксировано `FAIL keyboard DAV: Tab cannot reach storageButton`. При заполненном списке прямой Tab из поиска мест пропускает эту кнопку. По маршруту d10b801c проба ждёт готовности placesModel и ненулевого count у placesList, нажимает F6 из файлов, проверяет фокус списка, нажимает Shift+Tab и требует фокус доступной storageButton перед Space. Поиск лениво создаваемых объектов остаётся после открытия. Таймауты включают имя активного элемента. Сетевой сценарий и критерии не изменились.

Локально прошли g++ -std=c++20 -Wall -Wextra -Wformat-security -Werror -fsyntax-only -fPIC qa/keyboard/retry-network.cpp $(pkg-config --cflags Qt6Quick Qt6Test) и git diff --check. Нужен новый запуск интегратора, без повторного использования каталога kbd8.
