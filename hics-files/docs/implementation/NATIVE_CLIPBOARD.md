# Нативный clipboard: изолированная проверка и открытый gate

27.11.2026. Полная native interoperability **не принята**. Offscreen probes проверяют codec/lifetime; этот fixture запускает настоящий Qt Wayland platform plugin и независимый headless Weston.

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
