# Асинхронный буфер, настройка переименования и drag закладок — 30.11.2026

Это проверенный промежуточный результат, не завершение спецификации. Реестр:
1878 требований, 56 met / 265 partial / 1557 unassessed. REQ-SEL-936 переведён
только в partial; наличие работающего локального сценария не доказывает весь
native/IME/AT и многоконный контракт.

## Что подключено

FilenameClipboardReader получает ограниченный поток через Qt-owned Wayland offer,
а immutable publisher обслуживает собственный текст. Worker не обращается к
чужому QMimeData на GUI-потоке. ClipboardBarrier выделен в общий модуль; build.rs
собирает все новые CPP и moc. Текстовое меню и клавиатура используют одну policy.
Состояния чтения и транспортной ошибки переведены на ru/en, QM пересобраны.

Во время ожидающей вставки Enter/Tab не подтверждают старое имя. Реальные правки,
смена цели/фокуса и внешний ввод сохраняют отмену. Узкое исключение глобального
input revision действует только для отклоняемых confirmation/modifier keys
текущего focused filename. Copy/Cut проверяют реальный диапазон, поскольку Qt
после Undo может оставить stale selectedText при пустом selectionStart…End.

PreferencesModel сохраняет interaction.rename_select_basename_only (default true)
в общей очереди atomic TOML. Каждая новая сессия rename фиксирует committed policy;
смена настройки не меняет текущий draft/selection. Каталоги и новая папка выделяются
целиком. Ctrl+H разделён между оконным Shortcut и FileView по владельцу фокуса:
synthetic Qt key иначе переключал hidden дважды.

Drag закладок учитывает press до активации DragHandler; Drawer не крадёт swipe.
Фоновый rubberBandDrag отключён под modal и отменяется при открытии modal.
Координата release сохраняется до deferred drop; Qt centroid reset не переносит
точку к началу сцены. Native drag finalization принадлежит callback, поэтому
изменение модели внутри onDropped не вызывает запрещённый Drag.cancel.

В галерее короткая подпись «Имя» находится у самого поля на одной строке;
кнопки остаются по центру поля с ограничением доступной областью. Высота reserved
slot определяется gallery mode до F2, поэтому появление редактора не двигает ribbon.
Воспроизведения исходного пользовательского бокового смещения пока нет. Исправлен
подтверждённый перенос/неверная привязка подписи; центрирование всей toolbar не вводилось.

## Доказательства

Приложение после общих gates: SHA256
`727bc95a9d10c4564daea834d1d82b41cf1ce428a51f2ae605319c8381064b3f`.

| Проверка | Результат и границы |
|---|---|
| Rust | 778 libtest ok, ignored=0; ниже перечислены условно неисполненные ветви |
| Общие gates | fmt, strict Rust Clippy workspace/all-targets/all-features, requirements, TS/QM, motion, contrast, symbols, diff — PASS |
| Helper units | test-suite parser: 7; translations: 10; private runtime: 12 — PASS |
| Настройка rename | 170 selection cases в пяти видах и двух policy + 4 menu/restart phases, ru/narrow; en/List отдельно 38 — PASS |
| Имя и paste в приложении | Details/Icons, Ctrl+V/Shift+Insert/реальное текстовое меню, newline/cap/byte escapes, immediate confirmation refusal, Undo/Redo и независимый byte/inode/payload/journal oracle — PASS |
| Закладки | en/wide и ru/narrow/reduced: drag → Escape → повторный drag → committed order → restart, без навигации/namespace mutation/QML warnings — PASS |
| Native text | Приватный no-Xwayland labwc: stock Qt producer → actual policy, Clipboard + PRIMARY, UTF-8 и 20k offer, byte cap и Undo, wl_keyboard.enter — 4 PASS; Weston Clipboard pair отдельно PASS |
| Native files | Приватный Weston + v2 runtime: stock peer Cut → own Copy → stock peer Copy, exact raw URI — PASS; сохранена v1 совместимость |
| SDK regression | Тот же новый probe на immutable adapter 20a81ca падает именно на empty-range Copy; current adapter проходит Copy/Cut и остальную policy suite |
| Визуал | После закрытия меню и нового кадра просмотрены Gallery en/normal, ru/normal и ru/narrow/reduced; Name baseline, label alignment/fit и field/action center проверяются семантически |

Основные исходные evidence: `/var/tmp/dpfm/rename-pref-five-ru`,
`nf-v2-labwc-keyboard`, `nf-v2-clipboard-prepared-focus`,
`native-file-clipboard-v2-regression`, `policy-range-negative-runtime`,
`gallery-label-final-en`, `gallery-label-final-ru-narrow`.
Итоговый архив: `/var/tmp/dpfm/evidence-async-prefs-places-20261130/`.

### Условные пропуски Rust

