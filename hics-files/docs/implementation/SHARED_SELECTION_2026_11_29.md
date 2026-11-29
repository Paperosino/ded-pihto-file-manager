# Общий владелец выделения: 2026-11-29

Срез реализует общий pane-owned `SelectionContext<LocalIdentity>` для текущих
проекций. Это часть полной спецификации, не объявление завершения REQ-SEL/VIS.
Статусы требований автоматически не повышаются.

## Контракт

- Владелец хранит URI и замороженную физическую identity, anchor, lead и revision.
  EntryId отдельной загрузки не является долговечной идентичностью.
- Отдельная панель имеет отдельного владельца. List/Icons/Gallery/Tree и модели
  Columns присоединяются к владельцу своей панели типизированным Qt bridge.
  Локальный Selection<EntryId> — производный кэш видимого пересечения.
- Фильтр, свёрнутая ветка и смена представления не подтверждают исчезновение
  объекта. Retained count отличается от visible operation count. Интерфейс
  объясняет скрытое выделение и позволяет мышью очистить весь выбор даже при
  нулевом видимом подмножестве. Статус и эта кнопка относятся к активной панели.
- Операции получают только видимое пересечение на момент команды. Открытый
  диалог хранит отдельный immutable payload; последующие изменения selection
  его не расширяют и не заменяют. Это не разрешение действовать над скрытым.
- Только полный успешный parent listing может удалить устаревшие receipts.
  Epoch, parent serial и admission revision защищают новую навигацию/выбор от
  поздней загрузки. Подтверждённое физическое переименование переносит receipt;
  совпадение имени без identity не восстанавливает выделение.
- Cursor-only команды меняют lead, сохраняя selection и range anchor. Поздняя
  загрузка Tree восстанавливает видимый курсор по URI; новый пользовательский
  lead отменяет старое ожидающее восстановление.
- Band preview сохраняет полную базу, включая скрытые receipts. Escape возвращает
  её до release; Ctrl/Shift добавляют попадания к ней. Структурный reset/reorder/
  insert/remove/move и применение refresh отменяют индексный жест до изменения
  проекции. Завершение обращается к модели, которая начала preview, даже при
  смене активной модели. Обычный selection dataChanged жест не отменяет.
- Навигационная память содержит selection/anchor/lead для 16 ушедших scopes.
  Восстановление scroll этим механизмом не реализовано и не заявляется.

## Подключённые сценарии

Все GUI-пробы используют private HOME на btrfs в `/var/tmp/dpfm`, настоящий QML
root, текущие index-addressed delegates и routed window input. Harness независимо
сравнивает имена, inode, содержимое файлов и пустой mutation journal. Управляемые
вмешательства перечислены отдельно; они не выдаются за естественную гонку.

- `smoke_selection_context.inc`: A → фильтр B → Ctrl-add B; Tree/Columns/List/
  Icons/Gallery; точные B receipts; очистка фильтра возвращает A+B; замороженный
  CopyToDialog не меняется при controlled clearSelection; физический Clear all
  активной второй панели сохраняет выбор первой. Открытая строка фильтра не
  перекрывает FileView. Native filter mode выбирается клавишами, не setProperty.
- `smoke_selection_mixed.inc`: выбор одноимённых файлов двух разных родителей
  дерева, collapse/expand, смена всех видов, возврат курсора и receipts; controlled
  создание/attach/loadProjection/уничтожение модели дважды. Последнее проверяет
  lifetime модели, **не** реальное вытеснение Miller LRU.
- `smoke_selection_hidden_band.inc`: скрытый A, рамка B; Escape и поздний release;
  Ctrl и Shift live/release; после снятия фильтра точные A+B receipts. Последний
  цикл вызывает controlled clearFilter при удерживаемом Ctrl drag: отмена до
  release и отсутствие stale B после него. Это инъекция structural concurrency,
  не доказательство доступности фильтра мышью через активный grab.

Логи root расположены в `/var/tmp/dpfm`. Исторические прогоны до последних
усилений: `selection-final.log`, `selection-mixed-final.log`,
`selection-handoff-final.log`, `filter-retain-final.log`,
`band-regression-final.log`, `header-geometry-final.log` — PASS.
`selection-hidden-band.log` — PASS четырёх новых циклов.

После исправления focus handoff: `selection-signed-off-en.log`,
`selection-signed-off-ru.log` (ru640/reduced), `mixed-signed-off-ru.log`,
`hidden-band-signed-off-ru.log`, `selection-handoff-signed-off.log`,
`header-geometry-signed-off.log`, `band-signed-off.log` — PASS. Последние изменения
после этих прогонов касались только frame barriers в C++ menu probes, без изменения
production Rust/QML. На итоговом бинарнике `selection-input-final.log`,
`selection-focus-final.log`, `selection-typeahead-final.log`, два повторных
`menu-stress-final-1/2.log` (ru640/reduced, controlled 200% text) — PASS.

