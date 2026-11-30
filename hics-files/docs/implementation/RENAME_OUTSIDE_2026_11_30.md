# Outside rename, Gallery и checked mkdir — 30.11.2026

Приёмка этого локального прохода завершена. Полная спецификация остаётся целью;
статусы требований не повышены. Production checkpoint — `e1191cb`.
Нормативные источники: `docs/spec/13-interaction.md`, §9.1–9.4, и
`docs/spec/14-keyboard.md`. REQ-SEL-934 остаётся `partial`.

## Реализованный контракт

Левый tap вне поля и принадлежащих редактору поверхностей подтверждает имя.
Press сохраняет owner/location/mode/tree/generation, frozen source receipt и
направленное текстовое выделение. Release проверяет тот же intent. Drag/cancel,
программная смена фокуса, собственные field/actions/support/menu не являются
подтверждением. Новый ввод, меню, модальный сценарий, смена панели или окна
запрещают поздней ошибке отбирать новый фокус. Модификаторы левого клика не
запрещены произвольным дополнительным правилом.

Операция использует прежний checked/journaled engine; новые права по leaf-path
после команды не захватываются. UI thread не получает файловых операций.
Повторный синхронный отказ завершает continuation даже при равной строке ошибки,
для которой Qt не обязана повторять notify. Есть проверки повторного одинакового
invalid click и Tab.

## Qt input и текстовое меню

Установленная Qt 6.12.0 меняет accepted уже в `wantsPointerEvent` обычного
TapHandler: passive grab не гарантирует доставку press/focus нижнему TextInput.
Независимый пример воспроизвёл дефект до интеграции в приложение.
`PassiveTapObserver` сохраняет Qt владельцем распознавания жеста и grab management,
восстанавливает прежний accepted в двух проверенных virtual API, не очищает
ранее принятое другим контролом событие. Private SDK соответствует установленной
Qt; доступ к полям/layout и ручные trampolines не используются. Inherited QML
revisions проверены реальной загрузкой.

Постоянный regression fixture — `tooling/qt-passive-tap/`: control, observer,
drag, consume и context прошли; original-Qt baseline падает на нижнем focus.
Слой приложения использует attached `Window.contentItem`, находится ниже popup
Overlay, наблюдает только LeftButton и исключает semantic frames редактора.
Существующий WatchInputObserver сообщает revision клавиатуры, указателя, wheel,
shortcuts и непустых IME событий, без повторного подсчёта item redispatch.

Семь команд текстового меню используют существующие HicsMenu/HicsMenuItem и
публичные операции TextInput. Startup-чтение `ContextMenu.menu.visible` ломало
ленивое создание даже Basic Menu; экземпляр теперь получается при onRequested.
Диагностика deferred getter после неудачи явно отделена от verdict.

Отдельный plain-Qt пример без Native регистрации доказал несогласованность после
Delete → Undo: selectedText непустой, диапазон пустой, повторный selectAll — no-op.
Публичные deselect → selectAll восстанавливают диапазон. Один helper обслуживает
меню, Ctrl+A и начальное выделение; собственный undo stack не добавлен.
Cut/Copy/Delete допускаются по непустому диапазону, с отдельными положительными
и отрицательными проверками. В 11 реальных командах меню проверены точный текст,
clipboard, диапазон, focus и сохранность frozen source. Клавиатурная цепочка
Ctrl+A/Delete/Ctrl+Z/Ctrl+A/Ctrl+C проверяется без пауз между событиями.

