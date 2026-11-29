# Команды активной панели и перенос фильтра — 2026-11-29

Срез относится к VIEW-061/062, active-pane routing, VIS-066 и связанным
требованиям фокуса. Это часть полной спецификации; не приёмка всего split/VIS.

## Контекст команд

`HicsFileManager.activeFileView` выбирает фактический FileView активной половины;
`activeFolder` читает его `activeDirectoryModel`, включая текущую модель Columns.
Старый alias `folder` относится к этому контексту, а обращения к первому/второму
источнику выполняются явно. Порядок `children[0/1]` больше не является API панелей.

Общие navigation/address, вид, сортировка, zoom, hidden, selection commands,
редакторы и свойства обращаются к активному контексту. Открытие файла сохраняет
view/model владельца до callback и отменяется при его навигации, смене вида или
уничтожении. Результат не переезжает в другую панель при перемене фокуса.
Обе панели отдельно подписаны на trash/move/delete ошибки своих моделей; focus restore меню
запоминает выбранный view до постановки callback в очередь.

Публичные отражённые сигнатуры `showCopyDialog()`, `showMoveDialog()`,
`showPermanentDelete()` и `activateRow(row, ask)` сохранены. Явный sourceView
передаётся через внутренние функции `*For`, без предположения, что default argument
JavaScript автоматически сохраняет прежний QMetaObject API.

«Копировать в другую панель» теперь открывает существующий CopyDialog с frozen
visible URI+identity sources и фактическим каталогом другой панели. Раньше
`sendToOtherPanel` вызывал `moveSelectionTo`. При подтверждении выполняется COPY;
источники сохраняются. Доступны отдельная кнопка и клавиатурный маршрут через
адресную строку и toolbar. Tooltip/accessibility name содержат назначение.

Кнопка недоступна, пока другая панель ещё читает каталог; ошибка получения
источников не превращается в тихий no-op. CopyDialog продолжает использовать
общий движок no-clobber и журнал; новый файловый движок для split не добавлен.

## Filter draft и время жизни

FolderModel экспортирует `filterStateJson()` и `filterStateChanged()`. Текст,
режим и case sensitivity принадлежат конкретной модели. Общий FilterBar хранит
только редактируемый draft с явным `editedOwner`; перед сменой владельца
незавершённый ввод применяется к прежней модели. Старый debounce не пишет в новую.
При возврате к модели с непустым запросом строка фильтра раскрывается без захвата
фокуса: закрытие пустого фильтра другой панели не прячет действующее ограничение.

В Columns→List оказалось недостаточно flush после смены владельца: новая модель
уже успевала скопировать старый запрос. Поэтому типизированные `copyFilterFrom`
и `attachSelectionContext` сначала посылают источнику `filterFlushRequested`.
Editor применяет pending draft синхронно, затем происходит копирование.
`QPointer` защищает обе стороны через reentrant callback; lifetime/thread
повторно проверяются до обращения к данным и установки connections.

Управляемая проверка набирает `right-` и меняет вид в том же стеке, до debounce.
Это scheduling injection, не естественное воспроизведение редкой гонки ввода.
Обычное переключение режимов независимо проверяется настоящими кнопками меню.

Эта проверка обнаружила реальный dangling QML callback: `Qt.callLater` оставлял
функцию карточки Columns после уничтожения её контекста. Runtime сообщил
`ownsSlot ... is not a function` и invalid context. Отложенные задачи Columns
теперь принадлежат виду/карточке; zero-interval Timer заменяет прежнее defer,
останавливается при pooling/destruction, сохраняет admission по URI и модели.
Постоянный polling и новый задерживающий ввод таймер не добавлены.

Отдельно воспроизведён Escape сразу после F2, до queued focus handoff. Ранний guard
`newFolderEditing` пропускал его мимо уже логически открытого редактора. Теперь
FileView принимает такой Escape и вызывает общий cancel; фактическая IME
composition проверяется через поле, выполняющаяся операция не отменяется.
Это не доказательство native IME на реальном Wayland seat.

## Визуальная граница

Панель отмечена семантическим primary outline. Pixel review обнаружил фон
ListHeader за закруглённым контуром. Header теперь получает тот же радиус верхних
углов нативного Rectangle: без нового framebuffer/mask и без смены hit geometry.
В проверке отрисованные внешние точки углов сравниваются с реальным Theme.surface.