Итоговый app SHA-256:
`6c008521652e1407dfcf73da3ff455b5ed74eb5eb24c615d18c85bc6f6a47b8c`.
`shared-selection-gpu-accepted/result.json` и
`shared-selection-gpu-ru-accepted/result.json` — PASS на этом hash: настоящий QRhi
OpenGL, QPA offscreen, M06 pixels/M03 interruption/открытые menu states. Второй
прогон ru640/reduced. Это не native Wayland input/renderer acceptance.

Финальные gates: `selection-suite-signed-off.log` — 741 libtest PASS, ignored=0;
`selection-clippy-signed-off.log` — workspace/all-targets/all-features, offline/
locked, `-D warnings`, PASS. Форматирование, motion (31 QML), glyphs, контраст
(16 пар), переводы (1052 сообщений), реестр (1878 требований) и diff whitespace —
PASS. Две прежние C++ unused warnings (`scrollTo`, `finishes`) остаются; Rust
Clippy не является доказательством отсутствия всех C++ warnings. Hash бинарника
после gates совпал с hash GPU evidence. Статусы реестра не повышены.
Manifest с hash логов и production sources:
`/var/tmp/dpfm/selection-acceptance-manifest.json`.

## Ошибки проверок, выявленные при интеграции

Первый Escape с непустым фильтром очищает текст, но оставляет строку открытой.
Старый oracle принимал это за закрытие и кликал в поле вместо строки. Теперь
проверяются пустой фильтр, второй Escape, закрытие и новый frame. Отдельный
продуктовый дефект абсолютного FilterBar исправлен размещением над списком в
layout согласно спецификации поиска.

Glob проверяет полное имя: `file10` не совпадает с `file10.txt`. Уточнённый oracle
ожидает нулевое видимое пересечение при сохранённых двух receipts; возврат Plain
должен восстановить видимую B. Ошибка ожидания не объявляется багом matching.

Hover native Menu уже меняет currentIndex. Проба, отправлявшая только Down,
проходила мимо цели и ждала несуществующего циклического обхода. Диагностика
`view-menu-focus-diagnostic.log` показала последовательность 1→2→3→4→6→7→10→12,
затем постоянный последний пункт. Подтверждено `onItemHovered` и
`activateNextItem`/`activatePreviousItem` в
[исходнике Qt 6.12.0](https://raw.githubusercontent.com/qt/qtdeclarative/v6.12.0/src/quicktemplates/qquickmenu.cpp).
Oracle теперь использует Up→Down. Продуктовая обработка стрелок не подменена.

После этого отдельная controlled scheduling проба подтвердила настоящий дефект:
mode handoff ставит cleanup в очередь, затем новое меню открывается раньше него.
В reduced motion старый FileView забрал фокус у нового popup: `viewFocus=1`,
`menuFocus=0`, `view-focus-red-reduced.log` stage22 FAIL. Binary SHA-256:
`6872b3b7dae2bcb276c180eb6563f355a5b197f4cb9358a4f90b4984f0992453`.
Обычный анимированный вариант `view-focus-red.log` проходил; это не объявляется
естественным воспроизведением всех редких timeout. Удалён дублирующий callLater
из setMode; generation-checked mode callback и Loader.onLoaded переносят фокус
только пока он остаётся внутри FileView, без modal/editor. Явный пользовательский
focusContent и guarded menu.onClosed сохраняются.

`view-focus-green-reduced.log` — PASS того же reduced scheduling oracle после
исправления. Финальные `menu-stress-final-1/2.log` и GPU ru/reduced повторяют его.
Старое окно с обычной анимацией могло получить фокус обратно к settled frame;
зелёный normal-run не заменяет отдельную проверку reduced branch.

## Открытые границы

- Полная SEL-030 navigation scroll memory и измерения больших каталогов не доказаны.
  Дополнительная приёмка в ACTIVE_PANE_2026_11_29.md уже проверила фактическое
  controller eviction/reload cache32 и восстановление cursor/scroll; это отдельный
  сценарий от первоначального controlled destroy/recreate двух моделей.
- Общая маршрутизация toolbar/shortcuts в активную панель ещё не завершена.
  Обновлённый HUD не является доказательством Back/Up/F2/F5/всех операций.
- Clipboard own MIME с URI без frozen identity — отдельный прежний долг;
  этот срез не доказывает всю clipboard/drag chain.
- Контекст хранит копии scope и сканирует проекции; производительность на очень
  больших selection пока не измерена. Нет утверждения об ускорении/RAM.
- Изменение геометрии без structural model signals, включая zoom/resize во время
  жеста, требует отдельной проверки. Band autoscroll нельзя отменять на каждый
  сдвиг viewport.
- Полное соответствие Material 3 Expressive/HICS всех экранов не доказано.
  Переключатель видов принимается отдельно от общего меню и файлового ядра.