Документация Qt: [input delivery](https://doc.qt.io/qt-6/qtquickhandlers-index.html),
[PointHandler](https://doc.qt.io/qt-6/qml-qtquick-pointhandler.html),
[ContextMenu](https://doc.qt.io/qt-6/qml-qtquick-controls-contextmenu.html).
Поведенческие выводы основаны на установленном runtime, не на неподтверждённой
scratch-копии исходников другой версии Qt.

## Gallery: размещение, clipping и фильтр

В исходном ru/narrow кадре поле имело `[132,342,88,30]`, действия —
`[236,292,100,74]`: центр кнопок 286 вместо 176, с перекрытием соседней карточки.
Новый geometry oracle падает именно на этом измерении, до проверки нового slot.
После исправления действия — `[126,260,100,74]`, оба центра x=176, baseline имени
до F2 сохранён. Кадры normal, ru/narrow/reduced и scroll/fallback просмотрены.

Действия используют зарезервированное место обычного toolbar Gallery. Его высота
не меняется при входе в rename. На коротком viewport безопасная область может
использовать верх своей карточки: только её icon/thumbnail скрываются opacity,
без перестройки layout. Соседние карточки не перекрываются. Clipping поля и
действий рассчитывается отдельно; pane-owned editor не наследует clip ribbon.
Если inline surfaces не помещаются, тот же редактор остаётся внутри панели.
Реальное колесо проверяет уход исходной карточки, fallback и возврат без потери
field object, draft, selection, URI, identity или focus, ниже фильтра.

Фильтрация backend меняет row map до model reset. Gallery хранит snapshot
валидного preview и разрешает его после публикации: пустая проекция очищает
visible cursor/URI, retained source получает новый индекс без сброса zoom/pan.
Frozen receipt открытого редактора не зависит от его видимости.

Полный прогон также выявил flat cursor: после фильтра `b` источник был корректно
выделен на строке 0, но root/viewport currentIndex оставались 1, currentUri пустой.
`filterAboutToApply` теперь фиксирует точный receipt до пользовательских set/clear
filter. После публикации Icons/Details разрешают его при прежних owner/viewport/
viewGeneration, без изменения focus, selection или scroll. Сигнал не перенесён
на internal refresh/toggleHidden, где прежний индекс уже может быть невалиден.
Один реальный Escape в фильтре проверяет clearFilter и возврат source на индекс 1.

## Каталоги переводов

Русский кадр выявил английские команды при правильном TS: встроенный QM имел
10 записей NewFolderEditor вместо 17. Обновлены QM через Qt6 lrelease; gate
сравнивает скомпилированные identities/values с новой компиляцией через lconvert,
а не binary layout или timestamps. Проверены comments/plural forms и дисковый
scratch; tmpfs/ramfs отклоняются. Root доказал RED на прежних QM, GREEN на новых,
10 unit checks прошли. Семь русских команд просмотрены в настоящем кадре.
Псевдолокаль содержит прежние 301 запись; её полнота не объявляется доказанной.

## Регрессия mkdir и точный receipt

Дополнительный legacy GUI-тест обнаружил timeout stage 4: папка существовала,
count=4, selectedCount=0. Трасса исключила гипотезу revision: capture/current=1.
Причина — GUI отправлял legacy Mutation::Mkdir, возвращающий `()`, с
Receipt.created_directory=None. Строгий consumer корректно отказался от публикации.

GUI теперь использует существующий MkdirChecked: identity родителя получается
через VFS в worker с Follow::Follow; ошибка/неполная identity не включает fallback.
Новый объект получает session-local identity из открытого FD существующего
create_checked, с его durability/replacement checks. Поздний leaf-path stat,
name-only adoption и ослабление revision guard не добавлены. Общий raw-byte
разбор родителя переиспользует прежний алгоритм Move.

GREEN-трасса показала полный receipt, включая mount id, admitted revision и точное
совпадение опубликованной entry. Обычный mkdir, hidden ru/narrow/reduced и ранний
ввод после фонового меню прошли. Временные 52 строки Rust-диагностики удалены;
сохранён полезный fail-only JSON snapshot C++ timeout. Реальный crossFS Move file
прошёл на двух дисковых btrfs st_dev, без RAM-подмены.

## Проверки и происхождение evidence

| Проверка | Результат и границы |
|---|---|
| Основной en workflow | 146 PASS на `77e366f`, плюс 2 clear-filter endpoint случая |
| ru + narrow + reduced | 149 уникальных применимых PASS; см. coverage manifest |
| Persistent editor regressions | 9 en + 9 ru/narrow/reduced + 3 focus-supersession + 2 Details/Tree PASS |
| После checked-mkdir fix | 20 five-view rename cases + Gallery scroll/fallback PASS |
| Создание папки | normal, hidden ru/narrow/reduced, background early-input normal-motion PASS |
| CrossFS GUI | file Move между реальными дисковыми ФС PASS; не полное доказательство directory Move |
| Финальный Rust suite | 771 libtest ok, ignored=0; 5 SKIPPED сообщений включают helper self-test, точное число сценариев из них не выводится |
| Rust lint / format | strict workspace/all-targets/all-features Clippy `-D warnings`, cargo fmt --check PASS |
| Статические gates | translations/QM freshness, Motion tokens, contrast и glyphs PASS |

Финальные build/suite/Clippy и затронутые GUI-пути проверены на `e1191cb`, после
удаления временной диагностики. Предсуществующие C++ compiler warnings в старых
smoke-ветках остаются отдельным долгом; Rust Clippy PASS не назван нулём warnings
всех языков.

ru/narrow/reduced acceptance возобновлялась по независимым case receipts после
исправления только fixture reveal. 67 прежних случаев и 5 boundary случаев дали
70 уникальных; 79 оставшихся завершили ровно 149. Source diff подтвердил неизменность
production inputs (`77e366f`), различались только workflow include/driver. Manifest
хранит per-case app SHA и provenance, без двойного подсчёта. После последующего
mkdir-only изменения повторены перечисленные затронутые пути.

Архив прохода: `/var/tmp/dpfm/evidence-rename-outside-20261130/` — logs, JSON/JSONL,
исходники SDK-примеров, SHA256SUMS и acceptance manifest. PNG после ручного просмотра
и собственные fixture/worktree удаляются по правилам проекта; shared target
сохраняется. Оригинальные prefix: rename-outside, rename-selection, gallery-actions,
gallery-scroll, catalog-*, flat-filter, mkdir-publication и mkdir-checked.

Ошибочные подготовки не посчитаны PASS: startup deferred getter; wheel по hint
вместо Gallery; невидимая source-строка в narrow (исправлено реальными Home/End/
стрелками и fresh-frame/exact-URI guards); требование menu-exit overlap при reduced
motion; неверный CLI supersession без --case cancel. Первое преждевременное
пересечение Cargo/GUI остановлено и не засчитано; последующие команды сериализованы
общим native flock lease.

## Открытые требования

Это controlled Qt offscreen/software acceptance, не физический compositor input.
Native Wayland/IME/AT, touch/pen, remote/watcher/filter combinations, high contrast
и large text требуют своих доказательств. REQ-SEL-934 остаётся partial.
Обычный Enter/create completion с новым focus intent, cross-entry native undo
history, настройка basename selection (REQ-SEL-936), paste grapheme cap/newline
normalization (REQ-SEL-943/944) не закрыты этим проходом. Полная спецификация
не заменена этой локальной приёмкой и не объявляется выполненной.