Checked ToolbarButton использует парный onPrimaryContainer. Plain tooltip использует
inverseSurface/inverseOnSurface, body small, medium padding/radius по референсу
`shell/modules/nexus/navpane/NavLocations.qml:119–131`; текст путей — PlainText.
Tooltip остаётся Qt ToolTip с Popup.Item, без нового native window и захвата фокуса.

## Проверки и границы

`smoke_active_pane.inc` использует private disk fixture, routed pointer/key events,
два нетривиальных navigation stack, независимые виды, F2/F7+Escape, фильтры,
контролируемый draft handoff и CopyDialog. Клавиатурный маршрут явно использует
Ctrl+L→Tab→Space: произвольный Tab из вида может сначала активировать другую панель.
Проверка не подменяет это прямым вызовом action/forceActiveFocus.

Python harness независимо сравнивает bytes/inode **каждого исходного объекта**,
ровно один новый target, сохранность источника, отсутствие hard-link вместо copy,
три согласованных journal events и identity опубликованного target на диске.
No-copy вариант требует полностью неизменной фикстуры и пустого mutation journal.
Финальные runtime logs, gates и hash фиксируются после завершения приёмки.

Остаются открытыми:

- Move/permanent-delete фиксируют ownerModel, но не immutable source payload
  диалога: изменения selection/refresh внутри того же owner требуют отдельного
  backend+UI исправления. Вложенные mixed Tree операции тоже не объявлены закрытыми.
- Closing split всё ещё возвращается к первой половине; полная VIS-070 политика
  сохранения выбранной панели и независимого lifetime jobs требует реализации.
- Ориентация, splitter, полное session restore и отдельные состояния ошибки/загрузки
  каждой половины не принимаются по одному обновлённому общему toolbar.
- Два нетривиальных обычных history проверяются отдельно от полного Columns
  history. Дополнительный controller stress подтверждает фактическое вытеснение/
  повторную загрузку при cache32, восстановление cursor/scroll и отказ наследования
  после inode replacement. Полные no-reread/performance и pointer/scale матрицы
  этим не доказаны; VIEW-051/052 подняты только с unassessed до partial.
- Один CopyDialog/job и повторная команда во время cancel/finishing требуют
  отдельного аудита политики очереди. Clipboard frozen identity — прежний долг.
- Быстрый Escape при фокусе ещё вне FileView (toolbar/address) и все остальные
  engine-scoped QML callbacks не считаются покрытыми локальным editor fix.

## Противоречия клавиш в документации

Ctrl+Shift+M закреплён за NewFile в spec13:241 и spec14:396/817. Ошибочная привязка
split move к нему удалена; новая copy кнопка доступна Tab/Space. Сам NewFile этим
срезом не реализован и его требование не повышается.

Текущий Ctrl+K открывает filter, но spec14 KBD-011/053 требует command palette;
spec14 §3.2 назначает фильтру Ctrl+F. Это известное несоответствие, сохранённое
как текущий runtime route для этого среза, а не признание KBD-053 выполненным.
Ctrl+1…4 также описаны как focus regions в spec14 §3.2 и как режимы в других
разделах/текущем UI. Полная scoped binding policy должна разрешить противоречия
явно, без незаметного объявления обеих несовместимых таблиц выполненными.

## Дополнительная приёмка: обязательный M3 Expressive

По прямому повторному указанию пользователя внешний вид переключателя режимов
не принят. AGENTS.md §7 усилен обязательным gate каждого UI-среза; системные
результаты ниже не закрывают этот визуальный долг.

Три независимых read-only проверки текущих исходников выявили:

- Кнопка выбора вида всегда compact, меняет glyph по режиму, но не показывает
  подпись или признак раскрытия. Проверить понятность всей композиции, не только
  фон открытого меню. Стандартные checkbox уже удалены — это не текущий дефект.
- В одной поверхности смешаны пять режимов, масштаб и настройка одиночного клика;
  длинная настройка определяет ширину коротких вариантов. Крайние углы первой/
  последней строки не участвуют в press morph. Origin раскрытия требует runtime
  сверки с фактическим положением кнопки у правого края.
- В узком split 640 px колонка имени с minimumWidth=0 сжимается до исчезновения
  названий. Нужен единый контракт ширины строк/заголовка и горизонтального overflow;
  проверить contentX, resize handles, band selection и scrollbar admission. Простое
  добавление minimumWidth без этого контракта не считается исправлением.