Raw cargo output сохранён отдельно: наблюдались 5 SKIPPED-сообщений, из них одно —
self-test счётчика. Не исполнены: nearly-full copy и real ENOSPC
(HICS_FM_TEST_FULL_FS не задан), trashless-mount retention
(HICS_FM_TEST_TRASHLESS_MOUNT не задан), absent-btime ветвь (данная ФС сообщает btime).
Это не доказательство этих четырёх сценариев. Настоящая дисковая EXDEV-граница
задавалась HICS_FM_TEST_SECOND_FS; RAM-ФС не подставлялась.

### Native provenance и ошибки фикстур

QtBase 6.12.0 pinned commit 025bdad181de241e81bf853c8a2d7bf3d19261a9,
проверенный архив и private runtime manifest с hash Core/Gui/plugin. Weston 15.0.1
из подписанного пакета. Labwc 0.20.3 pinned commit
e0a3970b0c70e321814e8004ff7c6dbc7aeaf884 собран с xwayland=disabled; actual Meson
introspection, binary SHA, --version -xwayland и manifest проверены до запуска.
Библиотеки wlroots0.20/libsfdo извлечены из пакетов с проверкой SHA и GPG.
Headless/pixman, отдельные HOME/XDG/Wayland, отсутствующие host buses; системные
пакеты и HICS не изменялись. Keymap fixture — disk-backed FD, не memfd/shm/tmpfs.

Client paint и wl_display.sync не доказывают repaint Weston: module frame ждёт
pixman frame_signal после построения сцены. Qt может не повторить activeChanged,
если состояние уже true; проверяется фактическое active после input/sync.
Выделение задаётся после consumer focus с deselect перед reselect и проверяется
непосредственно до paste. Предыдущая потеря выделения была ошибкой setup, а не
доказательством повреждения данных policy. PRIMARY отсутствует в Weston, поэтому
полный сценарий вынесен в labwc; неподдерживаемый протокол не заменялся успешным skip.

## Визуальные источники

[Material 3 text fields](https://m3.material.io/components/text-fields/guidelines)
прочитан в JS-браузере: короткая непереносимая подпись привязана к полю, supporting
text не должен сдвигать input. Референс HICS —
`/home/paperos/hyprstack-shell/shell/components/controls/StyledTextField.qml`:
outlined field, raised label и семантические роли. Используются Theme/Motion проекта.

[Текущая рекомендация navigation](https://m3.material.io/components/navigation-drawer/guidelines)
для Expressive предпочитает expanded rail. Работающий Drawer сам по себе не
доказывает окончательное Expressive-соответствие Places: композицию требуется
отдельно сверить с HICS и expanded rail. Этот проход не закрывает весь VIS.

## Следующие обязательные проверки

1. Pointer press по disabled Confirm воспроизвёл преждевременный выход из rename
   со старым draft (pending-pointer-red, actual app). Исправлено: отмена read/epoch
   синхронна, confirmationBlocked сохраняется до завершения текущей доставки.
   Отдельный hold не задерживает busy и Cut. Same-stack новая вставка защищена от
   старого callback; mouse-проверка списка/значков не доказывает touch/pen, mkdir
   и обе split-панели. Их adversarial coverage остаётся обязательным.
2. Native delayed writer/timeout/replacement и GUI responsiveness с управляемым
   producer gate (не sleep), actual-app PRIMARY gesture, IME/AT и XWayland peers.
3. Приватный v2 runtime требуется для внешней вставки; штатная упаковка и поддержка
   Qt minimum 6.9 ещё открыты. Native X11 FM не нужен: REQ-UX-023 запрещает его;
   REQ-UX-025 требует именно XWayland clients через compositor.
4. Реальные bounded disk-full/trashless/absent-btime fixtures, без заполнения host FS
   и без RAM. Расширенная typography/scale/RTL и единое supporting/error состояние.
5. Исходное боковое смещение Gallery проверить по конкретному пользовательскому
   состоянию; не менять field-centered placement только на основании старой жалобы.

## Дополнение: ранний клик по подтверждению

Проба `filename-paste-smoke.py --pending-pointer` отправляет window-level mouse
press/release по видимой, но disabled кнопке до завершения queued read. До
исправления редактор закрылся с прежним именем; это подтверждённый no-op exit,
не доказанная потеря данных. После исправления — четыре pointer-проверки
(два payload × список/значки), два menu-regression, Undo/Redo и независимый
precommit файловый/journal oracle. Same-stack повторный paste не теряет busy
от старого cancellation callback. SDK-проба отдельно сохраняет Ctrl+X.

Финальный повтор: 778 libtest ok, строгий Clippy и static gates PASS; ограничения
пяти SKIPPED сообщений выше сохраняются. Native component снова 4/4 Clipboard/PRIMARY
на приватном labwc; это не actual-app native pointer/IME proof. RU narrow/reduced
Gallery cancel PASS, кадр просмотрен. Evidence и SHA256 manifest:
`/var/tmp/dpfm/evidence-pending-pointer-20261130/`. App SHA256:
`7f7f743cbddef44fe2491bff72a478f567bc7daed7ddb77d2864581acffbff8f`.