- Наличие PNG и их SHA256 не доказывает визуального соответствия. Не хватает
  отдельной приёмки закрытой кнопки и selected hover/focus, unselected pressed,
  обычного восстановления фокуса; адаптацию и motion проверять на свежей сборке.

Предшествующий regression batch завершился exit 0 для SELECTION_CONTEXT,
SELECTION_HIDDEN_BAND, FILTER_RETAIN, HEADER_GEOMETRY, INPUT, COLUMNS_CLOSE и
COLUMNS_CLOSE_LOADING (логи `/var/tmp/dpfm/pane-*-regression.log` и
`pane-close-columns*.log`). Это доказательство соответствующих сценариев, а не
принятие узкой таблицы или общего соответствия M3 Expressive. Статусы VIS по этому
аудиту не повышались.

Следующая интеграция: `9f0fcb1` сохраняет Details canvas и добавляет горизонтальную
прокрутку с общим сдвигом заголовка; `adf023e` привязывает view popup к кнопке;
`c6f11ca` добавляет отдельный opt-in scrollbar oracle. Первый OpenGL запуск anchor
прошёл, кадр просмотрен: меню теперь открывается под кнопкой. Это не приёмка
полного дизайна переключателя. Первый horizontal запуск выявил ошибку самой пробы:
generic readiness return погасил её tick при загрузке второй панели; click сразу
после resize использовал старую геометрию. Include перенесён перед generic gates,
кнопка нажимается до resize. Повторный запуск
`/var/tmp/dpfm/details-horizontal-second.log` прошёл: действующий делегат сохраняет
имя, четыре пары column edges совпадают, настоящий drag меняет contentX без мутации
selection/prefs, углы обеих панелей проверены по пикселям. Narrow кадр после drag
просмотрен. Активная панель прокручена по X, поэтому короткие имена закономерно
уходят за левый край; в соседней непрокрученной панели имена читаются.

Последующий active-pane narrow regression выявил устаревший oracle: midpoint
расширенной строки лежит вне clipped viewport. Общий click helper теперь использует
пересечение с реальными clipping ancestors и окном. Это исправление пробы,
не доказательство пользовательского дефекта. Повторная сборка и narrow ru mouse
copy прошли; кадр непрокрученных панелей просмотрен — имена видны в обеих.

## Итоговая проверка интеграции

App SHA256: `6b2fccc72496e399f5d83201c54ab8b553c5f2af3c71e72f7a055b4563a4a58c`.
Сборка: `/var/tmp/dpfm/details-horizontal-build3.log`; после неё inputs не менялись.

- `/var/tmp/dpfm/details-active-ru-second.log`: настоящий mouse copy primary→secondary,
  ru/narrow/reduced, независимые bytes/inode/inventory и journal assertions.
- `/var/tmp/dpfm/details-secondary-copy.log`: keyboard copy secondary→primary.
- `/var/tmp/dpfm/details-header-final.log`: header drag/auto-fit/history и opt-in
  split640 horizontal thumb drag, prefs/selection/alignment/corner checks.
- `/var/tmp/dpfm/details-hidden-band.log`, `details-input.log`: регрессии PASS.
- `/var/tmp/dpfm/details-gpu-final/` и `details-gpu-final-ru/`: OpenGL backend/context
  подтверждены runtime, views/menu interruption/view-menu PASS. Кадр ru menu
  просмотрен: в низком окне Qt вынужден clamp перегруженного меню; это остаётся
  основанием переработки композиции, а не заявлением полного M3 соответствия.
- Форматирование PASS; `/var/tmp/dpfm/details-suite-final.log`: 741 libtest ok,
  8.2 s; ignored=0, наблюдались четыре SKIPPED сообщения (включая helper self-test;
  точное число условно пропущенных сценариев этим счётчиком не доказано).
- Motion, contrast (17 пар), symbols, translations (1058 сообщений), requirements
  и git diff --check PASS. Строгий workspace/all-targets/all-features Clippy offline
  locked с `-D warnings` завершился exit 0 (`details-clippy-final.log`). Это Rust gate;
  сборка всё ещё сообщает исторические C++ warnings в других smoke helpers.

Ни один из этих узких результатов не закрывает полную спецификацию. Переключатель
видов требует следующего визуального среза; immutable Move/Delete payload,
close-split context/job ownership и прочие ограничения выше остаются открытыми.
