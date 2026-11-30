# Реализация: состояние и оставшиеся проверки

Цель: полная реализация всего входного ТЗ на Rust + QML и соответствие оформлению/анимациям HICS. Цель не заменяется готовностью одного среза. Дата начала: 27.11.2026.

## Новый сценарий: пустой файл, 30.11.2026

Добавлены «Создать файл» на панели/в ПКМ и Ctrl+Shift+M, inline ввод, Escape,
конфликт без перезаписи и выбор созданного объекта. Rust backend использует
проверенный parent FD, O_EXCL, fsync и отдельный create_file журнал/recovery.
Новая функция без Undo; шаблоны и полная native/IME/all-view матрица открыты.
Пять новых Rust tests, четыре EN/RU GUI случая и финальный RU повтор PASS.
Итог783 tests и strict Clippy PASS, кадры просмотрены. Реестр не повышался.
Подробности: `docs/implementation/CREATE_FILE_2026_11_30.md`.

## Метаданные и локализованные отчёты, 30.11.2026

Галерея получила отдельную панель имени/типа/размера/даты справа и узкий reflow
без перехвата внешнего колеса. Счётчики CopyReport/Gallery локализованы.
Реальный narrow RU report и Gallery navigation/rename regression PASS; общие
778 тестов и strict Clippy PASS, локальные исправления проверены целевым прогоном.
Columns получил только regression test существующей функции. Реестр не повышался.
Подробности: `docs/implementation/VIEWS_REPORT_BATCH_2026_11_30.md`.

## Внешний pending clipboard и Gallery anchors, 30.11.2026

12 native component cases PASS: Clipboard/PRIMARY, stopped producer, liveness,
timeout/cancel/local-owner replacement, поздний ответ и local/foreign recovery.
Четыре новых nonfirst/right-edge/partial Gallery случая, три projection cancel
regression и финальный ru narrow/reduced повтор PASS; кадры просмотрены.
778 тестов и strict Clippy PASS. Ни source-stage cancellation, ни IME/AT,
XWayland и полная визуальная матрица этим не доказаны. Реестр без повышения.
Подробности: `docs/implementation/NATIVE_CLIPBOARD_GALLERY_ANCHORS_2026_11_30.md`.

## Disabled confirmation и pending paste, 30.11.2026

Actual-app adversarial mouse-проба воспроизвела закрытие rename со старым draft
при клике по изначально disabled Confirm. Чтение теперь отменяется синхронно,
confirmation admission удерживается до завершения доставки; busy/Cut не задержаны.
Четыре pointer-case списка/значков + два menu-case PASS; новый same-stack read
защищён от старого callback. 778 тестов и строгий Clippy PASS, native component
Clipboard/PRIMARY 4/4, свежий RU narrow Gallery кадр проверен. Touch/pen, mkdir
и обе split-панели этим не доказаны. Реестр не повышался. Подробности:
`docs/implementation/ASYNC_CLIPBOARD_INTEGRATION_2026_11_30.md`.

## Async clipboard, rename preference и bookmark drag, 30.11.2026

Подключены ограниченный worker-backed Clipboard/PRIMARY transport, сохраняемая
политика выделения имени и pointer reorder закладок. Исправлены конфликты modal
с фоновым band, centroid reset, повторный Ctrl+H и ранний Enter/Tab при paste.
В Gallery короткая подпись находится у поля; сохранено field-centered placement.

778 Rust ok, strict Clippy/fmt/static/helper gates и targeted GUI проходят.
Четыре условных Rust-сценария (full disk, nearly-full, trashless, absent btime)
не исполнены; это явно отделено от PASS. Native external text transport проходит
4 Clipboard/PRIMARY cases в приватном no-Xwayland labwc; native file URI regression
на private Qt v2 также проходит. GUI/IME/AT, XWayland и packaging остаются открыты.
Реестр: 56 met / 265 partial / 1557 unassessed; процента общей готовности это не задаёт.
[Доказательства, пропуски и следующий проход](implementation/ASYNC_CLIPBOARD_INTEGRATION_2026_11_30.md).

## Entry completion, paste и Places, 30.11.2026

Подключены места/закладки с worker IO и atomic TOML, политика вставки имени,
защита нового фокуса после Enter и общая синхронизация cursor/scroll с native view.
Hardlink rename row0→row0 выявил поздний Qt layout; checked publication теперь
сначала завершает структурные изменения публичным forceLayout. Старые guards
сохранены. Gallery actions привязаны к центру поля имени с ограничением по
доступной полосе. Ошибочная промежуточная привязка к центру всей полосы отклонена
при финальном визуальном review: она отрывала действия от выбранной карточки.

777 Rust-тестов, строгий Clippy и targeted GUI проходят. Все затронутые новые
требования отмечены лишь partial: async foreign text clipboard, PRIMARY/native
матрицы, DnD, настройка sidebar и остальные источники ещё открыты.
[Контракты, доказательства и ограничения](implementation/ENTRY_PASTE_PLACES_2026_11_30.md).

## Outside rename, Gallery actions и checked mkdir, 30.11.2026

Исправлены подтверждение имени кликом вне поля, повторный одинаковый отказ,
семь команд HICS text menu, Ctrl+A после Qt Undo и реальная свежесть QM.
В narrow Gallery кнопки больше не уходят к соседней карточке; имя сохраняет
pre-F2 baseline, scroll/fallback остаётся в панели. Icons/Details сохраняют
точный cursor receipt при пользовательской фильтрации и её очистке.

Дополнительная регрессия выявила старый GUI Mkdir без created_directory receipt:
созданная папка не выделялась. Использован существующий MkdirChecked с worker
parent identity и FD receipt; строгие publication guards сохранены.

146 en cases, 2 clear endpoint cases, 149 уникальных ru/narrow/reduced cases,
23 persistent-editor regressions и финальные targeted rename/mkdir/crossFS checks
прошли. После последнего production fix — 771 Rust-тест, строгий Clippy и fmt PASS.
Это software/offscreen local-fixture scope; статусы требований не повышены.
[Протокол и открытые границы](implementation/RENAME_OUTSIDE_2026_11_30.md).

## Переименование остальных проекций и focus lifecycle, 30.11.2026

Исправлены минимальная ширина поля Icons/Gallery, независимая читаемая панель
ошибки, фактический viewport Columns и потеря cursor после успешного rename
в Columns/Gallery. Gallery actions центрируются по полю: замечание пользователя
подтверждено измерением6px, после исправления центры совпадают; ru/narrow/reduced
commit/cancel/conflict и en normal commit прошли, кадры просмотрены.

Сохранение направленного text selection после backend error использует точный
post-native readOnlyChanged, без rename Timer0. Context menu передают focus до
native exit; поздние callbacks не забирают более новый focus. Visible-lifecycle
guard не позволяет фоновому band/row input отменять нажатие пункта меню во время
enter. Эти дефекты доказаны red-first; анимации и ранний input сохранены.

Icons/Columns/Gallery: 18 en/ru сценариев, menu-only, filter-focus supersession
и 8 повторов conflict прошли. Shared Details/Tree: 2 persistent-editor и 20 Tree
сценариев прошли. Background Create folder отдельно воспроизвёл тот же exit bug;
после handoff en/ru проходят ранний draft/selection, Escape и прежний mkdir suite
с независимым namespace/journal oracle. Финальные 768 Rust-тестов, строгий Clippy,
статические gates и GUI-перепроверка прошли; кадры просмотрены.
Статусы остаются partial. [Протокол и открытые проверки](implementation/RENAME_PROJECTIONS_2026_11_30.md).

## Редактор в области имени, 30.11.2026

Исправлена реальная высота имени List: оно больше не опускается относительно
иконки и метаданных. Постоянный редактор привязан к области имени, не заменяет
всю строку и не принадлежит recycled delegate. Details/Tree проходят реальную
прокрутку с уходом исходной строки, controlled refresh и подтверждение Enter/мышью;
сохраняются QObject поля, текст, cursor/selection и frozen URI.
Длинная ошибка не сдвигает поле: отдельная bounded панель прокручивается мышью.
Проверены ru narrow/reduced, raw-byte имена, error tail и независимые disk/journal
oracles. Fallback компактный, ниже header; кадры просмотрены после анимации.
Остальные виды, filter/native IME и весь Tab/focus-loss workflow ещё не приняты.
[Протокол и границы](implementation/INLINE_RENAME_2026_11_29.md).

## Переименование в дереве, 29.11.2026

Tree F2 и меню подключены к общему checked/journaled rename с frozen identity,
NoReplace и raw-byte именами. Обычный refresh сохраняет черновик; подтверждённый
rename переносит текущие раскрытые ветви. Восемь GUI-сценариев проходят en и
ru+narrow+reduced, включая конфликт, Escape, source replacement и byte-name.
Исправлен повреждённый ключ перевода byte-hint, добавлен red/green catalog gate.
761 Rust-тест, строгий Clippy и 9 Python-проверок прошли. Настроенная дисковая
crossFS-граница btrfs проверена тестами и GUI file/directory/empty; это частичный
перенос с сохранением источника, не полное выполнение OPS-041.
Последующий срез переносит retained descendant receipts с owner/epoch/token guards;
контролируемая проба обнаруживает дефект старой логики при раскрытии ветки.
[Протокол сохранения выбора](implementation/TREE_RENAME_SELECTION_2026_11_29.md).
Построчный редактор остаётся открыт.
[Протокол и границы проверки](implementation/TREE_RENAME_2026_11_29.md).

## Операции дерева и размещение больших меню, 29.11.2026

Снята старая заглушка Tree Shift+Delete; Move/Delete подключены к настоящему меню
дерева и frozen-source подтверждению. Приёмка выбирает два файла из разных ветвей
физическими twisty/Ctrl-click, затем сверяет namespace/bytes/inode и journal внешним
процессом. Меню дерева использует общие HICS Expressive controls. Ошибки сохраняют
границы слов и семантический foreground кнопок.

Визуальная проверка выявила общий lifecycle дефект: Qt positioner запоминал scale
0.96 до анимации и оставлял большую поверхность за краем окна после роста до 1.
Инициализация spatial motion перенесена на правильную фазу Transition без отключения
анимации и без private clamp. Протокол и оставшиеся ограничения:
[TREE_OPERATIONS_2026_11_29.md](implementation/TREE_OPERATIONS_2026_11_29.md).
Последующий срез исправил successor после permanent-delete в Tree и сохранение
реальных панелей при закрытии split. Проверены обе стороны, Columns, история,
выделение/прокрутка и узкое окно; исправлено вытеснение активного столбца превью.
REQ-SEL-033 остаётся partial: результат для Tree не доказывает все виды удаления.
Последующая приёмка доказала pending GUI job lifetime при hide обеих сторон и
проверила native QAccessible hidden states/focus; AT-SPI/Orca и background Copy
остаются открыты. Найдены и исправлены уход cursor за viewport после появления
selection footer и отсутствие ролей списка/строк в Columns. Результаты:
[SPLIT_SUCCESSOR_2026_11_29.md](implementation/SPLIT_SUCCESSOR_2026_11_29.md).
[SPLIT_NATIVE_ACCEPTANCE_2026_11_29.md](implementation/SPLIT_NATIVE_ACCEPTANCE_2026_11_29.md).
Последующий safety-срез устранил потерю captured identity в обычном flat Trash:
red/green через настоящий Delete и независимый backend-тест, 755 тестов и строгий
Clippy PASS. Checked EXDEV остаётся открыт; residual syscall race
не объявляется устранённой. [Подробный протокол](implementation/TRASH_SOURCE_IDENTITY_AUDIT_2026_11_29.md).

Обычный Tree Delete и команда меню теперь работают с frozen mixed-parent sources.
Проверены файлы, ссылки, каталоги и parent+child → одна полная trash entry; successor
сохраняет клавиатурную непрерывность. Семь GUI-сценариев проходят normal en и
ru+narrow+reduced. Финальный disk-only suite: 758 libtest ok, строгий Clippy PASS;
crossFS без второй дисковой ФС отдельно skipped, не считается проверенным.
Legacy обращения тестов/GUI-драйвера к RAM-диску удалены; запрет подкреплён runtime
проверкой findmnt до создания fixtures. [Протокол](implementation/TREE_TRASH_2026_11_29.md).

## Новая композиция видов и снимки Move/Delete, 29.11.2026

Переключатель показывает текущий вид и chevron, а дополнительные параметры открывает
в настоящем submenu. Просмотрены ru/en, narrow, reduced и controlled double text /
DPR1.25 кадры; проверены native cascade keyboard/mouse и обычный возврат фокуса.
Полная VIS-матрица приложения остаётся открытой. Это последующее изменение относительно
описанного ниже непринятого старого дизайна переключателя.

Move/Delete фиксируют identity-bearing snapshot до открытия диалога и используют
его при подтверждении. Проверены controlled selection/location mutation, отказ при
подмене и не-UTF-8 имена с независимым файловым/journal oracle. Исправлен queued
split focus, перехватывавший более новое меню. Остаточная check→unlinkat race и
полноценный permanent-directory deletion остаются открытыми. Протокол и ограничения:
[EXPRESSIVE_FROZEN_2026_11_29.md](implementation/EXPRESSIVE_FROZEN_2026_11_29.md).
Новые met/проценты готовности не заявляются.

## Активная панель и узкая таблица, 29.11.2026

Команды toolbar, история, выбор вида и фильтр маршрутизируются в активную панель;
отложенный draft сохраняется своему владельцу до смены проекции. Copy to other
panel открывает настоящий picker с зафиксированными источниками и назначением;
проверены обе стороны и независимый файловый/journal oracle. Исправлены lifetime
отложенных задач Columns и ранний Escape inline-редактора.

Узкая Details больше не сжимает имена до нуля: сохранённые ширины колонок образуют
горизонтально прокручиваемый canvas с синхронным заголовком. Реальный drag ползунка
не меняет выделение/настройки. Меню вида явно привязано к кнопке; текущая перегруженная
композиция самого переключателя **не принята по M3 Expressive** и требует переработки.
Подробные доказательства, известные ограничения и протокол приёмки:
[ACTIVE_PANE_2026_11_29.md](implementation/ACTIVE_PANE_2026_11_29.md).
VIEW-051/052 подняты лишь до partial; новые VIS/met по этим изменениям не заявлены.

## M06 и прерывание меню, 29.11.2026

Подключён crossfade старого снимка и новой активной проекции без задержки команд,
с ресурсным пределом и reduced motion. Пиксели frozen-слоя проверяются против
исходного кадра. Найден и обойдён guard Qt Menu, терявший reopen во время exit;
добавлена приёмка observed open→close→open и фокуса после mode action.
Доказательства и ещё не проверенные сценарии:
[VIEW_MOTION_2026_11_29.md](implementation/VIEW_MOTION_2026_11_29.md).
Это не полная визуальная приёмка M3/VIS, статусы реестра не повышены.

## Startup views.json и обязательность M3 Expressive, 29.11.2026

Добавлено видимое сообщение об отказе загрузки views.json, безопасные детали и
переход к каталогу в активной панели. Настройки-источник сохраняются; исправлена
обнаруженная пробой рассинхронизация активной split-панели с реальным фокусом.
Доказательства и границы: [VIEW_STATE_NOTICE_2026_11_29.md](implementation/VIEW_STATE_NOTICE_2026_11_29.md).
REQ-CFG-002 остаётся partial. M3 Expressive закреплён как блокер визуальной
приёмки, включая переключатель режимов; незакрытые переходы M06 и runtime-риски
перечислены в [визуальном аудите](implementation/M3_VIEW_SWITCH_REVIEW_2026_11_29.md).

## Диапазон ошибки фильтра в интерфейсе, 29.11.2026

**`REQ-SEARCH-002` доведён до интерфейса:** байтовый диапазон ошибки парсера доходит от
`filter.rs` до QML и подсвечивается в поле фильтра. Раньше `filter.rs` гасил ошибку
через `.ok()`, невалидный запрос молча терял кавычки, а `filterError` умел только
glob/regex/normalization.

- `FilterError::QueryParse { code, span }` + `FilterError::span()`; `apply`/`refine`
  возвращают байтовый span вместо его отбрасывания.
- Синтаксис запроса разбирается и применяется только в Plain/Fuzzy: в Glob/Regex
  `size:>10QQ` — литерал имени, а не ошибка (раньше Glob молча падал на нём).
- `filterErrorStart`/`filterErrorLength` — UTF-16 единицы отображаемой иглы (`-1`
  для отказов без диапазона: regex недоступен, нормализация).
- `FilterBar.qml` помечает диапазон подложкой `errorContainer` и подчёркиванием
  `error`; клик переносит курсор и выделяет текст. Сообщение называет правило вместо
  «not a number with a known unit» (новые коды `filter_query_*`, ru/en + `.qm`).
- Рядом: модель фильтрует lossy-текст имени (`from_utf8_lossy`), а не
  `display_one_line` с видимыми `\n`/`\u{FFFD}`.

Дискриминация проверена: span → `0..0` валит 6 из 8 новых тестов; возврат к `.ok()` —
те же 6. GUI-проба `HICS_FM_SMOKE_FILTER`: `start=5 length=5` на `size:>10QQ`, тот же
срез на `name:отчёт size:>10QQ`, `-1` для regex-отказа.

## Актуальное уточнение, 28.11.2026

Ниже сохранён исторический журнал этапов; старые числа `132 met` и проценты не
являются текущей оценкой готовности. Независимый разбор всех 132 прежних `met`
находится в `implementation/audits/met-shard-{1,2,3}.json`. После проверки
нормативных формулировок реестр содержит **35 met, 233 partial, 1597 unassessed**.
Это учёт доказанности отдельных требований, а не процент завершённости продукта.

Добавлены работающая галерея, ограниченные растровые миниатюры, превью колонок и
безопасные копирование/свойства вложенного выбора дерева. Большинство требований
этих разделов остаётся частично выполненным. Проверки и ограничения нового
прохода описаны в [implementation/INTEGRATION_2026_11_28.md](implementation/INTEGRATION_2026_11_28.md).
Размеры во всех окнах приведены к читаемым единицам; точные байты сохранены дополнительно.

Интеграционный checkpoint 28.11.2026: добавлены runtime-кэш миниатюр с повторным
изолированным декодированием, inotify-наблюдение XDG user directories, локализованные
названия MIME и сохранение источника дерева для ручной проверки после межфайлового
копирования. Базовый аудит зарегистрировал 619 libtest PASS (6,5 с тестов, 8,8 с
подготовки); strict workspace Clippy прошёл. Это не оценка полноты ТЗ.
GUI-проверки обычной и узкой русской компоновки подтвердили Gallery, размеры,
историю сохранённых источников и навигацию к подтверждённому каталогу. История
проверена синтетическим журналом с реальными payload, а не полноценным cross-FS
сценарием. Нативный Wayland clipboard, restore/purge и остальные явно указанные
ограничения остаются открытыми. Подробности: implementation/{THUMBNAIL_CACHE,
VIEW_STATE_LRU, FILE_TYPE_NAMES, MOVE}.md.

Следующий проверенный checkpoint: **620 libtest PASS**, 6,6 с тестов (52,3 с
отдельной подготовки после изменения C++), strict workspace Clippy, fmt и
статические motion/translation/requirements gates — PASS. Явный v2 retirement
marker заменяет угадывание по имени каталога. У одиночного cross-FS move убрано
удаление источника после проверки; GUI журналирует копию и честно показывает
частичный результат. Обновлены точные/относительные времена с наносекундами и
локальными DST offsets. GUI FORMAT, Gallery, v2 retained history и legacy recovery
navigation прошли. Полноценный native foreign clipboard по-прежнему **FAIL**:
независимый Wayland peer достиг actual receive, но получил пустые потоки.
Native own snapshot paste — PASS; эти сценарии не объединены в ложный общий PASS.
Подробности: FILE_TIMES.md, RETAINED_JOURNAL.md, MOVE_ENTRY_SAFETY.md и
NATIVE_CLIPBOARD.md в implementation/. Приложение в систему не устанавливалось.

Предыдущий checkpoint восстановления/транспорта: **641 libtest result PASS**, 6,5 с
тестовой фазы, strict Clippy и 10 проверок runtime/staging — PASS. Реальный pointer
сценарий на разных ФС подтвердил partial move дерева и двухэтапное явное восстановление,
сохраняя destination copy, hardlinks, symlink и raw имена. Отдельный native Weston
сценарий подтвердил живой clock/hover/resume без сброса модели и выбора. Приватный
Qt 6.12 runtime теперь проходит stock-peer cut → own Copy → stock-peer copy;
системный Qt не менялся. Это было transport acceptance; пользовательский Paste
добавлен следующим срезом, описанным ниже. Ограниченный restore
не означает общий Undo и не закрывает REQ-OPS-041/083 целиком. Подробности —
[RESTORE_SOURCE.md](implementation/RESTORE_SOURCE.md),
[NATIVE_CLIPBOARD.md](implementation/NATIVE_CLIPBOARD.md),
[FILE_TIMES.md](implementation/FILE_TIMES.md).

## Пользовательский Paste, 28.11.2026

Подключены Paste на панели и в меню, Ctrl+V/Shift+Insert и Cut через Ctrl+X/меню.
`PasteJob` фиксирует назначение до чтения clipboard, проверяет его идентичность
при мутации и передаёт Copy/Move в общий журналируемый engine. Ошибки источника
разделяются по элементам. Реальные native GUI сценарии Copy/Cut × меню/клавиатура
проверили raw URI, содержимое, source lifetime и committed journal.

Полный workspace audit: **646 libtest ok results**, 6,7 с тестовой фазы и 0,2 с
подготовки; 0 ignored, два наблюдаемых SKIPPED сообщения включают self-test
счётчика и не равны точному числу условных пропусков. Предыдущий прогон также
получил 646 успешных результатов, но не прошёл бюджет из-за повторной C++ сборки
после изменения пробы; лимит не ослаблялся. Итоговый лог:
`/tmp/hics-paste-workspace-audit4.log`. Строгий workspace Clippy `--all-targets
--all-features -- -D warnings` прошёл, финальная app-сборка прошла. Проверки
970 сообщений перевода, motion, контраста, глифов, fmt и runtime/staging — PASS.
Финальные native GUI результаты: `/tmp/hics-paste-{copy,cut}-{context,keyboard}-final`;
контекст дерева/округления — `/tmp/hics-paste-tree-context.log`.

Сброс/подсветка Cut, выбор вставленных объектов, полный конфликтный сценарий,
внешние FM → реальные операции и другие ограничения остаются открытыми.
Следующий обязательный раздел — lifecycle Cut и независимый внешний Paste.
См. [PASTE.md](implementation/PASTE.md). Новых `met` этот срез не добавляет.

## Завершённый проверочный проход Cut, 28.11.2026

Добавлены общая подсветка/бейдж во всех пяти видах, Escape без сброса выделения,
точное потребление собственного Cut после committed Move и снятие подсветки
при настоящей смене владельца буфера. Исправлены lifetime опубликованного MIME
при уничтожении проекции, reentrant reader callbacks, координаты blank-space
клика и тип проекции Loader при переключении дерева.

647 libtest ok results (6,4 с тестов; 9,4 с отдельной подготовки), strict workspace
Clippy all-targets/all-features, fmt, motion, 978 переводов, contrast/glyph audits — PASS.
Native five-view Cut/Escape и reentrant reader: `/tmp/hics-cut-visuals-final`.
Четыре Own Cut → stock peer owner loss → GUI Copy/Cut Paste:
`/tmp/hics-cut-ownerloss-{copy,cut}-{context,keyboard}-final` — PASS.
Собственный завершённый Move + manager сохранённый URI без Cut:
`/tmp/hics-own-cut-manager-final` — PASS. Дерево/ПКМ:
`/tmp/hics-cut-tree-regression.log` — PASS. 10 runtime/staging и 5 parser-audit
fixture checks — PASS. Ограничения SKIPPED/accounting и headless hardware scope
не изменились; новые met по наличию кода не объявлены.

[Протокол и границы](implementation/CUT_LIFECYCLE.md). Выбор вставленных объектов,
полный конфликтный workflow, complete cross-FS Move/Undo, network/archives/index,
HICS compositor и остальные требования остаются открытыми. Исследования
[Yazi](implementation/YAZI_REUSE_REVIEW.md) и
[COSMIC](implementation/COSMIC_REUSE_REVIEW.md) не означают замены ядра.

## Текущий этап

Основа M0 из `spec/25-roadmap.md` и первые части следующих этапов: Rust/VFS local listing/stat, CLI, Qt cache и QML executable; история, выделение, список/значки, hidden projection без reset, фоновая name sort, просмотр свойств, M3 palette/font adapter и первый портальный путь активации. Весь roadmap сохраняется: M0 performance/CI gates ещё не закрыты, операции/сеть/архивы/индекс и многие другие требования не реализованы. Это **не** готовый файловый менеджер и не заявление полного соответствия ТЗ.

## Проверенные части

- Rust 1.85.0 установлен локально для сборки без изменения профиля shell.
- До добавления Qt-моста прошли 8 unit/integration tests и 4 doc tests.
- Проверены реальные временные каталоги: non-UTF-8 bytes, symlink, hidden entries, поколения, отмена, deadline и отсутствующее место.
- Первый независимый `cargo clippy --workspace --all-targets -- -D warnings` ядра/VFS/backend/CLI прошёл. Qt-мост и последующие изменения требуют повторного прогона.
- Добавлен scanner нормативных таблиц, учитывающий цифровые AREA A11Y/I18N и ID в любой колонке: 1865 определений, без дублирования ID.

## Результаты заключительного прогона этого этапа

- `cargo test --workspace --locked`: PASS, 8 unit/integration tests и 4 doc tests; crates Qt/app также компилируются в test profile.
- `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`: PASS.
- `python3 scripts/gui-smoke.py --output /tmp/hics-fm-first-frame.png`: PASS — настоящий QML root, три записи приватного каталога, сохранённый кадр визуально просмотрен.
- CLI JSON проверен на настоящем временном каталоге: natural order, hidden filter, точные non-UTF-8 bytes и отказ относительного пути.
- GUI smoke использует Qt offscreen/software, не Wayland/реальный GPU. Он не подтверждает реальные clicks, focus, HICS effects и производительность.
- `cmake -S . -B build -G Ninja`: PASS (configure). Полная отдельная CMake-сборка/install в этом проходе не выполнялась.
- Реестр [implementation/requirements.json](implementation/requirements.json) включает все 1865 нормативных требований. Статус `unassessed` не означает выполнение/отмену; evidence будет добавляться по каждому требованию.

Установлен только Rust toolchain для разработки. Приложение в систему, в автозапуск и в defaults не установлено; пакет HICS не менялся.

## Существенные незавершённые работы

Все требования ещё не получили реализации и evidence. Остаются полная VFS API/capabilities, операции с журналом и конфликтами, корзина, метаданные и preview sandbox, все виды, вкладки/split, полный pointer/keyboard parity, поиск/индекс, теги, сеть/архивы/устройства, FileManager1 и launch integration, пользовательские настройки, полный a11y/i18n, packaging и release gates.

GUI использует базовую компоновку. Добавлен адаптер сохранённой M3-палитры `$XDG_STATE_HOME/hics/scheme.json`: QtConcurrent-чтение с лимитом 128 КиБ, проверка девяти используемых ролей, QFileSystemWatcher каталога/файла, debounce, ограничение одной фоновой задачи и сохранение последней корректной палитры. При отсутствии темы действуют fallback цвета. Полный token adapter, шрифты/Material Symbols, SDF-блобы и HICS motion contract ещё должны быть реализованы и визуально проверены. Предпросмотр темы и динамический high contrast оболочки не экспортируются этим JSON и пока не синхронизированы. Текущий экран не считается соответствующим полному дизайну.

Производительность больших каталогов ещё не измерена. Первый UI-путь собирает и сортирует результаты перед отправкой в модель: streaming first-paint budget не закрыт. Должны быть добавлены измерения и инкрементальный порядок без нарушения semantic input targets.

## Обнаруженные расхождения документации

1. `RowSnapshot` с показанными полями не может занимать 32 bytes; требования к данным и памяти не считаются подтверждёнными до реального layout/test.
2. Старый checker `REQ-[A-Z]*` пропускает A11Y/I18N; фактический scanner теперь находится в `scripts/check-requirements.py`. Входные источники и старые ID не переписываются механически.
3. Первичная документация CXX-Qt 0.7.3 содержит virtual inheritance examples. Формулировка ТЗ «override не поддерживается» неверна; C++ модель-кэш всё равно нужна для принятого требования data() без FFI.
4. Генераторы CXX должны иметь совместимую версию: в Cargo.lock `cxx-gen` закреплён на 0.7.160 вместе с `cxx`/`cxxbridge` 1.0.160. Автоматическое обновление cxx-gen отдельно ломает символы моста.
5. Библиотека моста использует CxxQtBuilder::library + Cargo links; конечный executable отдельно собирает экспортированные resource/plugin initializers. Простой compile Rust не доказывает загрузку QML.

## Следующий работающий срез

Завершить проверку загрузки настоящего QML и отображения реального листинга в приватном тестовом HOME. Затем реализовать theme adapter и HICS controls/motion, полноценную навигацию/представления и операции по этапам ТЗ. Ни один этап не принимается вместо полной исходной цели.

## Проверка адаптера палитры (27.11.2026)

- `scripts/test-palette.sh`: PASS — изолированный XDG_STATE_HOME, первое чтение, атомарная замена через QSaveFile, сохранение последнего значения при malformed JSON, восстановление после исправления.
- `cargo build --workspace --locked`: PASS.
- `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`: PASS.
- `scripts/gui-smoke.py --output /tmp/hics-fm-palette-frame.png`: PASS; fallback-кадр просмотрен. Проверка offscreen не доказывает Wayland/GPU performance или полное соответствие HICS.
- Фоновая задача чтения захватывает только путь, не QObject. События во время чтения объединяются в повторное чтение; устаревший результат при ожидающем обновлении не публикуется.
- Метаданные для установки QFileSystemWatcher пока проверяются в Qt-потоке; перенос установки наблюдения и обработка зависающих/сетевых XDG-путей остаются инженерным ограничением этого среза.

## Шрифты и первые motion-токены HICS (27.11.2026)

- В Qt resources включены исходные Google Sans Flex (OFL 1.1) и Material Symbols Rounded (Apache 2.0), лицензии сохранены в `data/fonts/`. Сетевой загрузки и системной установки нет.
- Кнопки используют радиусы 16/8/12 и effects duration 200 мс с Bézier `[0.34, 0.8, 0.34, 1, 1, 1]` из `shell/plugin/src/Hyprstack/Config/tokens.hpp` и `components/controls/ButtonBase.qml`. Hover opacity 0.08, press opacity 0.1. Радиус не меняет layout/hit area.
- Применены Material Symbols `home`, `arrow_upward`, `refresh`, `folder`, `draft`; наличие всех пяти ligatures проверено в GSUB поставленного шрифта (включая ExtensionSubst).
- `HICS_FM_REDUCED_MOTION=1` обнуляет добавленные анимации. Это временный параметр запуска: полноценная пользовательская настройка, портал доступности и синхронизация с оболочкой ещё не реализованы.
- Не реализованы точный ripple, весь набор variable font tokens/масштабирования, живые настройки токенов HICS и SDF-блобы. Новые контролы не считаются полным выполнением визуального контракта.

Проверка этого среза: `cargo build --workspace --locked` и `cargo fmt --all -- --check` PASS; GUI smoke PASS в обычном режиме и с `HICS_FM_REDUCED_MOTION=1`. Smoke дополнен проверкой FontLoader.Ready для обоих шрифтов и нулевой effects duration в reduced motion. Кадр `/tmp/hics-fm-fonts.png` визуально просмотрен: Material Symbols отображаются глифами, текст читаем. Offscreen не проверяет реальные pointer/keyboard анимации и производительность Wayland.

Заключительные проверки: строгий Clippy `--workspace --all-targets --all-features --locked -- -D warnings` PASS; повторный `scripts/test-palette.sh` PASS; `scripts/check-symbols.py` PASS для всех пяти используемых имён. Последний скрипт использует fontTools только как инструмент разработки.

## История навигации (27.11.2026)

Добавлен чистый Rust NavigationHistory на 256 посещений на вид. Reload текущего URI не создаёт дубликат и не удаляет forward branch. Новый URI после back удаляет forward branch. Сохраняются точные байты URI, включая non-UTF-8. Модель экспортирует canBack/canForward и goBack/goForward; кнопки доступны мышью и с клавиатуры (Alt+Left/Right), добавлены обработчики боковых кнопок мыши. Обновление содержимого по-прежнему защищено generation/cancellation. История пока сохраняет и адрес неуспешного перехода, позволяя уйти назад со страницы ошибки.

Восстановление выделения/scroll anchor ещё не реализовано; это не считается выполнением REQ-VIEW-005. EntryId текущего backend привязан к поколению и пока не является устойчивым якорем между листингами. Нельзя заменять требование сохранением одной пиксельной координаты или номера строки. История не сохраняется между запусками и пока существует только у единственного FolderModel.

Core tests PASS: ветвление, reload, исчерпание back/forward, лимит истории, сохранение raw bytes. GUI smoke расширен опциональным HICS_FM_SMOKE_NAV=1: вход в fixture folder → back → forward → back, проверка count и canBack/canForward на каждом шаге. Это проверяет вызовы Qt/Rust, а не реальное физическое нажатие боковых кнопок.

Проверка навигации: оба GUI прогона (`HICS_FM_SMOKE_NAV=1`, с reduced motion и без) PASS после явного cxx_name для canBack/canForward. До исправления тест корректно выявил undefined QML properties и завершился ошибкой 21. GUI script теперь отклоняет любые предупреждения hics-fm-qml, даже при exit 0. Кадр `/tmp/hics-fm-navigation.png` просмотрен. Семь используемых Material Symbols проверены `scripts/check-symbols.py`, PASS. `cargo fmt --all -- --check` PASS.

Заключительный строгий Clippy `--workspace --all-targets --all-features --locked -- -D warnings` после истории навигации: PASS. Приложение не установлено в систему; исходники оболочки HICS не изменялись.

## Единая модель выделения (27.11.2026)

Rust Selection расширена replace/clear/select_all/add_range/lead/ids. Исправлен Toggle: Ctrl-клик сохраняет anchor согласно §3.3 входного ТЗ. Range использует порядок текущей проекции, AddRange сохраняет старый набор. Core tests PASS (7 unit + 4 doc), в том числе новый сценарий якоря, union диапазона, empty range anchor и Ctrl-toggle последнего элемента.

FolderModel владеет Selection и картой EntryId→строка; C++ получает только изменённые строки, обновляет cache role isSelected и испускает один dataChanged с этой ролью. data() по-прежнему без FFI/I/O. selectedCount экспортируется с явным cxx_name. При смене поколения набор очищается, исключая ошибочный выбор чужого элемента с повторно использованным ID. Устойчивое сохранение выделения при reload остаётся открытым до устойчивых идентичностей backend.

QML: одиночный/Ctrl/Shift/Ctrl+Shift клик, Ctrl+A, Escape, стрелки/Home/End с модификаторами, пустой фон, меню select all/clear, счётчик, Accessible.selected из модели; рамка фокуса отделена от selection. Alt/Meta не используются для выделения. Ctrl+стрелки перемещают визуальный курсор без изменения набора. Пока нет Ctrl+Space с IME guard, PgUp/PgDn, drag-rectangle, выделения по шаблону, инверсии, selection history, сохранения при обновлении, полного a11y focus/lead contract и GUI-тестов физического ввода. Полное выполнение REQ-SEL не заявляется.

Добавлен опциональный smoke HICS_FM_SMOKE_SELECTION=1: проверка Replace→Toggle→Range→AddRange→Toggle→Clear→All→Clear через Qt invokables и проверка каждой из трёх строк C++ cache, не только selectedCount.

Сквозной selection/cache smoke и навигация PASS в обоих режимах reduced motion; сборка PASS, fmt PASS, строгий Clippy первого среза PASS. Добавлен HICS_FM_SMOKE_INPUT=1: синтетические Qt mouse/key events через QQuickWindow, а не прямой вызов invokable. Первый прогон вернул 33 (клик до polish/layout делегатов). Тест переведён на readiness QQuickItemGrabResult::ready перед вводом, без sleep; результат повторного прогона фиксируется ниже.

Повторный input smoke после ожидания ready: PASS. Комбинация HICS_FM_SMOKE_INPUT=1 + HICS_FM_SMOKE_SELECTION=1 + HICS_FM_SMOKE_NAV=1 PASS в обычном и reduced-motion режиме. QMouseEvent/QKeyEvent доставляются в QQuickWindow; проверены обычный клик, Ctrl-клик, Shift-клик, Ctrl+A и Escape с проверкой cache каждой строки. Это синтетический Qt offscreen ввод, не физический ввод/Wayland. Кадр `/tmp/hics-fm-selection-input.png` просмотрен: рамка фокуса остаётся видна при нулевом выделении, счётчик соответствует модели. Полный набор стрелок/IME/DnD/a11y остаётся непроверенным.

Заключительный прогон выделения: `cargo test --workspace --locked` PASS (11 unit/integration + 4 doc tests), строгий Clippy всех targets/features PASS. В requirements.json REQ-SEL-007…011 получили статус partial с путями evidence и явными оставшимися проверками; завершение этих требований по всем видам не заявляется. HICS repo не менялся, установка не выполнялась.

## Наблюдаемая локальная идентичность (27.11.2026)

Добавлена LocalIdentity в VFS отдельно от генерируемого EntryId: dev major/minor, inode, optional mount ID и optional birth timestamp с наносекундами. Backend запрашивает BASIC_STATS | BTIME | MNT_ID в уже существующем descriptor-relative statx с NOFOLLOW/NO_AUTOMOUNT, в blocking worker. Поля принимаются только по returned stx_mask. Если STATX_TYPE отсутствует, значение остаётся Unknown (сохраняется тип из getdents, если он был известен), а не Special из нулевого mode. Ленивая политика stat не менялась: getdents-листинг не стал принудительно stat-ить все записи.

LocalIdentity — наблюдение, а не открытый handle или разрешение на операцию. inode и обычный mount ID могут переиспользоваться. Birth timestamp и mount ID могут отсутствовать. Hardlink разделяет object identity, но является отдельной записью каталога; для entry reconciliation нужен также raw name и привязка к каталогу. Восстановление выделения и scroll пока не включено: необходимо ещё связать наблюдения с model generations и обработать отсутствие metadata без ошибочного выбора другого объекта.

Проверки backend: PASS 2 unit + 4 integration. Маски тестируются отдельно на нулевом/частичном/полном результате. На реальном приватном tempdir проверены два листинга, hardlink, symlink NOFOLLOW и атомарный rename replacement под старым именем. Старый inode удерживается hardlink, поэтому тест замены не зависит от случайного переиспользования inode. Это не доказательство всех гонок или всех ФС.

Первичный контракт: https://man7.org/linux/man-pages/man2/statx.2.html (проверен 27.11.2026). Дополнительное расхождение входного ТЗ: `06-vfs.md` указывает Linux 5.17+ для STATX_MNT_ID_UNIQUE; man-pages указывает Linux 6.8. Код пока использует обычный STATX_MNT_ID; уникальный mount ID требует отдельной реализации и проверки, готовность не заявляется.

Заключительная проверка identity-среза: `cargo test --workspace --locked` PASS (13 unit/integration + 4 doc tests), `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings` PASS, `cargo build --workspace --locked` PASS, fmt check PASS. Изменения ограничены VFS/backend/тестами и документацией; пользовательские каталоги и конфигурация оболочки не менялись.

## Асинхронный stat и нормализованные метаданные (27.11.2026)

VfsBackend расширен object-safe stat, возвращающим boxed Send future. StatxLike хранит returned mask, тип, валидные части mode, nlink/uid/gid/inode/size/blocks, blksize, четыре timestamp с наносекундами, dev/rdev, mount ID, attributes и attributes_mask, LocalIdentity. Невыданные поля остаются None; blocks измеряется в 512-byte units. Существующий листинг использует тот же decoder, сохраняя ленивость stat.

LocalBackend.stat открывает родительский каталог через O_PATH|O_DIRECTORY|O_CLOEXEC, затем statx относительно его fd. O_PATH не требует read permission на родительский каталог. Сохраняются raw path bytes, root и завершающий slash. Follow::NoFollow — значение по умолчанию; Follow::Follow явно разрешает разрешение последнего symlink. StatSync::Cached использует DONT_SYNC, Refresh — FORCE_SYNC; флаги NO_AUTOMOUNT сохранены. Компоненты пути выше последнего могут быть symlink: stat API не является sandbox/openat2 mutation API и не используется как полномочие на изменение файла.

В blocking pool выполняются open/statx; future ждёт без блокировки runtime/UI thread. Global semaphore допускает до 8 stat jobs, включая queued/running. Permit принадлежит worker closure и освобождается только при её завершении или отмене до старта. Cancellation/deadline проверяются при admission, до/после syscall и перед публикацией результата. Drop отменяет дочерний context и abort-ит ожидающий worker, не отменяя parent. Уже начатый syscall не прерывается; closure не захватывает QObject и runtime владеет её lifetime. Зависшие kernel/NFS calls и порядок shutdown требуют дальнейшей fault-injection проверки.

CLI: `hics-fm-cli stat ABSOLUTE_PATH [--json] [--follow] [--refresh]` — end-to-end доступ к backend. Отсутствующие поля сериализуются как null, URI сохраняет точные байты через percent encoding. --follow/--refresh принимаются только для stat, --hidden только для list.

Добавлены backend checks на non-UTF-8 путь, обычный/битый symlink с обоими follow modes, root/trailing slash, cancel/expired deadline и управляемо занятый blocking pool. Отдельный unit test удерживает все admission permits и проверяет cancel/drop до постановки worker в pool. Синхронизация тестов основана на channels, явном poll future и удержании permits; sleep не применяется. `scripts/test-cli-metadata.py` проверяет реальный executable на приватном tempdir: JSON, raw bytes, refresh, symlink и ошибки аргументов. UI properties и восстановление selection ещё не подключены.

Уточнение масок: найдено противоречие REQ-META-036 (BASIC_STATS в листинге, BTIME/MNT_ID только lazy) и общей формулировки REQ-VFS-028 (расширенная маска). Разделены пути: metadata_at листинга запрашивает BASIC_STATS; отдельный stat_at — BASIC_STATS|BTIME|MNT_ID. Это уточнение заменяет описание расширенной маски для листинга в предыдущем identity-срезе. Decoder принимает только реально возвращённые поля, включая дополнительные поля, если ядро вернуло их само. Бенч масок и strace acceptance ещё не выполнены; оба требования не объявляются полностью закрытыми. VfsBackend дополнен bound 'static, а не только Send+Sync.

Заключительный прогон stat-среза после разделения масок: `cargo test --workspace --locked` PASS (17 unit/integration + 4 doc tests), строгий Clippy всех targets/features PASS, build PASS, `scripts/test-cli-metadata.py` PASS, fmt check PASS. GUI regression с synthetic input/selection/navigation PASS без QML warnings. Приложение не установлено; HICS checkout чистый. Полная цель остаётся незавершённой.

## Просмотр свойств в QML (27.11.2026)

Добавлен отдельный PropertiesModel (Rust/CXX-Qt) и диалог PropertiesDialog/PropertyField. Контроллер имеет независимый cancellation scope и generation, ограниченный deadline 10 секунд. Новый inspect отменяет старый запрос и очищает все старые поля до чтения. Результат публикуется только для текущего generation и неотменённого запроса. Drop и закрытие отменяют работу; QWidget/QObject не захватываются blocking worker.

Данные берутся через LocalBackend.stat, NoFollow + Refresh: имя/точный URI, тип, размер (десятичная строка без потери u64 в JS), mode в octal, UID/GID, время изменения. Для symlink явно показано, что это свойства самой ссылки. Отсутствующие значения видны как «Недоступно», busy и error представлены отдельно, текст plain и копируемый. Это read-only просмотр одного текущего объекта; групповые свойства, редактирование mode/ACL/owner/xattr, резолв имён владельца, MIME, размеры содержимого каталогов и полная i18n ещё не реализованы.

Диалог использует локальные шрифты/палитру HICS, поверхности, radius 28, spacing/padding, footer с focus ring и bounded ScrollView. Добавлена fast-effects Bézier [0.31,0.94,0.34,1,1,1] из HICS; исправлен прежний hover, использовавший default-effects curve с fast duration. Reduced motion обнуляет transitions. Полный визуальный контракт со всеми токенами/блобами ещё не закрыт.

Первый GUI properties smoke PASS: invalid URI → быстрый запрос file10 → запрос file2, проверены имя file2, размер 11 и тип File; после готовности popup сохранён и просмотрен кадр /tmp/hics-fm-properties.png; Escape закрыл диалог, фокус вернулся в список. GUI smoke с navigation/input/selection/properties совместно также PASS. В этих первых прогонах открытие было через QML функцию; проверка реальных Qt mouse/key обработчиков и narrow layout добавляется отдельно.

Проверка GUI обработчиков: properties smoke теперь открывает диалог настоящими синтетическими QMouseEvent по кнопке панели, закрывает Escape, затем повторно открывает через QKeyEvent Alt+Return и снова закрывает; focus возвращается в folderView. Прогон PASS без QML warnings. Narrow 640×480 + reduced motion + navigation/selection/input/properties PASS; кадр /tmp/hics-fm-properties-narrow.png просмотрен: footer виден, содержимое ограничено scroll viewport. Проверка wheel scroll добавлена отдельно, результат ниже. Эти проверки относятся к Qt offscreen/software, не физическому Wayland вводу или GPU.

Заключительный properties-срез: build PASS, `cargo test --workspace --locked --quiet` PASS (17 unit/integration + 4 doc tests), strict Clippy всех targets/features PASS, fmt PASS, glyph checker PASS для 9 имён. После добавления wheel-test отдельный build PASS; узкий reduced-motion smoke PASS с QWheelEvent и подтверждением contentY>0, обычный полный smoke PASS. Открытие проверяется мышью и Alt+Return, закрытие Escape и возврат focus проверены. Скриншоты offscreen не доказывают полный HICS visual/motion/a11y contract. Установка не выполнялась; HICS checkout чистый.

## Основа режимов списка и значков (27.11.2026)

Добавлен FileView (FocusScope + Loader) с настоящими ListView и GridView, cacheBuffer равным высоте viewport и reuseItems. FileDelegate общий, selection исходит из Rust isSelected, cursor отделён от набора. Меню «Вид» и Ctrl+1/Ctrl+2 переключают проекцию без нового list-запроса. Курсор сохраняется на том же индексе одной неизменённой модели; положение нового вида доводится до текущего объекта. Это не заменяет устойчивый scroll anchor при сортировке/новом поколении. Быстрые смены защищены viewGeneration, старый deferred callback не применяет старый режим.

Сетка распределяет фиксированные колонки по доступной ширине, иконка 48 px, подписи имя/type; стрелки Left/Right идут по соседям, Up/Down — по числу колонок. Модификаторы выделения, Ctrl+A, Home/End и контекст свойств общие. Enter с Ctrl/Shift/Alt/Meta не подменяется обычным open; обычный Enter/Return и keypad допускаются. Обе геометрии используют HICS font/palette/radius, без layout-движения при hover.

Обнаруженный регресс после навигации: свойства зависели от currentItem виртуального делегата и ожидали его появления (GUI timeout 6). Исправлено через rowUri/rowName в FolderModel: запрос данных идёт из Rust entries, без зависимости от создания/рециклинга delegate. Полный smoke с navigation/input/selection/views/properties после исправления PASS. Кадр сетки /tmp/hics-fm-icons.png визуально просмотрен.

Не выполнены полный Details с колонками/заголовком/сортировкой/ADR, Compact, Tree, Miller/Gallery, сохранение view state per-folder, zoom и anchor под курсором, preview/MIME/overlays, grapheme-aware гарантия сохранения расширения и всех длинных имён, полный RTL/a11y, drag rectangle, full keyboard/IME и performance budgets. Текущий пункт меню честно называется «Список», а не завершённый Details. Generic folder/file значки не считаются полным metadata/icon contract.

Добавлен HICS_FM_SMOKE_VIEWS=1: Qt key Ctrl+1 → Ctrl+2 → Ctrl+1, на каждом шаге сохранение currentIndex и selectedCount/isSelected; Right в GridView проверяет новый cursor и selection. Новые glyphs grid_view/view_list проверены в шрифте; glyph scanner теперь учитывает ternary symbol expressions.

Первый заключительный набор views PASS: обычная сетка и совместный narrow/reduced-motion properties/navigation/selection/input/views, Rust workspace tests (21), strict Clippy, fmt. При разборе пространственных границ обнаружено, что clamp(current+columns) давал горизонтальный сдвиг в последней/первой строке. Добавлены guards первой/последней строки и GUI проверки Up/Down в однострочной сетке; результат финального прогона ниже.

Финальная проверка после исправления границ: обычный views/input/selection smoke PASS, narrow reduced-motion полный smoke PASS, включая Up/Down (без сдвига в однострочной сетке), navigation и properties. QML warnings отсутствуют. Build и fmt PASS; Rust tests/Clippy ранее в этом срезе PASS, Rust-код после того прогона не менялся (добавлены QML guards и C++ GUI assertions). HICS checkout чистый, установка не выполнялась. Требования VIEW-020/030 и KBD-047 отмечены partial с оставшимися критериями, готовность всех режимов не заявляется.

## Проекция скрытых записей без повторного list (27.11.2026)

FolderModel теперь хранит полный sorted entries и отдельную visible-таблицу индексов в этот набор. Нет второго набора owned DirEntry. rowUri/rowName/openRow/range/selectAll работают в отображаемом порядке через visible. C++ cache получает только видимые строки. По умолчанию dot-files скрыты; backend по-прежнему читает все имена и не выполняет новый list при toggle. showHidden сохраняется при навигации внутри того же FolderModel.

Ctrl+H и пункт «Показывать скрытые файлы» в меню «Вид» используют один toggleHidden. Пересчёт сохраняет EntryId видимого текущего объекта и выбранных видимых записей; исчезнувшие из проекции удаляются из selection и anchor/lead. Скрытые записи не участвуют в selectAll/range. При исчезновении текущего объекта выбирается соседняя доступная позиция курсора, но не добавляется новое выделение. Queued batches проверяют актуальный showHidden в Qt callback, а не захваченное старое значение; generation/cancellation листинга остаются действующими. Canonical entries обновляются до countChanged, чтобы обработчики модели не читали ещё не добавленные записи.

Первый вариант фильтра использовал reset C++ cache; теперь он заменён диапазонами insert/remove (см. следующий срез). Построение индексов/карт пока остаётся в Qt thread; строки готовятся только для новых строк. Cursor и selection сохраняются, но явный scroll anchor не реализован. Для больших каталогов ещё нужны измерение, worker projection и проверка performance budgets. Dot-name правило не заменяет .hidden policy/remote hidden attributes, .gitignore и persistent per-folder preferences. Эти требования остаются открытыми.

Приватный GUI fixture содержит .private, при default hidden=false по-прежнему видно три записи. Базовый комбинированный GUI regression после перехода к visible-таблице PASS (input/selection/navigation/views/properties). Добавлен HICS_FM_SMOKE_HIDDEN=1 для Ctrl+H, сохранения ID/cursor после сдвига строки и удаления только скрытой записи из selection; результат ниже.

Заключительная проверка hidden-проекции: два полных GUI прогона (обычный и narrow/reduced motion) PASS, включая hidden ID/cursor/selection assertions, navigation, views и properties. `cargo test --workspace --locked --quiet` PASS (17 unit/integration + 4 doc tests), strict Clippy всех targets/features PASS, fmt PASS. Оболочка HICS не изменялась, установка не выполнялась. Большие каталоги, дифференциальный cache update, scroll anchor и persistent preferences остаются незакрытыми.


## Дифференциальное обновление hidden-проекции (27.11.2026)

ToggleHidden больше не вызывает clear_rows/beginResetModel. Rust строит removed-позиции и RowInsertion только для новых видимых записей; QString/URI старых строк не формируются повторно. C++ проверяет весь план до мутации, удаляет смежные диапазоны с конца и вставляет смежные диапазоны пакетами, с begin/endRemoveRows и begin/endInsertRows. Ранее сохранённые CachedRow (включая selection и QString) перемещаются/сохраняются. Empty patch не испускает countChanged.

При отказе patch Rust восстанавливает старые visible/row_by_id и показывает ошибку; selection/showHidden до успешного применения не меняются. Во время patch row lookups и selection mutations защищены projecting. Навигация, запрошенная из model notification во время C++ patch, записывается как pending_navigation и запускается после patch (последний запрос); отдельного fault-injection теста этого пути пока нет. Принудительный revealCurrent после toggle убран, чтобы не возвращать пользователя к старому курсору, если он прокрутил список отдельно. Именованный устойчивый ScrollAnchor и большой scroll acceptance остаются открытыми.

Расширен hidden GUI contract: modelReset должен остаться нулём, QPersistentModelIndex видимого файла остаётся валиден и меняет row 1→2→1 с прежним EntryId; invalid negative removal и смешанный valid removal+invalid insertion должны отклоняться целиком, сохраняя модель. Дополнительный private cache fixture проверяет два неоднородных плана, смежные и раздельные диапазоны, retained persistent index, invalidation удалённого persistent index (в том числе после вставки нового объекта с прежним ID), сохранение SelectedRole и пустой patch.

Это устраняет полный cache reset для hidden toggle. Пересчёт фильтра/карт всё ещё синхронный, нет обещания конкретного FPS/latency; большие каталоги, worker projection, CPU/memory budgets, новые поколения и сортировка требуют дальнейшей реализации и измерений. Patch API сейчас предназначен для сохранения порядка retained rows, не заменяет move/reorder при сортировке.

Заключительный результат diff-среза: build PASS; оба комбинированных GUI smoke (обычный и narrow/reduced motion) PASS, включая новые private cache contract assertions и отсутствие modelReset при toggle; 21 Rust unit/integration/doc test PASS; strict Clippy всех targets/features PASS; fmt PASS. Установка не выполнялась, HICS checkout чистый. REQ-UI-013 остаётся partial: обновление того же каталога через F5 всё ещё использует reset, как и незавершённые пути будущих фильтров/сортировки.

## Фоновая сортировка по имени без reset (27.11.2026)

Добавлен NameSort в core: ascending/descending natural comparison raw name bytes, независимо от directories_first. В обоих направлениях папки остаются впереди; равные ключи в UI получают tie-break по EntryId. Unicode locale collation пока не реализована. Новый core test проверяет grouping, descending numeric runs и non-UTF-8.

Canonical entries теперь Arc<Vec<DirEntry>>: во время list-публикации доступ уникален; сортировка получает неизменяемый снимок без копирования всех имён и без QObject. В blocking worker сортируются visible индексы и строятся карты/ID order. Qt callback проверяет directory generation и собственный cancellation token. Навигация и Drop отменяют сортировку; новый каталог получает новый Arc, старый worker владеет старым снимком. Cancellation проверяется до/после стандартной сортировки и перед Qt publication, но не прерывает std sort внутри сравнения.

C++ reorder_rows валидирует полную permutation, затем использует layoutAboutToBeChanged + persistentIndexList (после about signal) + changePersistentIndexList + layoutChanged с VerticalSortHint. CachedRow перемещаются в новом порядке, QString и SelectedRole сохраняются. Нет reset/нового I/O для смены направления. QML перед применением захватывает текущий EntryId как строку, после применения находит его новую строку; это сохраняет актуальный cursor, в том числе если выделение менялось во время фонового запроса.

Toolbar/меню «Сортировка» показывают направление и действие его изменения. Ctrl+Shift+L открывает меню согласно таблице конфликтов keyboard spec. В ожидании кнопка меняется на отмену, footer показывает «Сортировка…». Отмена оставляет прежний порядок; фоновые результаты отменённого запроса не публикуются. На время сортировки hidden toggle и повторный запрос сортировки недоступны; навигация, смена вида, свойства и выделение не блокируются. Совместное scheduling нескольких projection intents, debounce/очередь, performance budgets и fault injection остаются открытыми.

Исходный полный GUI sort smoke PASS: ascending→descending→ascending, Qt persistent index и current cursor меняют row 1→2→1 с прежним ID/selection, modelReset=0; hidden filter работает в descending order; сортировка непосредственно перед goHome отменяется и не меняет новый каталог. Private cache contract расширен rotation permutation, переносом persistent index и SelectedRole, отказом duplicate identity order без мутации. После первого прогона добавлена явная cancelSort и её GUI assertion; финальный результат ниже.

Это пока только сортировка по имени. Нет сортировки по Size/Date/MIME, multi-key UI, full Details header/column sorting/ADR, persistent folder preferences, locale-aware ICU, гарантии scroll anchor и измеренных бюджетов 100k. Ограничения shared blocking pool при зависшем I/O и не-прерываемой std sort требуют дальнейшего тестирования.

Финальная UI отмена: normal sort и cancel — разные кнопки в одном постоянном slot, чтобы release после завершения операции не открывал другое действие. GUI smoke использует QMouseEvent по cancelSortButton, а не прямой cancel invokable. Первый такой полный прогон остановился timeout 6; добавлен явный возврат focus в FileView после cancel и стадийная диагностика smoke timeout. Повторный полный прогон PASS в обычном и narrow/reduced-motion режиме.

Заключительные проверки сортировки: build PASS, 22 Rust unit/integration/doc tests PASS (18 + 4), strict Clippy всех targets/features PASS, fmt PASS. GUI assertions покрывают name order directions, retained ID/selection/current cursor, zero modelReset, descending+hidden, mouse cancel, cancel-on-navigation, новую загрузку, private reorder cache contract; оба режима окна PASS без QML warnings. Это Qt offscreen/software; не доказательство real Wayland, большой scroll anchor или performance budgets. .sorting включает worker и callback; отменённый std sort может некоторое время продолжать CPU работу без публикации результата.


## Подготовка FD и портальная активация (27.11.2026)

LocalBackend.prepare_open работает через общий с metadata bounded blocking request helper (8 admission slots, deadline/cancellation/abort queued work). O_PATH сначала закрепляет объект, затем fstat определяет regular/directory/special; FIFO/device/socket не открываются на чтение как обычный документ. Read/write без truncation пробуется только для regular object через /proc/self/fd; при отказе применяется read-only. Directory получает read-only FD. Reopen закреплённого дескриптора не подменяется исходным replaceable pathname. Prefix read_at ограничен 4096 bytes и не сдвигает offset. Подготовка содержит raw bytes и поддерживает symlinks; broken links/loops и ошибки доступны UI.

PreparedFile.chooser_recommended — ограниченная эвристика (exec bits, .desktop original/resolved name, shebang/ELF/MZ, Desktop Entry header в prefix), не MIME database и не trust verdict. Возможны false positives/неполное покрытие форматов. Полный MIME/trust policy, owner/group checks, прямой Run и корректный native desktop Exec/Terminal parser ещё не реализованы. Менеджер не исполняет выбранный файл и не интерпретирует его Exec; известные индикаторы требуют отдельного диалога и явного выбора приложения. Внешнее приложение и portal service остаются своей доверенной границей; нельзя обещать, что любой выбранный пользователем handler никогда не исполняет код.

FileActivation (Rust/CXX-Qt + thin PortalClient QObject) готовит target асинхронно, проверяет собственный generation/cancellation и открывает обычный файл через org.freedesktop.portal.OpenURI.OpenFile с FD. Default directory activation остаётся внутри FM; «Открыть с» для directory передаёт read-only directory FD порталу, не подменяется внутренней навигацией. URI и Exec не вставляются в shell. Qt дублирует descriptor до освобождения Rust File. Writable option соответствует фактическому режиму открытия FD. Для ask=true сначала асинхронно проверяется version>=3; при неподдерживаемом выборе нет тихого default launch.

PortalClient подписывается на predicted UUID handle до вызова, поддерживает actual handle fallback, Response 0/1/other, method errors, owner change, 10-second method timeout и 120-second interaction timeout. Отмена/деструктор Close не ждут ответа и не auto-start stopped service. Каждый signal receiver привязан к serial и проверяется как текущий; старые ответы не завершают новый запрос. FD payload во время version query хранится у клиента и освобождается при cancel/fail, не остаётся в старой lambda до таймаута. Success response означает завершение portal interaction, не доказательство готового/focused application window; toast «файл открыт» не рисуется.

QML: Enter/double click и меню Open/Open With, progress/cancel/error states, themed RiskDialog с explicit chooser, Escape/outside cancel и возвратом focus. Auto-repeat Enter не создаёт повторных активаций. Modal guards отключают navigation/адресные shortcuts и боковые кнопки за Properties/Risk. При смене каталога activation отменяется. C++ build mode теперь явно c++23, добавлена Qt DBus dependency.

Первичные контракты проверены: [OpenFile/ask](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.OpenURI.html), [Request lifecycle](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.Request.html), [window identifiers](https://flatpak.github.io/xdg-desktop-portal/docs/window-identifiers.html), [upstream implementation](https://github.com/flatpak/xdg-desktop-portal/blob/main/desktop-portal/open-uri.c). parent_window пока пустой (допустимый fallback); нет xdg_foreign export и activation_token. Real app focus/Wayland и sandbox launch не проверены. Native mime-apps/Open With/hics-launch fallback при отсутствии портала остаётся обязательной незавершённой частью; при отсутствии портала текущий путь показывает ошибку.

Проверки backend: 3 новых integration tests — pinned raw-byte filename после atomic replacement, known risk/link indicators, read-only directory handle, special Unix socket/broken link refusal, cancelled/expired context. Не проведён полный FIFO/device/FUSE/NFS fault injection; cleanup File/QDBus FD пока использует обычный RAII и не доказывает отсутствие kernel/network close stalls.

scripts/test-portal.sh запускает настоящий private dbus-daemon с config без servicedirs (нет автостарта host services) и отдельный mock process. Проверены FD payload после закрытия caller FD, ранний Response до method reply, cancellation и late Response, legacy actual handle, old API version refusal, method error, destructor Close, missing service. Реальные приложения тест не запускает. Это проверка транспортного client contract, не настоящий desktop backend/app chooser.

GUI activation smoke использует недоступную приватную bus address: проверяет Enter обычного файла → visible missing-portal error, подавление repeat, risk dialog cancel/confirm mouse, explicit Open With и folder Open With (не внутренняя навигация), normal folder activation/back и совместную регрессию остальных сценариев. Первый общий прогон выявил устаревшее ожидание теста: после activation folder/back forward history существует. Проверка исправлена с сохранением реальной истории, продуктовая история не сбрасывалась. GUI-файл file10 содержит shebang fixture, формат/размер остальных проверок сохранён. Кадры risk dialog в /tmp/hics-fm-activation*.risk.png просмотрены при 1100×760 и 640×480.


### Заключительная проверка портальной активации

27.11.2026 повторно проверено текущее дерево: оба комбинированных GUI smoke (обычный и 640×480/reduced motion) PASS со всеми восемью флагами, включая folder Open With и normal folder activation/back. `cargo test --workspace --locked --quiet`: 21 unit/integration + 4 doc tests PASS; strict Clippy all-targets/all-features PASS; fmt PASS. `scripts/test-portal.sh` PASS на приватной шине без host service activation. REQ-INT-006 отмечен partial с отдельными доказательствами и ограничениями в реестре. Реальные sandbox/Wayland app launch/focus, родительский window identifier, activation token и native fallback не проверены/не завершены. Установка и изменение default handler не выполнялись.

## Адаптивная панель действий (27.11.2026)

Вместо одной сжимающей адресное поле строки header использует две группы без пересоздания кнопок: navigation/address и actions. При ширине окна меньше 900 logical px группы располагаются в две строки, иначе в одну. Минимальная ширина адресного поля 140 logical px; все прежние mouse actions и keyboard shortcuts сохранены. Цвета, интервалы, радиусы и motion кнопок используют прежний Theme/ToolbarButton. Это исправление текущей раскладки, не доказательство полного соответствия HICS или поддержки крупного текста/RTL.

SmokeProbe после готовности кадра проверяет ширину адресного поля, отсутствие пересечения групп, containment видимых непосредственных дочерних элементов в окне и вторую строку в narrow mode. Build PASS; оба комбинированных GUI regression (1100×760 и 640×480/reduced motion, восемь flags) PASS. Отдельный базовый narrow frame без модального окна получен и просмотрен: /tmp/hics-fm-toolbar-narrow-base.png. Проверка при произвольном пользовательском масштабе шрифта, live resizing через порог, RTL, нескольких мониторах и аппаратном Wayland остаётся открытой. Оболочка HICS не изменялась; установка не выполнялась.


## Контекстное меню файлов (27.11.2026)

FileView теперь содержит одно меню, вызываемое ПКМ по делегату, клавишей Menu и Shift+F10. ПКМ на выбранном элементе сохраняет группу; на другом выбирает только целевой объект. Keyboard invocation сохраняет существующее выделение и позиционируется у текущего делегата. Команды Open/Open With/Properties разрешены только для одного объекта; групповые варианты ещё не реализованы и отключены. Select All/Clear Selection работают для группы. Target хранится как EntryId-строка, row разрешается при действии; location/count changes закрывают меню. В меню нет ещё не реализованных файловых операций.

Используются Theme palette/font/radius и штатные Qt Quick Controls keyboard/popup semantics. Полная ActionSpec-модель, поиск по меню, фоновые действия, расширения, групповые свойства/открытие и согласованные с оболочкой popup-анимации остаются открытыми. Это частичное покрытие REQ-SEL-928/929; все виды и панели ещё не реализованы.

Проверка текущего среза: build PASS; оба полных GUI regression PASS при 1100×760 и 640×480/reduced motion. В существующий INPUT/SELECTION probe включены assertions ПКМ на выбранном объекте (группа сохранена), ПКМ вне группы (новое одиночное выделение), Menu и Shift+F10, Escape dismissal без потери выделения. Отдельные тесты context-triggered properties/open действий, outside dismissal, grid-specific menu placement, реальный Wayland и полная keyboard menu navigation ещё нужны. REQ-SEL-928 и 929 отмечены partial с этими ограничениями. Установка не выполнялась.

## Копирование текстовых путей и имён (27.11.2026)

Контекстное меню предлагает «Скопировать путь» и «Скопировать имя» для одного/нескольких выделенных объектов. FileView обрабатывает Ctrl+Shift+C и Ctrl+Alt+C без перехвата ввода адресного поля. Источник — текущая выбранная проекция, строки идут в порядке отображения, разделитель newline. Доступ к диску и shell отсутствует. Это text/plain команды; они не заменяют файловый Copy/Cut с text/uri-list и GNOME/KDE clipboard interoperability.

C++ projection shim снимает immutable QString snapshot выбранных URI; percent decoding и объединение происходят в QtConcurrent worker. Только GUI completion записывает QClipboard. Pending request ограничен одним, conservative input/output budget 4 МиБ UTF-16; превышение отображается в UI, старый буфер не очищается. Worker не захватывает QObject; уничтожение модели не оставляет callback к владельцу. Снятие snapshot всё ещё сканирует строки в UI thread — измерение больших моделей и перенос выборки в canonical selection path остаются открытыми. Нет замера latency и реального Wayland clipboard ownership/persistence.

Для валидного UTF-8 локальный путь декодируется в обычный текст. Непредставимый путь остаётся полным percent-encoded file URI; непредставимое имя — encoded basename. Это явный fallback текстового представления, а не обещание byte-exact shell pathname. Имена с newline сохраняют newline; неоднозначность plain-text списка, rich/raw MIME transport и визуальная маркировка fallback требуют дальнейшей проработки.

Проверки: build PASS; комбинированные GUI smoke при обычной ширине и narrow/reduced motion PASS. INPUT probe теперь ожидает завершения asynchronous clipboard request через clipboardChanged, отправляет обе keyboard combinations и сверяет QClipboard text для трёх выделенных объектов (абсолютные пути / folder, file2.txt, file10.txt). Проверка работает в offscreen Qt clipboard, не в clipboard хоста. Невалидный UTF-8 fallback, превышение лимита, owner destruction during job и вставка в внешнее Wayland приложение пока отдельно не проверены; статус полного clipboard контракта остаётся незавершённым.


## Сортировка по размеру и времени изменения (27.11.2026)

Core EntrySort/SortField/SortEntry сравнивает Name, Size и Modified без I/O и Qt. Папки идут первыми независимо от направления; неизвестные значения идут последними в обоих направлениях, равные ключи разрешаются ascending EntryId. DirEntry.modified теперь Timestamp, локальный listing сохраняет statx nanoseconds. Один comparator используется для первичной сортировки, hidden projection и фоновой перестановки. NameSort сохранён как существующий публичный domain helper.

FolderModel.sortBy(field, descending) переиспользует cancellable generation-protected worker и C++ reorder_rows с persistent indexes. Для Size/Modified отсутствующие метаданные загружаются через LocalBackend.stat(NoFollow, Cached) вне GUI thread; единый срок запроса 30 секунд, explicit cancellation прерывает дальнейшие запросы. Переключение поля публикуется только после успешного reorder. Метаданные обновляются в canonical Arc snapshot с прежними EntryId. Новый listing при metadata sort запрашивает stat_all. Меню сортировки выбирает поле и направление, tooltip показывает оба значения.

Ограничения: enrichment пока последовательный (общий blocking pool ограничен существующим семафором), не io_uring/statx batch; первая ошибка stat прерывает смену сортировки с видимой причиной. Кэш обновляется при reload, live watcher/TTL пока нет. Directory grouping ещё нельзя переключить, нет locale/MIME/multikey и per-folder persistence. Нет замера 100k и ScrollAnchor; освобождение/копирование больших моделей и UI map cost требуют профилирования. Проверка текущих путей не закрывает полный sorting spec.

Оба полных GUI smoke (normal и narrow/reduced motion) PASS: Size ascending/descending, Modified ascending/descending, возврат к Name; сохранение выбранного file2, cursor и QPersistentModelIndex. Fixture modified times находятся в одной секунде и отличаются на 100 нс, поэтому секундный comparator не проходит эту проверку. Core test проверяет unknown-last в обоих направлениях, equal-key EntryId, directories-first, negative Unix seconds, nanoseconds и u64::MAX. Rust/Clippy результат фиксируется после завершения текущего прогона.

Заключительный результат metadata-sort среза: workspace tests PASS (22 unit/integration + 4 doc tests), strict Clippy all-targets/all-features PASS, fmt PASS; оба комбинированных GUI smoke PASS. Requirements registry updated as partial; установка не выполнялась.


## Ограниченный параллелизм метаданных (27.11.2026)

VFS stat_batch — portable fallback scheduler, не io_uring/statx_batch syscall. До 1024 URI в вызове, concurrency передаётся NonZeroUsize и ограничен 64; сортировка использует восемь in-flight и последовательные bounded chunks. Новый запрос запускается после любого завершившегося, без ожидания самого первого медленного объекта. Вектор результатов сохраняет порядок input URI. Shared local blocking semaphore по-прежнему ограничивает одновременно выполняющиеся filesystem helpers восемью.

Каждый batch получает собственный child cancellation scope и drop guard; ошибка/уничтожение future отменяет только его потомков, не parent. JoinSet прекращает дочерние async requests; уже выполняющийся kernel syscall не прерывается силой. Supervisor также соблюдает общий cancellation/deadline, даже если backend не проверяет OpContext. Сортировка по-прежнему публикует проекцию только после успешного полного enrichment, частичных метаданных в GUI не публикует.

Четыре VFS теста используют gated fake backend и start/drop events, без sleep-синхронизации: bounded admission, completion-driven replacement и ordered output; fail/drop sibling cleanup без допуска хвоста; external cancellation/real deadline для uncooperative backend; invalid limits/expired/pre-cancelled scope без backend calls. Timer в deadline test является самим проверяемым сроком запроса. Не проверены все syscall stalls/NFS/FUSE, конфигурируемые лимиты, kernel batching, io_uring и full shutdown stress; полное REQ-ASY-022 остаётся partial.

Заключительная проверка batch-среза: build PASS; workspace tests 30 PASS (26 unit/integration + 4 doc tests); новые VFS tests повторно PASS после приведения error handling тестов к strict lint policy; расширенный real local metadata test PASS (raw-byte filename и NoFollow symlink policy через batch); strict Clippy всех targets/features PASS, fmt PASS. Оба полных GUI smoke normal/narrow-reduced-motion PASS, включая metadata sorting, clipboard, context menu, properties и navigation. Лимит/очерёдность подтверждены fake-backend наблюдениями, ускорение не измерялось. Установка и изменение оболочки не выполнялись.


## Переключатель «Папки сначала» (27.11.2026)

EntrySort.directories_first по умолчанию true. При false папки и прочие объекты сравниваются обычным выбранным primary key; при true directory partition не зависит от ascending/descending. Политика общая для initial collect, worker sort и hidden projection. FolderModel.setFoldersFirst переиспользует cancellable sort request и ID permutation; внутренний mixDirectories по умолчанию false, публикуется только при successful reorder. QML menu показывает обратный checked state для «Папки сначала». Также successful sort очищает старое folder.error от прежнего неудачного запроса.

Core test проверяет Name/Size/Modified в обоих направлениях и default true. Оба полных GUI smoke PASS: default checked state, вызов QML MenuItem.triggered, смешанный name order, descending, обратное включение, сохранение QPersistentModelIndex/selection/cursor, hidden toggle в mixed order, возврат к default ordering. Это invocation menu action signal, не physical mouse click по открытому меню.

Выбор действует для текущего model lifetime и передаётся новым listing requests, но не сохраняется на диск/per-folder; отдельный reload/navigation acceptance отсутствует. Не реализованные виды/панели, real Wayland menu input, scroll anchor и полная sorting acceptance остаются открытыми. REQ-VIEW-081 отмечен partial с точной областью текущих доказательств.

Заключительный результат directories-first среза: build PASS; workspace tests 31 PASS (27 unit/integration + 4 doc tests); strict Clippy all-targets/all-features PASS; fmt PASS. Оба комбинированных GUI regression PASS. Оболочка HICS чистая, установка не выполнялась.

## Масштаб вида (27.11.2026)

Theme содержит пять уровней из 12-views §9: iconSizes 16/24/32/48/64 и rowHeights 22/26/32/40/48; default M (index 2). Это заменяет прежние фиксированные iconSize=48 и list delegate height=44. FileView хранит общий zoomLevel, List/Grid делегаты обновляют размеры через bindings без замены модели. setZoom ограничивает уровень, сохраняет current EntryId и после forceLayout возвращает его в visible range; queued restore отменяется новым zoom/count/location generation. Это не полный first-visible ScrollAnchor и не pointer-anchored zoom.

В меню «Вид» добавлены increase/decrease/default, Ctrl+=/Plus/Minus/0 и keypad variants поддерживаются в focused view; Ctrl+колесо накапливает partial angle steps и имеет pixelDelta fallback. Обычное колесо не масштабирует. За пределами view focus работают оконные Shortcut, отключённые при view focus и в modal Properties/Risk. Общие changeZoom/resetZoom предотвращают отдельные источники состояния. Краткий индикатор 1200 ms использует Theme palette/font/radius, без искусственной задержки обработки ввода.

Первый GUI прогон обнаружил double increment от одновременных Shortcut и Keys; второй — Shift+Plus special case. Обработчики теперь взаимоисключающие по фокусу: view нормализует Ctrl+Plus в том числе Shift/Keypad; window Shortcut действует вне него. Для понимания маршрутизации проверены [Qt Shortcut](https://doc.qt.io/qt-6/qml-qtquick-shortcut.html), [Keys](https://doc.qt.io/qt-6/qml-qtquick-keys.html) и [Qt 6.12.0 shortcut map](https://github.com/qt/qtbase/blob/v6.12.0/src/gui/kernel/qshortcutmap.cpp). Оконный Shift+Plus на всех native layouts не проверен.

Persistence per-folder/global view-properties, pointer/first-visible scroll anchor, крупные каталоги, live font/DPR changes, реальный touchpad/native keymap/Wayland, остальные виды и полноценная AT-SPI live announcement остаются открытыми. PixelDelta fallback пока не имеет отдельного touchpad acceptance. Новый INPUT probe вычисляет mouse row positions из rowHeight, а не старого hardcoded 44 px. VIEWS probe проверяет default/reset, normal/keypad/Shift variants, address focus, fractional angle wheel, unmodified wheel, menu action signal, limits и retained persistent selection identity; итог после текущей сборки ниже.

Заключительная GUI проверка zoom-среза: build PASS; базовый INPUT/SELECTION/VIEWS probe PASS, оба полных GUI regression (1100×760 и 640×480/reduced motion) PASS. Проверены один шаг на нажатие после устранения double handling, address-focused reset, Shift+Plus/Keypad Plus/Keypad 0, границы пяти уровней, накопление 60+60 angle delta, отсутствие zoom на wheel без Ctrl, menu action signal и сохранение persistent selected identity. Base grid/indicator frame /tmp/hics-fm-zoom-base.png просмотрен. Physical mouse click по menu, timer expiry, keypad Subtract и native Wayland/touchpad acceptance не заявляются проверенными. Реестр REQ-VIEW-910/912/913 и KBD-048 обновлён как partial. Установка не выполнялась.

Strict Clippy all-targets/all-features PASS; fmt и JSON parse checks PASS. Rust-логика в этом срезе не менялась, повторный workspace unit-test прогон не выполнялся; основное подтверждение — новые реальные QML/C++ GUI assertions. Оболочка HICS не изменялась, установка не выполнялась.


## Ядро ранжирования type-ahead (27.11.2026)

Core MatchText/MatchKind/MatchRank/type_ahead_rank/type_ahead_find реализуют четыре стратегии 09-search §5.2: Prefix, WordPrefix после space/dash/underscore/period, Substring, ordered Subsequence. Strategy tier всегда приоритетнее score; base scores 100/80/60/40, case-preserving match даёт +5, fuzzy вычитает число пропущенных Unicode scalar values до/между совпадениями. Хвост имени после последнего найденного символа не штрафуется. Glob/Regex syntax не интерпретируется.

При равном rank выбирается первый объект в циклическом display traversal после cursor; reverse поддерживает previous-match, include_current предназначен для Backspace без смены позиции. Пустой запрос/список/no match возвращают None, input rows не изменяются. Алгоритм не обращается к Qt, диску или runtime, не заменяет raw names и не меняет selection.

MatchText принимает уже NFC-normalized case-preserving и full-case-folded ключи. Это контракт адаптера, не реализованная Unicode-нормализация: примеры Straße/strasse и ЁЖ/ёж в unit tests передают готовые ключи. Новый core module не добавляет зависимостей и сохраняет требование std/thiserror-only. В приложении type-ahead пока не подключён: ещё нужны Unicode adapter, ограниченный async controller/generation/cancellation, prefix buffer/1000 ms reset, status feedback, IME preedit и GUI acceptance. Нет измерения 100k; whole-slice helper не является сам по себе cancellable scheduler. REQ-KBD-063 только partial.

Четыре новых core tests покрывают tiers/case bonus/literal metacharacters/word boundaries, prepared Unicode keys, fuzzy gap penalty с Unicode characters, cyclic ties/reverse/include-current, no-match/empty/invalid cursor и ranking overriding proximity. Core 14 unit + 4 doc tests PASS; strict workspace Clippy PASS. Workspace regression результат после текущего запуска ниже. Это foundation, а не пользовательская готовность type-ahead.

Заключительный результат type-ahead core: workspace tests 35 PASS (31 unit/integration + 4 doc tests), strict Clippy all-targets/all-features PASS, fmt/JSON checks PASS. GUI не изменялся и для ещё не подключённого алгоритма GUI acceptance не заявляется. Оболочка HICS чистая, установка не выполнялась.


## Unicode-адаптер поисковых ключей (27.11.2026)

Проверка установленного Qt 6.12.0 показала, что QString::toCaseFolded оставляет Straße как straße, лигатуру ﬃ и dotted İ без полного расширения. Поэтому вместо неподтверждённого предположения добавлен ICU C API adapter: NFC → u_strFoldCase(U_FOLD_CASE_DEFAULT) → NFC. NFKC не применяется: fullwidth/circled characters не схлопываются в ASCII. Это поисковые ключи, не замена raw EntryName/URI и не локализованная сортировка.

Public hics-fm-qt::search_text::prepare возвращает owned SearchText с original/folded и as_match_text для core matcher. Нет QObject, filesystem I/O или требования запущенного Qt event loop. Массовая подготовка должна выполняться в worker; UI-интеграция пока отсутствует. Rust core не получает новых зависимостей. Сборка Qt crate добавляет system ICU ≥70 через pkg-config, pinned build helper pkg-config 0.3.32; Cargo.lock обновлён только для этого помощника. CMake также проверяет ICU uc, README обновлён. Проверенная установленная версия ICU 78.3; минимальная версия не испытана отдельной матрицей.

Input ограничен 16 KiB UTF-8, ICU output stage ограничен 64 Ki UTF-16 units. Preflight проверяет размер, затем выделяется bounded buffer; ошибка ICU/переполнение не заменяются lowercasing или усечением, а передаются через CXX Result. Нормализация использует immutable NFC instance штатного ICU, оба search strings принадлежат Rust.

Три adapter tests PASS без QCoreApplication: фактическое расширение ß/ﬃ и обработка Σςσ/İ/ЁЖ с передачей ключей в core matcher; NFD й + NFC uppercase query, canonical ring composition и сохранение non-NFKC characters; пустой input, literal control/NUL preservation и 16 KiB boundary/refusal. Это проверки преобразования и core matching, не GUI type-ahead acceptance или полная Unicode conformance. [ICU case mappings](https://unicode-org.github.io/icu/userguide/transforms/casemappings.html), [ICU NFC API](https://unicode-org.github.io/icu-docs/apidoc/released/icu4c/unorm2_8h.html). Controller/IME/status timer и cache invalidation остаются следующими незавершёнными частями.

Заключительная проверка Unicode-adapter среза: CMake configure PASS (ICU 78.3), app build --locked PASS; workspace tests 38 PASS (34 unit/integration + 4 doc tests), strict Clippy all-targets/all-features PASS, fmt/JSON checks PASS. Оба полных GUI regression normal/narrow-reduced-motion PASS после подключения ICU и обычного CXX bridge: это проверка сохранения текущих сценариев, не ещё отсутствующего UI type-ahead. HICS checkout чистый, установка не выполнялась.


## Подключение фонового type-ahead к FileView (27.11.2026)

FolderModel контролирует одну in-flight задачу и один latest pending request. Новый запрос отменяет активный; старое завершение всё равно освобождает admission и запускает последний pending. Worker получает immutable Arc entries и visible snapshot, проверяет общий 30-second OpContext на каждом кандидате, готовит ICU keys и ранжирует через core. Core cyclic iterator переиспользуется для find и streaming worker. Callback принимает результат только при совпадении cancellation/serial/directory generation; после Match property notification проверка повторяется перед found signal, поскольку подписчик может отменить/заменить запрос. Owner Drop отменяет token; worker не захватывает QObject. UI snapshot/map costs и global scheduling budgets ещё требуют измерений.

FileView использует native TextInput как IME endpoint, opacity=0 с пустым containment mask (pointer input не принимает), Accessible.ignored=true. Command keys forwarded to view; clipboard/undo shortcuts не обрабатываются внутренним input как редактирование текста. Preedit виден в статусе, но поиск во время composition приостановлен; commit запускает lookup. Prefix limit 1024 UTF-16 units, 1000 ms single-shot reset; Backspace редактирует стандартный TextInput, Escape очищает prefix без потери selection, повторный Escape очищает selection. Cursor reveal не меняет selected group и не фильтрует список. Навигация/сортировка/hidden/focus loss, ручной cursor move и clicks отменяют старый поиск; found result отменяет устаревший zoom reveal.

Текущие next/previous — F3/Shift+F3. В 14-keyboard §9.2 n/N заданы как next/previous, что конфликтует с буквами имени; пользователю отправлен конкретный вопрос, ответа на момент записи нет. Эти строки спецификации не объявляются выполненными и не удалены из scope. Unicode cache, 100k performance, native IBus/Fcitx/Wayland и AT-SPI/Orca остаются открытыми. В текущем worker ключи создаются для каждого запроса, поэтому нельзя обещать бюджет latency или успех холодного 100k поиска до reset timer.

GUI probe TYPEAHEAD проверил обычный набор, F3, Backspace/include-current, no-match без cursor move, latest-only rapid edits, сохранение selection и row count, QInputMethodEvent preedit (поиск не стартует)/commit, actual timer expiry без sleep и address-field isolation. Status frames normal/narrow получены и просмотрены: /tmp/hics-fm-typeahead-verified-*.png.typeahead.png. Это synthetic Qt/offscreen IME injection, не native input-method acceptance. Дополнительные reentrant subscriber cancellation и Grid-specific assertions добавлены и ожидают финального прогона.

Во время combined regression выявлен потерянный первый partial wheel event на narrow view. По трассировке remainder оставался 0 вместо 0.5; [Qt delivery source](https://github.com/qt/qtdeclarative/blob/v6.12.0/src/quick/util/qquickdeliveryagent.cpp) показывает child item handling до ancestor handlers. View mode/zoom теперь forceLayout до готовности, Ctrl-wheel handler размещён непосредственно на ListView/GridView перед их Flickable handling, алгоритм общий. Probe перемещает pointer с monotonic timestamps и временно уменьшает view до 64 px, утверждая contentHeight > viewport height; проверяет первый remainder 0.5. Этот более строгий scrollable-grid сценарий уже PASS в normal/narrow combined runs. Не выдаётся за естественное воспроизведение hardware wheel бага.

Primary UI contracts: [Qt TextInput](https://doc.qt.io/qt-6/qml-qtquick-textinput.html), [Keys forwarding](https://doc.qt.io/qt-6/qml-qtquick-keys.html#forwardTo-attached-prop), [Item containment mask](https://doc.qt.io/qt-6/qml-qtquick-item.html#containmentMask-prop). Реальный accessibility/IME UX и popup animation full fidelity ещё не подтверждены.

Дополнительные acceptance assertions прошли в combined normal/narrow: Grid lookup после переключения режима; отмена внутри подписчика Match property (сохранённый cursor не сдвигается старым found signal); Down/Return во время synthetic IME preedit не навигируют/не активируют; Return при no-match не запускает прежний file target. Перед активацией проверяется готовность активного type-ahead result, pending/no-match/error не открывают старую строку. Подписчик отмены — специально инъецированная проверка reentrancy, не естественное воспроизведение пользовательского бага. Финальные кадры и прогоны: /tmp/hics-fm-typeahead-enter-*.png (+ .typeahead.png).

Заключительный результат UI type-ahead среза: workspace Rust tests 40 PASS (36 unit/integration + 4 doc tests); app build PASS; strict Clippy all-targets/all-features PASS; fmt/JSON checks PASS. Оба финальных combined GUI regression (normal и 640×480/reduced motion) PASS со всеми девятью flags, включая reentrant cancellation, list/grid lookup, IME navigation/activation guards, no-match Enter guard и scrollable-grid zoom. Кадры активного поиска просмотрены. Prefix n/N ambiguity остаётся открытым вопросом; реальная native IME/Orca и большие каталоги не объявлены принятыми. Установка не выполнялась, HICS checkout чистый.


## Клавиатурное выделение и инверсия (27.11.2026)

Core Selection.invert строит дополнение строго внутри visible IDs, удаляет stale вне проекции и сохраняет видимые anchor/lead, в том числе невыделенные. Anchor bootstrap выделен в anchor_if_absent: keyboard range/toggle устанавливает отсутствующий anchor от текущего cursor; mouse Shift-click fallback не меняется. FolderModel.anchorRange/invertSelection переиспользуют canonical selection и cached selection-role delta. В publish_selection selectedCount вычисляется после C++ dataChanged по текущему Rust state: reentrant subscriber может изменить selection повторно, старый snapshot больше не перезаписывает счётчик.

FileView: Ctrl+Space toggle текущего (можно снять последний), Shift+Space anchored range, Ctrl+Shift+Space clear, Ctrl+Shift+A invert; автоповтор toggle/all/invert подавлен. Ctrl+arrow меняет только cursor, Shift+arrow при пустом selection сначала устанавливает anchor от старого cursor. Во время IME preedit существующий guard оставляет клавиши нативному input. Печатный Space не назначен выделению: quick preview остаётся отдельным незавершённым требованием. Инверсия доступна в toolbar selection menu и file context menu, status теперь «Выделено: N из M» из одного model state.

В 13-interaction есть конфликт: §3.7/14-keyboard registry задают Ctrl+Shift+Space как clear, а отдельный пример диапазона в 13-interaction:442 — как range-to-end. Текущий код следует основной карте clear; противоречие не считается исчезнувшим. Shift+End остаётся диапазоном до конца. Полная keyboard command-map acceptance и preview не объявляются завершёнными.

Два новых core tests: visible-only involution, stale pruning, anchor retention и keyboard empty range versus mouse no-anchor fallback. GUI INPUT assertions проверяют Ctrl-space, autorepeat, Ctrl-down, Shift-space, clear, Shift-down from empty selection, visible-only inversion и MenuItem.triggered route, toggle-last-off. Специальный synchronous dataChanged subscriber вызывает clearSelection: роли и selectedCount должны одновременно стать пустыми. Это fault injection reentrancy, не естественное воспроизведение бага пользователя. TYPEAHEAD preedit probe теперь проверяет также Ctrl+Space не меняет файловое выделение. Оба combined GUI normal/narrow-reduced-motion PASS; normal/native hardware IME, отдельный grid-modifier сценарий, большие наборы и все остальные виды остаются открытыми.

Заключительный результат selection-keyboard среза: build PASS; workspace tests 42 PASS (38 unit/integration + 4 doc tests); strict Clippy all-targets/all-features PASS; fmt/JSON checks PASS. Оба полных GUI regression со всеми девятью flags PASS. Отдельный normal status frame /tmp/hics-fm-selection-status.png получен и просмотрен для «Выделено: 0 из 3». Установка не выполнялась; полное ТЗ остаётся незавершённым.


## Страничная навигация и Backspace (27.11.2026)

FileView.pageStep вычисляет число полных строк из фактической высоты viewport (не менее одной), умноженное на columns для Icons. PageDown/PageUp используют общий moveCursor, сохраняют клавиатурную модель Range при Shift и зажимают курсор в видимой модели. Ctrl+PageUp/PageDown не обрабатываются как paging: они зарезервированы под вкладки, которые ещё не реализованы.

Unmodified Backspace при пустом type-ahead вызывает существующий FolderModel.goUp. Непустой prefix остаётся обычным TextInput редактированием; preedit guard отдаёт событие IME; address field не является дочерним view input и редактирует текст. Auto-repeat при пустом prefix потребляется без повторной parent navigation, чтобы удержание удаления не поднимало пользователя по нескольким каталогам после опустошения буфера.

Проверка полного 13-interaction §3.2 показала, что решение по REQ-SEL-009 уже явно задано: последний Ctrl-click снимает выделение. Поведение не менялось; добавлены настоящие synthetic press/release assertions в List и Grid, включая восстановление через Ctrl+Space. Это не hardware pointer/Wayland acceptance.

INPUT probe временно сжимает list viewport до 64 logical px, проверяет page step=1, Shift-page range и Ctrl-page без selection mutation. Grid probe проверяет paging в scrollable viewport, диапазон и физический Qt event target для Ctrl-click. NAV probe дополнительно входит в пустой child, проверяет no-op на auto-repeat и обычный Backspace → parent; в адресном поле End/Backspace должен редактировать текст, сохраняя location. Первый combined запуск выявил fixture interference: resize page-test оставлял child viewport неготовым для следующего pointer test. Paging fixture перенесён после mouse/context-menu assertions, не меняя ожидаемого результата; это исправление driver sequencing, не естественное воспроизведение продуктового бага.

Build и оба полных combined GUI normal/narrow-reduced-motion PASS. Большие каталоги/variable-height rows, remaining view modes, native IME/keyboard layouts, root/remote parent semantics и полная command-map acceptance остаются открытыми. Rust-код в этом срезе не менялся; workspace unit tests повторно не запускались, функциональная проверка — QML/C++ GUI probes.

Заключительный результат paging/backspace среза: app build PASS; оба combined GUI со всеми девятью flags PASS; strict Clippy all-targets/all-features PASS; fmt/JSON checks PASS. Реестр и README обновлены. Установка не выполнялась; HICS checkout не изменялся.

## Навигация фокуса и отмена адреса (27.11.2026)

F6/Shift+F6 циклически обходят существующие view/address, пропуская disabled/hidden области. Places/filter ещё отсутствуют. Ctrl+L выделяет полный путь. Escape восстанавливает binding адреса к location и фокус вида; видимая при изменённом тексте кнопка отмены обеспечивает тот же сценарий мышью. Принятый openDirectory запрос возвращает bool и переносит фокус в вид; неверный формат сохраняет поле для исправления. bool означает принятие запроса, не успешное завершение дискового чтения.

F6 отключён при известных меню, модальных диалогах и composition. Native TextInput вида включён в Tab chain; проверен участок Home → Up → Address и обратный переход, disabled buttons не получают фокус. Полный Tab порядок/RTL, нативный IME и весь набор будущих областей пока не проверены.

FOCUS probe проверяет цикл/обратный цикл, disabled skip, вход из toolbar, Ctrl+L, Escape, реальный synthetic mouse press/release отмены после готового кадра, неверный формат и переход в child через Enter с последующим возвратом parent. Сохранение фокуса модального Properties проверяется после готового кадра. NAV probe учитывает реальную историю, созданную focus-сценарием, вместо предположения об отсутствии истории. Все десять combined GUI probes PASS в normal и narrow/reduced-motion; address-edit кадры просмотрены в обоих размерах. Это offscreen/software synthetic acceptance, не проверка физического Wayland ввода.

Заключительная проверка среза фокуса: app build PASS; workspace 38 unit/integration + 4 doc tests PASS; strict Clippy all-targets/all-features PASS; fmt и JSON PASS. HICS checkout чистый. Установка, смена defaults и интеграция зависимости не выполнялись.

## Полная базовая палитра HICS (27.11.2026)

Источник: /home/paperos/hyprstack-shell/shell/assets/feature_data/default-palette.json; SHA-256 9aeab2d3f7e859f8a71ca0260fd0da83d105f4089b04f211547618f03818afb1. Взяты все 74 роли, включая fixed, success, key colours и terminal. C++ fallback snapshot и QML Theme содержат исходные значения без переименования ролей; доступны canonical и m-prefixed properties. primaryContainer исправлен на фактический builtin 6f334a. Это snapshot, не runtime импорт внутренних модулей оболочки.

Reader принимает полную схему атомарно, некорректный HEX известной присутствующей роли заменяет соответствующим builtin с диагностикой. Missing role отклоняет всю новую карту: неполная тема не смешивается с предыдущей. Неизвестные поля игнорируются. Debounce приведён к нормативным 150ms. Проверка palette расширена до 74 ролей, unknown role/version, malformed JSON, partial schema и invalid-role fallback.

Ограничения: отсутствует mode/light fallback через QStyleHints, сохранение metadata/version, high contrast и вычисленные прозрачные слои. При исчезновении файла после успешного чтения сохраняется последняя валидная карта, что ещё не соответствует требованию встроенной палитры для недоступного файла. Preview оболочки не передаётся наружу: приложение использует только сохранённый scheme.json. Полное соответствие визуалу и анимациям этим изменением не объявляется.

Визуальная QA первого варианта выявила чёрный текст: прямые canonical свойства onBackground/onSurface с binding не получали ожидаемый цвет в текущем QML runtime. Простая сверка Rust/C++ palette этого не замечала. Добавлена обязательная runtime проверка всех 74 пар canonical/m-prefixed значений через QQmlExpression в обычный GUI smoke, с ожидаемыми builtin значениями private fixture. Canonical свойства переведены на QML aliases к readonly m-prefixed ролям вместо независимых on*-bindings. Финальное подтверждение ниже относится к исправленной редакции.

Финальная редакция palette slice: app build PASS; оба combined GUI normal/narrow-reduced-motion со всеми десятью probes PASS, включая runtime assertions всех 74 canonical и m-prefixed цветов. Narrow address-edit кадр повторно просмотрен: текст и значки восстановлены. Standalone palette test PASS; Clippy all-targets/all-features PASS; fmt/JSON PASS. Rust unit suite в этом срезе не повторялась: Rust logic не изменялась. При регенерации aliases промежуточный проход ошибочно затронул m-prefixed объявления; ошибка исправлена до финальной сборки, дополнительно выполнена статическая сверка всех 74 alias targets с источником. HICS checkout не изменён, установка не выполнялась.

## Возврат builtin после исчезновения палитры (27.11.2026)

readPalette теперь возвращает всю встроенную 74-role карту, если QFile.open завершается ошибкой, включая отсутствие scheme.json. Это заменяет прежнее удержание последней внешней темы при удалении файла; malformed/oversized JSON и неполная схема по-прежнему сохраняют последнюю валидную карту. Решение применяется одной атомарной coloursChanged публикацией через существующий асинхронный reader.

Standalone palette test дополнен удалением файла, повторным созданием, удалением всего hics directory и восстановлением. Второй запуск --missing начинается без hics directory, проверяет начальную builtin карту и обнаружение создания каталога/файла. Оба процесса PASS; ожидание положительных результатов идёт по сигналам, bounded observation таймеры используются только для отсутствия обновлений на malformed/partial input и общего watchdog. PermissionDenied отдельно не инъецирован; поведение следует общему file.open failure branch, native multi-monitor/Wayland визуальная приёмка не заменяется этой проверкой.

Проверки deletion slice: app build PASS, два standalone palette сценария PASS, actual QML smoke с проверкой всех 74 пар ролей PASS, fmt/JSON PASS. HICS git status чистый. Rust unit/Clippy повторно не запускались: изменена одна ветка C++ reader и расширен standalone C++ regression test. Установка не выполнялась.

## Основа namespace mutations: mkdir (27.11.2026)

VfsBackend получил mkdir(uri, mode, context) с default Unsupported; LocalBackend реализует один mkdirat относительно открытого O_PATH|O_DIRECTORY|O_CLOEXEC parent FD. Leaf проверяется EntryName и передаётся без Unicode-нормализации, включая не-UTF-8. Root/пустой leaf/dot/dot-dot и special permission bits отклоняются. Существующие файлы, каталоги и symlinks не заменяются; missing parents не создаются. Успешный mkdir подчиняется process umask. Parent path при открытии разрешается обычной Linux семантикой; привязка к ожидаемой directory identity UI snapshot ещё не реализована.

Для mutation добавлен отдельный режим bounded blocking executor на тех же восьми slots. Cancellation/deadline проверяются перед admission/worker и непосредственно перед mkdirat. После выполнения mutation возвращается реальный syscall result без post-check отмены, который мог бы скрыть уже созданный объект. После spawn ожидание не прерывает in-flight syscall таймером/токеном. Drop abort отменяет queued blocking job, но не откатывает уже исполняющийся syscall. Это фундамент VFS, не OperationEngine: persistent journal, crash recovery, undo, fsync policy и UI создания/inline rename ещё отсутствуют. Создание папки в приложении пока не объявляется доступным.

Regression tests: реальные raw-byte names, permissions, existing directory/file/symlink сохранны, missing parent, reserved leaf, invalid mode, pre-cancel/expired deadline. Два executor tests проверяют cancelled admission без выполнения операции и cancellation после commit boundary без подмены success. Вначале новый test делил глобальный pool с metadata admission test и нарушал его изоляцию; mutation test переведён на собственный semaphore через internal helper, production pool остался общим. Первичный strict Clippy выявил expect в новых тестах; они заменены на Result propagation, исключения lint не вводились.

Итог mkdir foundation: workspace 42 unit/integration + 4 doc tests PASS; strict Clippy all-targets/all-features PASS; fmt/JSON PASS. UI не менялся и GUI acceptance создания папки не запускался: действие ещё не подключено. HICS checkout чистый; установка не выполнялась.

## Создание папки в QML (27.11.2026)

FolderModel.createDirectory принимает только отдельное EntryName, фиксирует parent URI и выполняет bounded LocalBackend.mkdir асинхронно. Отдельные creatingDirectory/creationError не подменяют busy листинга. Generation/serial и QObject-safe Qt queue защищают callback; Drop отменяет pre-commit работу. Конфликты и отсутствие прав объясняются отдельно. При успехе текущий parent перечитывается; pending raw name выбирается после завершения соответствующего listing generation, затем directoryCreated(row) перемещает cursor/reveal. Если parent уже сменился, callback не перечитывает новый каталог. Создание dot-name включает showHidden, чтобы новый объект можно было увидеть/выделить.

NewFolderEditor — inline draft в области вида, выше текущего viewport. Имя «Новая папка» выделяется сразу. Создание выполняется после подтверждения, Escape/кнопка отмены до submit не меняют ФС. При busy поле/подтверждение/отмена отключены; после ошибки черновик остаётся и фокус возвращается в поле. Toolbar/context menu/Ctrl+Shift+N/F7 запускают один редактор. Header и window shortcuts во время редактирования не уводят пользователя; после закрытия восстанавливается native type-ahead endpoint. Корневые Keys и pointer handlers не забирают ввод редактора.

Это частичная реализация REQ-SEL-035: редактор пока отдельная draft-строка, не виртуализированный файловый delegate; новый каталог не создаётся под временным именем до редактирования и последующий rename ещё не реализован. OperationEngine/persistent journal/undo/crash recovery, parent identity snapshot и подтверждение identity после внешней подмены созданного leaf остаются открытыми. Полное выполнение UI/mutation/security спецификации не объявляется. Линейный lookup созданного raw-name при завершении листинга ещё не измерен на 100k.

MKDIR GUI probe использует private fixture, проверяет keyboard start/default selected text, Escape без изменения диска, toolbar pointer path, invalid name, Existing conflict, successful Enter, реальный созданный каталог и selected/cursor/reveal, затем удаляет только созданный пустой каталог для восстановления fixture. Кадры draft и созданного выделенного объекта сохраняются отдельно. Вариант MKDIR_HIDDEN использует F7 и проверяет обнаружение новой dot-folder вместе с showHidden. Обычный первый проход normal/narrow combined PASS; окончательные проверки расширенного варианта указаны ниже.

Окончательные GUI результаты create UI slice: normal combined со всеми 11 flags PASS; narrow/reduced-motion combined со всеми 11 flags и MKDIR_HIDDEN PASS. Этот вариант включает F7, toolbar synthetic pointer press/release, QInputMethodEvent preedit с Return без запуска mutation, недопустимое имя, conflict и корректное создание hidden folder. Момент draft-capture перенесён на следующий готовый кадр после установки фокуса: screenshot теперь показывает реальное выделение имени. Просмотрены /tmp/hics-mkdir-final-narrow.png.new-folder-edit.png и .new-folder.png: ширина/контраст/символы/выделение корректны. Цвет выделения текста new-folder и address явно привязан к primaryContainer/onPrimaryContainer вместо системного синего. Type-ahead endpoint отключён и исключён из Tab chain на время inline draft. Native IBus/Fcitx/Wayland/RTL и полный focus-loop acceptance не проводились.

Финальные engineering checks create UI slice: app build PASS; workspace 42 unit/integration + 4 doc tests PASS; strict Clippy all-targets/all-features PASS; fmt/JSON PASS. Все 11 combined GUI probes normal и narrow/reduced-motion+hidden-create PASS. HICS checkout чистый. Установка, смена default FM и зависимость оболочки не выполнялись.

## Atomic no-clobber rename в VFS (27.11.2026)

VfsBackend.rename(from, to, RenameFlags::NoReplace, context) и LocalBackend реализуют renameat2(RENAME_NOREPLACE), без check-then-rename и без небезопасного fallback на rename(2). Неизвестная policy и ENOSYS/EOPNOTSUPP дают Unsupported; остальные errno сохраняются. При missing source error URI относится к source. Source symlink переименовывается как ссылка; target symlink, в том числе dangling, считается занятым объектом. Replacement/Exchange пока не доступны.

Общий namespace helper выполняет raw-byte single-leaf validation и открывает parent O_PATH|O_DIRECTORY|O_CLOEXEC. mkdir использует тот же helper без изменения его семантики. При совпадении raw parent paths rename открывает один parent FD и использует его с обеих сторон, что исключает повторное разрешение этого же pathname между source/target open. Для разных родителей открываются отдельные FD. Parent symlinks разрешаются обычной Linux семантикой. Ожидаемая source identity из UI snapshot, запрет внешней подмены leaf, fallback cross-FS move, capabilities/FS matrix и crash journal/undo ещё отсутствуют; этот срез не объявляет полного TOCTOU решения или готового пользовательского F2.

Mutation работает на существующем bounded executor: отмена/дедлайн до первого I/O и непосредственно перед syscall, реальный результат после commit. Новые integration tests на реальной временной ФС проверяют raw-byte имена, inode/content preservation, directory subtree и dangling source symlink, все виды existing destination (file/dir/dangling symlink/hardlink/self), два конкурентных source с одним destination, invalid leaves в обоих аргументах, pre-cancel/deadline/missing source и перемещение между разными parent directories одной ФС. Конкурентный тест проверяет фактический исход двух запросов, не заявляет перебор всех возможных interleavings.

Заключительная проверка rename foundation: workspace 47 unit/integration + 4 doc tests PASS (51 total); strict Clippy all-targets/all-features PASS; app build PASS; actual QML MKDIR regression после общего namespace refactor PASS; fmt/JSON PASS. Rename UI не подключён и не объявляется проверенным. HICS checkout чистый, установка не выполнялась.

## Подключение одиночного rename к QML (27.11.2026)

FolderModel.prepareRename фиксирует parent/source URI и исходный raw EntryName единственного выбранного объекта, независимо от cursor. renameEntry использует этот snapshot, а не номер текущей строки; смена parent отклоняет применение. Неизменённое display-имя завершает редактирование без filesystem job; исходные non-UTF-8 bytes не заменяются lossy display-строкой. Внешняя подмена source leaf на другой inode ещё не проверяется, полный TOCTOU контракт не реализован.

Создание и rename используют общий start_namespace_change, serial/cancellation и post-listing selection/reveal. Legacy internal QML names creatingDirectory/creationError/directoryCreated пока обслуживают обе операции; это не объявлено стабильным внешним API. child_uri переиспользуется для строк модели и mutations, не конструируется из display path. Валидация блокирует более 255 UTF-8 bytes и сообщает bytes/Unicode scalar count; grapheme-safe clipping/paste normalisation пока отсутствует.

Вход: F2 (ровно один selected), toolbar pointer, context menu. Общий inline draft editor получил renameMode: для файла выделяет basename без последнего расширения; dotfile без второй точки и имя без расширения — целиком; directory — целиком. Escape не меняет диск; no-op не запускает syscall; ошибка остаётся в поле. Механизм выбора basename одинаков при входе и возврате фокуса после ошибки. Настройка select-basename, slow second click, Tab/Shift+Tab commit-and-next, commit-on-focus-loss, inline file delegate placement и batch rename ещё не реализованы. ENOENT пока остаётся inline error с предложением отменить/обновить, вместо полного нормативного exit/reconciliation. Undo/journal/crash recovery отсутствуют.

Standalone RENAME GUI probe PASS: запрет multi-selection F2, basename selection и archive.tar.gz/.bashrc/README/a. cases, Escape/содержимое сохранно, toolbar synthetic pointer, IME preedit+Return без mutation, byte-too-long rejection, conflict с сохранением обоих файлов, native key replacement basename с сохранением .txt, реальный rename/reveal, восстановление через тот же Rust API и unchanged no-op. Frames .rename-edit.png и .rename-success.png сохраняются. Это offscreen/software synthetic acceptance; native Wayland/IBus/Fcitx/Orca/RTL не проверены.

Первый combined прогон завершился на selection fixture check: rename cleanup оставлял выбранным корректно восстановленный файл. После assert результата rename/no-op driver явно очищает selection, восстанавливая начальное состояние следующего probe; продуктовую post-rename selection не ослабляли. Финальные combined результаты приведены ниже.

Final RENAME combined GUI normal и narrow/reduced-motion+hidden-mkdir: все 12 probes PASS. Просмотрены normal draft/success и финальный narrow draft: basename выделен отдельно от .txt, HICS selection colours сохранены, строки и кнопки помещаются. Документальные статусы остаются partial; обязательные Tab/focus-loss/paste/FS-specific/native acceptance не заменены этими probes.

Итог rename UI slice: app build PASS; workspace 47 unit/integration + 4 doc tests PASS; strict Clippy all-targets/all-features PASS; fmt/JSON PASS; все 12 combined GUI probes normal/narrow-reduced-motion PASS. HICS checkout не изменён; установка/default FM/зависимость оболочки не менялись.

## hics-fm-ops: JSONL journal foundation (27.11.2026)

Добавлен workspace crate hics-fm-ops: typed version-one JSONL события, ULID OpId, Pending/Committed/Aborted replay, append-only writer с sync на operation boundaries, hard limits, lock/permissions/no-follow checks, torn-tail fail-closed и poisoned writer после write/sync failure. Подробности и первичные ссылки — docs/implementation/JOURNAL.md. Новых SQLite/Qt зависимостей нет; ulid закреплён 1.2.1 без default features, getrandom 0.3.4 переиспользован, serde pin 1.0.219 теперь отражён в lock.

Семь focused tests PASS: 2 error-injection unit tests и 5 integration scenarios, включая все byte prefixes оборванного commit. Восстановление не удаляет ничего; отсутствие cleanup не объявляется выполненным recovery. Код ещё не подключён к model.createDirectory/renameEntry: текущие пользовательские mutations по-прежнему без journal/undo. Scheduler/async facade, XDG path creation, identities, recovery UI, segment rotation и retention по 30 дням остаются открытыми.

Дополнительные проверки foundation: parent sync выполняется и при reopen, чтобы повтор после сбоя создания не обходил durability boundary; размер входных строк ограничивается до Uri parsing/JSON allocation, oversized reason отклоняется без записи. Повторный full workspace run: 54 unit/integration + 4 doc tests PASS (58 total). App build и оба combined GUI normal/narrow-reduced-motion со всеми 12 probes PASS после lock update.

Заключительные проверки journal foundation: strict Clippy workspace/all-targets/all-features PASS; fmt/JSON PASS; 58 workspace tests PASS; app build и оба 12-probe GUI regression PASS. HICS checkout чистый. Library journal не подключён к пользовательским mutations; установка и default handlers не изменялись.

## Журнал подключён к mkdir/rename приложения (27.11.2026)

OperationEngine выполняет два имеющихся namespace intents через VFS, записывая Begin до syscall и Step/Commit после observation. Per-operation reservations защищают terminal capacity от конкурирующих appends. Queue bound — 64 outstanding/4 running; per-parent URI locks упорядочены без двухкаталожного deadlock, Weak registry очищается. Пока нет полной priority/fairness/capability scheduler модели; aliases не объединяются по inode.

В Begin/Step добавлены backward-readable optional observed identities (dev/ino/birth). Error после успешного syscall или неопределённый EIO оставляет Pending и блокирует новые changes, а не сообщает false cancellation/abort. Post-commit observation использует отдельный контекст. Owned task дописывает журнал после Drop caller; нормальный Qt exit вызывает bounded drain. SIGTERM/session/power-loss SLA не объявляется выполненной.

Qt process lazily открывает общий engine на state/hics-fm/undo.jsonl, parent/private file checks сохраняются. FolderModel больше не вызывает namespace backend напрямую. Ошибки pre-journal объясняют, что изменение не запускалось; uncertain outcome — что файлы могли измениться и нужен reconciliation. Recovery UI и Undo отсутствуют: pending/corrupt журнал блокирует изменения, а не очищается автоматически.

Focused Ops tests: 2 fault-injection unit + 6 engine + 6 journal tests PASS. Новые проверки: reservation защищён от другого writer; 4 real committed/gated jobs и 60 queued futures дают Busy; queued Drop ничего не создаёт; cancellation после commit не скрывает результат; observed/source/target записаны; EIO после actual mkdir остаётся Pending, не ложным Abort.

GUI script теперь читает реальный journal после выхода процесса: mkdir conflict+success дают 5 events, rename conflict+apply+restore — 8; invalid/preedit/unchanged не дают записей. Source/target identity и отсутствие Pending проверяются отдельно. Pending и corrupt fixture процессы PASS с побайтно сохранёнными журналами и отсутствием must-not-exist. Error frame просмотрен. Дополнительно Enter autorepeat в общем editor не отправляет повторные mutations; rename probe инъецирует autorepeat перед настоящим commit.

Итог engine wiring: app build PASS; workspace 61 unit/integration + 4 doc tests PASS (65 total); strict Clippy all-targets/all-features PASS; fmt/JSON PASS. Normal и narrow/reduced-motion combined со всеми 12 probes PASS, включая проверку реально сохранённого журнала; pending/corrupt GUI fixtures PASS с неизменными исходными байтами. HICS checkout чистый. Undo/recovery UI/rotation/полный scheduler не объявляются выполненными. Установка/default handlers/зависимость оболочки не менялись.


## Recovery inspection и явное Reviewed (27.11.2026)

Добавлены bounded snapshot API и CLI `journal ABSOLUTE_PATH [--json] [--ack-reviewed ULID]`. Readonly inspection не создаёт отсутствующий журнал, не меняет байты и работает при owner mode 0400. Явное подтверждение одной unresolved операции добавляет синхронизированный op.reviewed, сохраняя исходную историю. Reviewed не означает успех, не создаёт Undo и не трогает указанные пользовательские объекты. Corrupt/torn log не ремонтируется. Async engine review делит admission limits с mutations, ждёт running jobs и снимает pause только после последней unresolved операции.

Проверено: 73 workspace tests (69 unit/integration + 4 doc), build, strict Clippy all-targets/all-features PASS. Combined 12-probe GUI normal с реальным CLI ack → restart → actual mutations и narrow/reduced-motion PASS. Pending/corrupt GUI fixtures PASS: исходные journal bytes сохранены, mutation не запущена. Графический recovery dialog, автоматическое reconciliation, Undo/Redo, ротация/retention и полный scheduler остаются открытыми. Установка, default handlers и зависимость HICS не менялись.


## Графический manual review и решение по n/N (27.11.2026)

Добавлены RecoveryModel (CXX-Qt/Rust, async runtime) и RecoveryDialog. Кнопка «Журнал операций» показывает незавершённые записи с ID, временем, видом, URI и числом шагов; отдельно объясняет неопределённость результата. Первое нажатие выбирает подтверждение, второе записывает Reviewed для конкретного ID. Просмотр отсутствующего журнала не создаёт файл/каталоги. Corrupt/torn данные остаются неизменными, ошибка показана в диалоге. Для открытого engine используется его serialized API; для ещё не открытого — existing journal с проверками и lock. Закрытие/Drop UI не бросает начатую durable запись. Это ручное ознакомление, не проверка inode/содержимого, rollback, startup orphan cleanup или Undo.

Диалог использует Theme palette, font, surfaces, radii и reduced-motion-aware fade; закрывается Escape/кликом снаружи, возвращает фокус. Навигационные shortcuts окна исключены при его открытии. Визуально просмотрены normal и 640×480 кадры; длинные URI переносятся, список прокручивается. Подробные observed identities доступны в CLI, а не в этом начальном UI. Полная native accessibility/Wayland/IME и hardware input приёмка остаётся открытой.

Пользователь явно утвердил n/N как обычные буквы, F3/Shift+F3 как переход между совпадениями. Обновлены все соответствующие таблицы 14-keyboard.md, README и remaining в реестре; альтернативные Ctrl+G/Ctrl+Shift+G из ТЗ пока отдельно не реализованы. Прежняя запись о pending clarification в истории этим решением заменена.

Проверки Rust: 74 workspace tests (70 unit/integration + 4 doc), strict Clippy PASS. Новый тест подтверждает отказ open при torn tail, наличие offset в readonly report и неизменность байтов; дополнительная защита query не возвращает пустой успех для torn tail. Combined normal/narrow-reduced-motion GUI по 12 probes с QML review и последующими actual mutations PASS; кадры просмотрены. Pending fixture PASS. Corrupt fixture в параллельном запуске один раз превысил 20 секунд и был завершён subprocess timeout; отдельный повтор PASS. Это ограничение smoke evidence, а не доказанный пользовательский сбой/исправленная гонка приложения. Итоговый прогон событий мыши/клавиатуры записывается ниже после проверки.


Финальный input probe: actual QQuickWindow synthetic mouse press/release по review button, Space press/release для durable confirmation и Escape для закрытия PASS в normal и narrow/reduced-motion. Исходный prefix журнала сохранён, uncertain target не создан, subsequent real mkdir/rename записаны в журнал. Проверены реальные QML delegates, не прямой вызов clicked. Build PASS; fmt/JSON/Python syntax PASS; HICS checkout чистый. Установка/ассоциации/зависимость оболочки не менялись. Полная спецификация остаётся незавершённой.


## Local regular-file copy primitive (27.11.2026)

Добавлен VFS copy_file и локальная реализация с O_TMPFILE + atomic no-clobber linkat. Это разрешённая в §5.3 альтернатива именованному temp + rename. Источник закрепляется O_PATH без открытия FIFO/device/symlink contents; procfs reopening сохраняет inode. Target parent закреплён FD. До publication финального имени нет; cleanup — закрытие собственного безымянного inode, без unlink по пользовательским путям. Cancellation после publication не превращает успех в false cancel; post-publication directory fsync failure имеет отдельный Published error.

Реализованы FICLONE → copy_file_range → sendfile → positioned 256 KiB buffer fallback; sparse SEEK_DATA/HOLE + ftruncate; explicit rwx/atime/mtime preservation; strict inode+directory sync. Capability errors выбирают следующий путь; настоящий I/O failure не маскируется. Snapshot source size/mtime/ctime и EOF проверяется до публикации; это не гарантия consistent snapshot произвольно меняющегося файла. Known pseudo-files отвергаются. Data copy mode и все options выбираются явно; private_data не является user default cp-a. Preserve xattrs/ACL, special mode bits и FS без O_TMPFILE дают явный Unsupported. Полное описание/источники: docs/implementation/COPY.md.

13 новых tests: 7 deterministic unit + 6 actual async integrations. Проверены multichunk data, non-UTF-8 paths, mode/nanosecond timestamps/strict sync path, sparse 128 MiB/all-hole blocks, empty private result, no-clobber existing regular/dangling symlink, source replacement/change, target symlink race, target parent replacement, concurrent publishers (ровно один полный победитель), cancel before/after publication, sendfile/buffer paths и short read. Нет измеренного cancellation ≤1s, ENOSPC/EIO/fsync fault injection, native power-loss или всех FS. 87 workspace tests PASS; build и strict Clippy all-targets/all-features PASS. Combined GUI 12 probes normal + narrow/reduced-motion с реальным manual review/mkdir/rename journal regression PASS; UI copy этим не объявляется готовым.

Копирование пока не подключено к OperationEngine/journal/ULID, clipboard или QML. Рекурсия, symlink policies, xattr/ACL/owner/hardlinks, batch/capability cache, named-temp fallback, progress/conflict/resume/Undo и performance/release gates остаются обязательными. Полный scope цели не изменён, затронутые требования помечены partial. HICS/установка/default handlers не менялись.


## Journaled regular-file copy и проверка идентичности (27.11.2026)

`Mutation::CopyFile` подключён к OperationEngine: общие 64 admission/4 running slots, ordered per-parent locks, reservation до backend, durable Begin(kind copy/source/target/source observation/CopyPolicy), StepDone, durable Commit с actual logical bytes. Existing mkdir/rename records читаются без нового optional copy field; copy records требуют source и полный текущий CopyPolicy. Replay не принимает policy/kind mismatch. Runtime receipt отдаёт CopyReceipt, copy policy видна в recovery JSON.

Закрыта конкретная связка гонок: source identity из preflight становится expected_source precondition, проверяемой statx(AT_EMPTY_PATH) на уже закреплённом source FD. Caller-provided precondition сначала сверяется с новым preflight. CopyReceipt содержит actual output FD identity; post-stat target сверяется с ней по identity/type/size. Copy не использует rename-инвариант «source == target», а отвергает общий dev/ino (независимость copy от hardlink). Подмена target на одноразмерный файл не становится ложным Commit. Все наблюдения по-прежнему не являются универсальной авторизацией cleanup/Undo.

Published durability error всегда оставляет Uncertain/Pending, включая EINVAL, который до commit мог бы означать определённый отказ. SourceChanged остаётся определённым Abort без publication. Owned job доводит журнал после Drop caller. Нет автоматического удаления неизвестных результатов. Графический review распознаёт kind copy и сохраняет действующее оформление/ввод HICS.

8 новых tests: actual data copy с source/target разными inode и точными bytes/policy; conflict Abort с сохранностью цели; source replacement после durable begin; target replacement того же размера; post-publication synthetic EINVAL uncertainty/restart block; caller Drop после publication с durable terminal; cancel/precondition/capacity до mutation; journal policy validation; некорректный backend hardlink отвергается как copy. Некоторые проверки объединены в один test. Fault injection не является hardware reproduction или power-loss acceptance.

Итог: 95 workspace tests (91 unit/integration + 4 doc) PASS; build и strict Clippy all-targets/all-features PASS. Combined GUI со всеми 12 probes normal и narrow/reduced-motion PASS, fixture содержит незавершённый copy Begin и проходит actual pointer/Space/Escape manual review → реальные mkdir/rename; это не UI выполнения копирования. Pending/corrupt отдельные GUI fixtures PASS без изменения bytes и target. Copy review кадр просмотрен при 640×480. fmt/JSON/Python syntax PASS; HICS checkout чистый. Установка/default handlers/зависимость оболочки не менялись.

Clipboard/QML copy/paste, пользовательский progress/conflict flow, полный metadata default, рекурсия, named-temp fallback, batch/capability matrix, priority/byte credits, resume/Undo, journal rotation/retention и native FS/shutdown/performance/release acceptance остаются открытыми. Цель и требования не сужались; соответствующие записи реестра остаются partial.


## Requested xattrs и POSIX access ACL при copy (27.11.2026)

Добавлен descriptor-only copy_metadata Snapshot до создания output: binary/raw-name xattr чтение через flistxattr/fgetxattr и opaque access ACL через libacl. До publication применяются fchmod → ACL API → прочие xattrs → futimens → optional strict sync. Source ctime/mtime/size повторно сверяются после metadata apply. System POSIX ACL attrs не копируются как raw bytes; другие неизвестные namespace требуют dedicated API. Значения не выводятся в журнал. Requested metadata ошибки сохраняют исходник и не публикуют incomplete output. ENOTSUP даёт Unsupported; исчезнувший/неустойчивый source attribute — SourceChanged.

CopyFileOptions/CopyPolicy разделяют preserve_xattrs и preserve_acl. Preserve_acl требует preserve_mode (противоречивый запрос — InvalidInput до I/O). ACL_get_fd/valid/set_fd/free используются с единственным RAII owner в blocking worker; собственного бинарного ACL codec нет. Named entries/MASK не нормализуются. Минимальная source ACL заменяет extended ACL, унаследованную из destination parent. Старые copy policies без preserve_acl читаются с false; автоматического resume прежнего намерения нет. Редактор ACL из 08-metadata по-прежнему не реализован; нормативная формулировка encode в REQ-META-055 не объявляется выполненной, для copy применено прямо указанное в §5.3 07-file-operations и принципах 08-metadata ACL API.

Пределы: 64 KiB list/value, до 4 MiB values total и 2048 entries, bounded 3 retries; cancellation проверяется отдельно, не заворачивается в ложный generic I/O error. Raw xattr names с не-UTF-8 байтами, empty/binary values сохраняются. Только видимые caller namespaces: user/security/trusted; скрытые атрибуты могут отсутствовать во flistxattr по правилам ядра. Нативная libacl >=2.3 обнаруживается через pkg-config build script, проверена 2.4.0; ldd app подтверждает libacl.so.1. Использован существующий pkg-config pin, новая Rust ACL library/собственный parser не добавлены; Cargo.lock обновлён на build dependency.

7 новых tests: 4 actual VFS metadata integrations (raw/binary/empty values, named ACL/restrictive mask, inherited ACL replacement, independent options), budget/cancel unit, xattr-change-after-snapshot rejection unit и journal ACL flag + legacy policy compatibility integration. Все 102 workspace tests (98 unit/integration + 4 doc) PASS; strict Clippy all-targets/all-features, fmt и build PASS. Combined GUI 12 probes normal + narrow/reduced-motion с copy-review legacy fixture и actual mkdir/rename PASS; это не UI выполнения copy. HICS checkout чистый, установка/ассоциации не менялись.

REQ-OPS-024 остаётся partial. Пока strict metadata refusal вместо предписанной warning/degradation policy для FS без xattr/ACL и denied security attrs. Отдельная CAPS/SELinux семантика, owner/special bits/hardlinks, directory/default ACL replication, полный cp-a user default, редактор ACL и FS matrix открыты. Copy/paste UI, рекурсия, named-temp fallback, progress/conflict/resume/Undo и оставшаяся спецификация продолжают требоваться.


## Durable metadata warnings, CLI и графический журнал (27.11.2026)

CopyFileOptions/CopyPolicy дополнены явным allow_metadata_warnings (default false, включая прежние records). Только non-ACL xattr ENOTSUP и permission denial для точных security.selinux/security.capability могут стать nonfatal warning. Data transfer, ACL, source changes, limits, ordinary attribute denials, EIO/ENOSPC/EINVAL и cancellation не попадают в этот путь. ACL failure остаётся строгим из-за риска оставить inherited named access. Native setter errors проверены через deterministic injection, не через настоящую FS без xattr/SELinux policy.

Три fixed warning flags дедуплицируются в Snapshot → CopyReceipt → optional MetadataWarnings в Commit. Нет events/строк на каждый failed xattr. Existing terminal reservation включает fixed-size warnings. Replay требует explicit copy policy allow_metadata_warnings + preserve_xattrs и nonempty warning object. Misbehaving backend не может оформить metadata loss как обычный strict успех: после фактической копии получается Uncertain, terminal не принимается. Старые commits без warnings и policies без allow flag читаются без изменения исходного intent.

RecoveryReport теперь даёт coherent pending + committed warnings snapshot; healthy engine также показывает completed warnings, но не выдаёт live jobs за recovery work. Warning entries содержат op/source/target/completed/logical bytes/flags, newest commit first, без filesystem inspection или attribute values. Committed-with-warning не становится Pending и не требует Reviewed. CLI journal --json возвращает warnings; readonly inspection сохраняет bytes. Qt RecoveryModel передаёт отдельные pending/warnings списки асинхронно. В существующем HICS-themed диалоге добавлены русские карточки «Скопировано с предупреждениями»; ошибочная инструкция о подтверждении завершённой копии не показывается. Live copy progress/notifications ещё отсутствуют.

5 новых tests: 2 native metadata policy fault-injection tests (dedup/continuation + strict/fatal/ordinary denial/cancel refusal), 2 engine tests (real copy + controlled warning receipt durable/reopen/report и strict-intent refusal), actual CLI warning-read subprocess. 107 workspace tests (103 unit/integration + 4 doc) PASS. Strict Clippy all-targets/all-features, build, fmt/JSON/Python syntax PASS.

Combined GUI warnings fixture + все 12 probes normal и narrow/reduced-motion PASS, история и data bytes fixture сохранены, после просмотра реальные mkdir/rename разрешены. Narrow probe проверяет actual wheel scroll (contentYChanged) и Escape; оба warning кадра просмотрены. Pending-copy manual review regression PASS; pending/corrupt mutation-refusal fixtures PASS с неизменными исходными bytes. UI fixture seeded, она не является native reproduction denied capabilities или настоящей copy/paste UI. При разработке тест сперва проверял старый loading frame/scroll до сигнала; ожидание исправлено на событие готовности нового кадра/фактический contentYChanged. Первоначальный fixture успешного шага также исправлен: он содержит реальную identity тестового файла.

Открыто: пользовательское copy/paste и full metadata default, отдельная CAPS/SELinux semantics, ACL degradation/security matrix, owner/special bits/hardlinks, recursion, named-temp fallback, batch/byte-credit/priority scheduler, progress/conflict/resume/Undo, автоматический recovery, rotation/retention и large-history/native hardware acceptance. JSON projection истории ограничена segment limits, но UI latency на больших историях не принята. HICS checkout чистый; установка/default handlers/зависимость оболочки не менялись. Цель остаётся полной спецификацией.


## File clipboard export и bounded pure codec (27.11.2026)

Ctrl+C/Qt StandardKey.Copy (включая Ctrl+Insert), кнопка панели и контекстное меню публикуют выделенные local URI в text/uri-list, GNOME copied-files, KDE cutselection и text/plain. Raw bytes сохраняются percent-encoding; GNOME payload без лишней последней строки. Pure parser проверяет priority, согласованность markers/URI sets и local lexical safety; он не читает clipboard/FS и не разрешает операции. GUI предлагает только Copy. Подробные ограничения и первичные источники: implementation/FILE_CLIPBOARD.md.

Форматирование вынесено с GUI thread. Общий generation ticket защищает от поздних результатов между моделями и после QClipboard::dataChanged. На модель одно active и одно latest pending задание: повторное копирование берёт новое выделение, ожидающее намерение заменяется. Limits 10 000 entries и 4 MiB combined MIME, отказ без частичной публикации. Native text Copy в адресе/draft сохраняется; Ctrl+Shift+C/Ctrl+Alt+C используют общий guard.

Четыре новых pure codec tests; 111 workspace tests (107 unit/integration + 4 doc) PASS. Build, strict Clippy all-targets/all-features и fmt PASS. Actual QML clipboard probe проверяет precise MIME bytes/order, Ctrl+C/Ctrl+Insert, toolbar mouse, latest pending snapshot, external invalidation active+pending, competing model writers, 10 001-entry refusal, native address/draft text Copy. Raw/non-UTF-8/newline fixture из 5 entries PASS. Combined 13 probes narrow/reduced-motion + warnings history PASS. Все clipboard probes выполняются в private offscreen session с собственными данными; это не native Nautilus/Dolphin/Thunar interoperability или hardware latency acceptance.

Открыто: incoming asynchronous clipboard transport, Paste/Cut/Move, DnD, internal JSON, delayed rendering, process-level clipboard completion/persistence, portal FDs, recursive copy, conflict/progress/Undo и остальная спецификация. Реестр содержит только partial evidence. HICS shell, установка, default handlers не менялись. Решение пользователя n/N literal + F3/Shift+F3 navigation сохраняется.


## Async Wayland clipboard read API и FD lifetime (27.11.2026)

Добавлен WaylandClipboardReader context API перед подключением Paste: дополнительный read-only data_device через публичный native interface Qt на его соединении/default queue. Имеются registry/seat/offer lifetime, selection/focus/dataChanged cancellation, bounded supported MIME names и wrapper count; data-control, PRIMARY, set_selection и foreign QMimeData::data() не используются. Собственное устройство не посылает DnD accept/actions/finish, чтобы не переопределять решения Qt. Native connection/seat/hotplug/foreign interoperability пока требуют отдельной сквозной приёмки.

До четырёх CLOEXEC pipes передаются ClipboardPipeReader worker. Drain начинается до receive requests, чтобы не зависеть от синхронного собственного Qt sender; nonblocking read + poll, общий 4 MiB ceiling и абсолютный 5-second input deadline. Pure Rust decoder получает borrowed slices без payload clone. Busy включает callback; cancellation проверяется после EOF, а поздняя доставка отбрасывается и при изменении состояния из busyChanged. Разрушение QObject отменяет задачу без ожидания на UI thread; worker владеет только FD/value/shared cancellation token. Request token и удерживаемый exact offer resource защищают read() от удаления/повторного запуска в обработчиках сигналов и переиспользования адреса offer. Ошибка не превращается в файловую операцию.

Diagnostic smoke расширен настоящими Unix pipe сценариями: large data, Copy/Cut formats, text fallback, preferred malformed/conflicting data, exact 4 MiB и total overflow, empty, timeout с event-loop heartbeat, cancellation before/after EOF и из terminal busyChanged, reentrant restart, busy refusal/FD ownership, owner deletion before EOF. Первый отказ теста был в проверке FD по номеру: Qt успевал переиспользовать закрытый descriptor. Проверка теперь сравнивает identity канала через fstat. Это pipe transport → CXX → Rust codec, не воспроизведение compositor/backend race и не приёмка Wayland/Nautilus/Dolphin.

Включён stderr logging диагностического offscreen процесса. Выявлен и устранён Qt warning при открытии draft editor: activeFocusOnTab у скрытого type-ahead input постоянен; уже существующий enabled=false исключает его из Tab во время редактирования. Внешний вид и токены HICS сохраняются. Новая build dependency wayland-client >=1.20 выявляется pkg-config, README обновлён.

Открыто: пользовательская Paste-команда и её target/generation cancellation, native multi-seat/compositor/clipboard-manager acceptance, portal transfer, Cut/Move, conflict/progress/Undo, DnD, delayed rendering, clipboard persistence и вся оставшаяся спецификация. Готовая вставка не объявляется. Подробности: implementation/FILE_CLIPBOARD.md.

Итог проверки этого среза: 111 workspace tests (107 unit/integration + 4 doc), build, strict Clippy all-targets/all-features и fmt PASS. Combined 14 probes normal и narrow/reduced-motion с warnings history PASS; отдельный raw/non-UTF-8/newline fixture PASS. Stderr чистый от предупреждений Qt/QML. Реестр по-прежнему содержит 1865 нормативных требований, duplicate definitions отсутствуют; затронутые clipboard требования остаются partial. HICS checkout чистый, установка/default handlers/зависимость оболочки не менялись.

До подключения Paste требуется также native readiness/coherence gate после собственной публикации и смены seat: read() сейчас не связывает ожидание нашего Copy writer с поступлением нового compositor offer. Необходимо проверить/реализовать асинхронную protocol barrier и отмену по target generation на уровне Paste controller; offscreen pipe tests этого не доказывают.


## Async clipboard protocol barrier (27.11.2026)

Перед FD capture добавлен ClipboardBarrier через wl_display.sync/callback на соединении Qt. Нет blocking roundtrip или собственного чтения Qt connection. Read() ждёт ordered events от предшествующих запросов, затем выбирает текущий offer; новые selection/dataChanged до barrier собираются, после начала capture отменяют request. Общий 5-second input deadline и outer busy/token охватывают обе стадии/terminal callback; QObject destruction/reentrant next read не доставляют старый ready. Focus loss/seat removal/явная отмена завершают ожидание; смена folder.location в QML подключена к cancel.

Восемь новых protocol-wire сценариев с libwayland-client и socketpair PASS: fragmentation, timeout + heartbeat, late done после cancel, cancel queued done, owner deletion before/after done, reentrant restart/protocol id reuse, busy refusal. Это минимальный sync-only mock, не compositor clipboard reproduction. Первый fixture ошибочно применял blocking dispatch и ждал таймер фрагментации на том же потоке; fixture исправлен на prepare_read/read_events/dispatch_pending на приватном соединении. Production connection по-прежнему dispatches только Qt. Existing pipe и raw-name/export probes PASS.

Открыто: pending outgoing Copy handshake до read, target-generation ownership до фактической mutation, native second-data-device/selection/seat acceptance, Paste UI и batch/conflict/progress/Cut/Move/Undo, portal/DnD/delayed rendering и вся оставшаяся спецификация. Sync ordering не объявляется доказательством native interoperability.

Итог: 111 workspace tests (107 unit/integration + 4 doc), strict Clippy all-targets/all-features, build и fmt PASS. Все 14 combined GUI probes normal и narrow/reduced-motion с warnings history PASS; отдельный raw/non-UTF-8/newline fixture с barrier/pipe/export probes PASS. В build/Clippy логах нет предупреждений, GUI stderr без Qt/QML warnings. 1865 normative requirements, duplicate definitions отсутствуют; clipboard records остаются partial. HICS checkout чистый; установка и default handlers не менялись.


## Pending Copy → clipboard read handshake (27.11.2026)

Прежний generation clock вынесен в общий ClipboardIntentTracker с GUI-thread shared publication receipt Preparing/Published/Failed. FolderModel text/file writers публикуют через tracker; superseded/failed/preflight/owner-destroyed intents становятся Failed, late worker не перезаписывает новый буфер. Nested dataChanged replacement не засчитывается как успешная публикация. Notifications queued/coalesced; отдельный системный сервис/процесс и polling не добавлены.

Wayland reader при pending Copy удерживает конкретный receipt, ждёт Published перед sync и FD read в общем 5-second input deadline. Failed receipt, более новое Copy, navigation/cancel не превращаются в чтение прежнего clipboard payload. Snapshot intent повторно проверяется перед terminal ready. Таймаут ожидания объясним и не отменяет независимый Copy worker. Native compositor acknowledgement не подменяется Qt publication.

Обнаружена и устранена lifetime ошибка writer setup: clipboardChanged emitted до установки future позволял обработчику уничтожить модель до следующего обращения к watcher. Setup теперь предшествует signal. QPointer guard после Qt publication позволяет уничтожить модель внутри dataChanged. Девять publication scenarios (включая actual async FolderModel writer и destruction до callback/в start signal/в publication) PASS в private offscreen fixture. Existing barrier, pipe/raw-name/export probes PASS. Эти сценарии не доказывают native reader waiting/seat/foreign interoperability; сквозной native gate остаётся открытым.

Открыто: Paste UI и target/generation ownership до journaled mutation, native own-publication callback ordering и second data_device acceptance, batch/conflict/progress/Cut/Move/Undo, portal/DnD/delayed rendering/persistence и вся оставшаяся спецификация.

Итог: 111 workspace tests (107 unit/integration + 4 doc), strict Clippy all-targets/all-features, build и fmt PASS. Combined 14 GUI probes normal и narrow/reduced-motion + warnings history PASS; отдельный raw/non-UTF-8/newline fixture с intent/barrier/pipe/export probes PASS. Новая проверка destruction-in-publication требует именно удаления в сигнале, а не cleanup после timeout. Build/Clippy diagnostics чистые, GUI без Qt/QML warnings. 1865 normative requirements без duplicate definitions, clipboard records partial. HICS checkout чистый, установка и default handlers не менялись.


## Реальный Qt Wayland clipboard: частный Weston gate (27.11.2026)

Добавлен headless/pixman/fake-seat/kiosk Weston harness с отдельными HOME/XDG directories и bus/socket, без установки или изменения HICS. Native probe запускает actual pending FolderModel Copy → read и требует URI/flag + screenshot; отслеживаются child failure даже при exit 0 самого Weston. Stock executable/package fingerprints и воспроизведение: implementation/NATIVE_CLIPBOARD.md. Weston runtime распакован только в /tmp после проверки detached signature системным CachyOS keyring.

Найдена и исправлена реальная отмена из-за дополнительного Qt own-ownership notification. Tracker/reader теперь различают тот же живой QMimeData (QPointer) и замену payload. Synthetic acknowledgement добавлен к offscreen regression; foreign/nested replacements не маскируются этим исключением.

Native gate **FAIL** на проверенном Weston 15.0.1: read-only data_device получает offer, но compositor разрешает receive только последнему offer source (Qt device). Wire log и exact source подтверждают EOF без source.send. Parser остаётся строгим. Это не PASS interoperability, не тест внешних FM и не воспроизведение на HICS Hyprland. Нельзя считать clipboard/Paste требования закрытыми. Требуется переносимая стратегия/нативная проверка, сохраняющая Qt text paste и DnD; вся полная цель остаётся активной.

Итог проверки: 111 workspace tests (107 unit/integration + 4 doc), strict Clippy all-targets/all-features, build/fmt/JSON/Python syntax PASS. Combined 14 offscreen GUI probes normal и narrow/reduced-motion + warnings history, raw-name fixture и own-MIME notification regression PASS; build/GUI diagnostics чистые. **Нативный Weston gate остаётся FAIL**, повторно подтверждён текущим app SHA256 `b046fa49e70c2ba70504b422cce44cb6d9a67faed2a1d364c158ba407c4966d4`, result/log в /tmp/hics-fm-native-clipboard-final. Это обязательное незавершённое покрытие, не отменённое зелёными unit/offscreen checks. REQ-UX-023 отмечен partial с этим отрицательным свидетельством; все 1865 требований сохраняются. HICS checkout чистый; установка/default handlers не менялись.


## Copy-to-directory UI и async batch adapter (27.11.2026)

Добавлены CopyJob Rust/CXX-Qt и CopyDialog QML. Toolbar/context «Копировать в…» фиксирует ordered raw URI selection, предоставляет directory browser/up/home/address, запускает существующий shared journal engine. Показаны этап/current/counts/committed logical bytes, per-item errors/warnings, cancellation/partial stop. Busy охватывает preflight и callbacks; одно outstanding progress update, data updates 100ms, serial guard. Copy policy: reflink/sparse/rwx/times/xattrs/access ACL + documented warnings + strict durability. Все Native writes остаются в прежнем engine; filesystem flags не реализованы shell-командой.

Preflight распознаёт hardlink groups по dev+ino и отказывает, не ломая структуру молча. Sources pinned backend проверяются с expected_source observation. Необычные типы/группы пока не копируются; остальные regular files продолжаются. NoReplace conflicts сохраняют цель; journal/worker/uncertain ошибки останавливают остаток. Cancel не изображается rollback. Видны первые 200 rows с явным сообщением о лимите и полными counters.

Source snapshot ограничен 10k/4MiB; сортируются выбранные row IDs, не сканируется весь view. QML path draft защищён от позднего listing response; root navigation shortcuts отключены в modal, context menu focus return учитывает открытый dialog. Использованы существующие HICS Theme fonts/palette/surfaces/motion/reduced motion.

Три новых Rust integration/unit tests PASS: реальные data/mode/raw bytes и durable commits; conflict/source preservation; group refusal/cancel и request validation. GUI normal и narrow/reduced-motion выполняют реальные pointer actions и копии, повторный запуск/NoReplace, journal data/terminals. Первые отказы были в smoke readiness/ожидании URI вместо display absolute location; readiness исправлена frame events, location проверяется корректно. Это не native clipboard/Paste acceptance. Подробности и полный список открытых ограничений: implementation/COPY_UI.md.

Вся спецификация сохраняется. Открыто: recursive/link/special/hardlink copy, общая conflict policy, free-space preflight, pinned target capability всей batch, batch fast path/full cp-a/resume/Undo/job manager/error export, streaming/large-selection/IME/a11y/hardware acceptance и прочие требования. Нативный clipboard Weston gate остаётся FAIL как прежде.


## Создание каталога назначения внутри CopyDialog (27.11.2026)

Добавлена команда «Создать папку здесь» с отдельным именем, Enter/IME guard, Escape/отменой ввода и понятной ошибкой. Используется прежний FolderModel → shared durable mkdir engine; после подтверждённого создания/relisting диалог переходит в новую папку. Пока идёт создание или редактируется имя, навигация и Copy заблокированы. Новый каталог не создаётся в неподтверждённом draft пути. После отказа backend фокус возвращается в поле имени через guarded callLater; закрытие диалога не удаляет подтверждённые изменения.

GUI harness расширен флагом HICS_FM_SMOKE_COPY_MKDIR: мышью открывает форму, проверяет `..` без mutation, Escape только для draft, настоящий конфликт с existing file без изменения его bytes, исправление имени через Unicode IME commit, Enter, auto-entry и копирование в новый каталог. Проверяются ровно один durable mkdir Abort и Commit и все copy terminals. Conflict fixture создаётся лишь после ранних empty-folder navigation probes, а не меняет их исходные условия. Wheel report test теперь ждёт отрисованный final layout до ввода и выбирает внешний ScrollView, не вложенный result list; затем ждёт завершения движения и нового кадра.

Проверки: build и 114 workspace tests PASS; fmt, 20 Material Symbols, Python syntax и 1865 requirement definitions (без дубликатов) PASS. Combined 15 GUI probes с новым mkdir flag и сохранённой warnings history — normal и narrow/reduced-motion PASS. Raw/non-UTF-8/LF fixture с созданным Unicode destination и clipboard codec/reader probes PASS. Узкий отчёт визуально просмотрен: результаты, прокрутка и footer доступны. Первичные отказы combined harness были из-за ранней conflict fixture и слишком широкого assertion, задевавшего mkdir других probes; исправлены условия проверки, продуктовые проверки не отключались. Это offscreen evidence, не native IME/a11y/performance acceptance.

REQ-OPS-003/006 и REQ-SEL-001 остаются partial. Полная спецификация и VIS supplement не сокращены; рекурсия, общий conflict manager, Undo/resume, error export и другие пункты COPY_UI.md остаются открытыми. Native Weston clipboard gate по-прежнему FAIL; Paste этим сценарием не подменяется. HICS не изменялся, установка/default handlers не выполнялись.


## Предварительная проверка места для GUI Copy (27.11.2026)

Добавлен FilesystemSpace/VfsBackend::filesystem_space и LocalBackend fstatvfs через shared bounded blocking pool. Direct target directory открывается O_PATH/O_DIRECTORY/O_NOFOLLOW/CLOEXEC; trailing slash не превращает leaf symlink в разрешённый каталог. f_bavail × f_frsize отражает unprivileged available bytes, значения и per-file allocation-fragment rounding считаются в u128; неизвестные/некорректные данные не заменяются вымышленным нулём или успехом. Read-only mount сохраняется в typed result.

CopyJob после source preflight считает оценку full-data copy для поддержанных regular sources. При low/unknown space или неизвестном размере phase 6 не запускает engine.execute и ждёт отдельное «Продолжить». Источники/цель проверяются вновь; подтверждение относится только к этой попытке. Read-only и известные ошибки доступа/исчезновения/типа назначения не обходятся этим подтверждением. QML использует decimal strings; на warning target navigation заблокирована. Объяснение с числами и действия целиком видны на 640×480; лишние processed counters в состоянии ожидания скрыты. Использованы прежние Theme surfaces/fonts/colors/buttons/motion/reduced motion.

Проверки: 117 workspace tests PASS, strict Clippy all-targets/all-features и build без diagnostics, fmt/20 glyphs/Python syntax/1865 requirement definitions PASS. Новые тесты: actual raw-name directory space + symlink/link-slash/file/cancel refusal; u128 rounding/unknown sizes; controlled low/unsupported/read-only/type-error preflight без mutations/journal events и настоящий small-file engine copy после разрешения. Private offscreen sparse fixture превышает реально доступное место только логической длиной; QML probe проверяет настоящее предупреждение, оба числа, disabled address, enabled Continue, mouse close/keyboard Escape и отсутствие journal/file mutations. Normal и narrow/reduced-motion PASS; объяснение визуально просмотрено. Combined 15 GUI probes normal/narrow + warnings history и raw/non-UTF-8/LF copy regression PASS.

Первый повтор полного Rust suite выявил гонку старого metadata test: другие тесты могли занять shared permits между release и мгновенным available_permits assertion. Проверка заменена bounded reacquire всей ёмкости, что проверяет отсутствие утечки без предположения об idle глобальном пуле. Backend suite дополнительно прошёл три раза с 16 test threads; полный suite затем прошёл. Первоначальный native C++ indentation warning исправлен; финальные diagnostics чистые. Это проверки управляемых условий, не естественное воспроизведение ENOSPC/квоты/редкого filesystem race.

REQ-OPS-027 partial: это оценка, не reservation или гарантия завершения. Quota/inode/metadata budgets, фактическая CoW/compression/sparse allocation, все CLI/recursive/remote paths, retained target capability/source selection snapshot и native hardware/FS/SLA matrix остаются открытыми. Пределы COPY_UI.md и вся полная спецификация/VIS supplement сохраняются. Native clipboard Weston gate остаётся непройденным; Paste этим не реализован. HICS checkout не изменён, установка/default handlers не менялись.


## RenameAll «Сохранять оба» и lossless raw destination (27.11.2026)

Добавлены EntryName::numbered, optional native f_namemax в FilesystemSpace и CopyJob conflict naming policy. Все candidate names строятся из raw bytes с numbered suffix перед последним неведущим dot extension. Бюджет имени сохраняет extension и UTF-8 codepoints; невозможный бюджет даёт ошибку. Worker no-follow probes пропускают занятые file/directory/symlink names без фиктивных journal records; authoritative engine publication остаётся atomic no-clobber. Known pre-publication AlreadyExists после stale probe повторяет следующий candidate; прочие ошибки/Uncertain не повторяются как collision. 10k attempts/cancel guards, прежний source observation и shared engine сохраняются. Success/warning report указывает фактическое новое display name; raw URI — в журнале.

CopyDialog предлагает checkable Styled кнопку «Сохранять оба», общую для этого запуска. Никаких новых цветов/шрифтов/анимационных механизмов: прежние HICS Theme surfaces, pressed/checked/focus/motion tokens; адаптивный Flow рядом с «Создать папку». Policy нельзя менять во время busy/space confirmation, новое открытие сбрасывает выбор. По умолчанию сохраняется NoReplace/error, полный Ask flow ещё не реализован.

Найдена и исправлена отдельная адресная ошибка: location ранее использовал from_utf8_lossy, а QML повторно передавал эту строку в filesystem operation. Теперь нормальные Unicode absolute paths читаемы, raw/control paths представлены canonical URI. Это общий model path, не локальный обход в CopyDialog. Backend/source identity и bytes сохраняются; дополнительные индикаторы raw/control display names и rename editor ещё нужны.

Итог: 122 workspace tests PASS, strict Clippy all-targets/all-features и build diagnostics чистые; fmt/20 Material Symbols/Python syntax/1865 normative definitions без duplicates PASS. Новые core tests покрывают hidden/extension/raw/LF/long names/UTF-8 budget; actual copy test сохраняет занятые regular/symlink/directory targets и outside data; controlled raced-writer case даёт ровно Abort + Commit и next name без pending work. Его первая ошибка harness была попыткой reopen inspection, пока живой engine держал journal flock; test теперь корректно drain/close перед read-only reopen. Это не продуктовый отказ no-clobber и не естественное воспроизведение редкой гонки.

Combined 16 GUI probes normal/narrow reduced-motion + warnings history PASS с new mkdir и RenameAll. Отдельные raw source+destination fixtures normal/narrow PASS, включая реальную copy/refusal/renaming внутри directory с invalid UTF-8 + LF. Pointer/Space toggle, data/conflict preservation, journal identities/terminals, wheel scrolling/Escape/focus проверены. Space-warning regression PASS. Normal/narrow reports и raw target URI frame просмотрены визуально; raw-name row/control presentation остаётся rough edge, не объявляется завершённой. Source paths/default handlers/HICS установка не менялись; HICS checkout чистый.

REQ-OPS-101/102/103 остаются partial. Полные Ask metadata/thumbnail/count/per-item/preview/overwrite/merge/resume/recursive/link cases, batch undo/priority/streaming, live watcher/stable reconciliation и native filesystem/clipboard/performance/a11y matrix остаются открытыми. Native Weston clipboard gate по-прежнему непройден; это не реализация Paste. Все 1865 требований и VIS supplement сохраняются, полная цель активна.


## Особые имена: single-line presentation, byte rename и hex properties (27.11.2026)

Добавлен core/name_text.rs без новых зависимостей: UTF-8-aware visible controls/bidi/backslash escapes, replacement+hex invalid byte marker, bounded reversible editor codec. Все permitted byte values round-trip; NFD/NFC/emoji joiners/обычные RTL letters не нормализуются и не удаляются. Literal replacement marker отличается от invalid byte presentation. Unicode Bidi_Control набор сверён с primary Unicode PropList/UAX #9, ссылки/пределы в NAMES.md.

Projection cache/rowName, Properties и Copy report теперь single-line: реальный LF не рисуется поверх соседнего row; URI остаётся raw/canonical. Tooltip с byte/URI hint ограничен по размерам, не показывается поверх editor/modal/menu, использует существующие HICS Theme surfaces/fonts/radii/fastEffects/reduced motion. В Properties явный byte disclosure возвращает selectable hex из URI. Copy mixed-context destination отделён FSI/PDI, не используется для записи.

prepareRename для особых source names выставляет renameEscaped и обратимый edit text. Mode основан на immutable raw source, а не UI flag. Неизменённый Enter сравнивает raw bytes и не запускает IO/journal. Invalid escapes/decoded NUL/slash/reserved names оставляют поле и ошибку. Valid desired EntryName передаётся непосредственно namespace worker. Новые actual bidi controls отвергаются общим UI create/rename path; существующее bidi-name можно оставить no-op, для изменённого имени нужен явный выбор без controls. Изменения данных/NoReplace/lifetime/parent guards прежнего engine сохранены.

Проверки: 124 workspace tests PASS, strict Clippy all-targets/all-features/build без diagnostics; changed QML parsed by Qt qmlformat без перезаписи файлов, fmt/Python syntax/20 glyphs/1865 normative definitions PASS. Raw QML fixture выполняет F2/no-op/invalid escape/bidi refusal/actual rename/Properties bytes и Escape/focus в normal и 640×480 reduced-motion. Nonempty contents/raw source/target и ровно Begin/Step/Commit с observations проверены harness; отказы не спрятаны дополнительными records. Synthetic IME commit не выдан за native input acceptance. Список, редактор с escape hint и hex properties визуально просмотрены; LF больше не накладывается на соседнюю строку. Первичная QML string escape syntax ошибка и strict cast lint найдены проверками и исправлены; финальный runtime без warnings.

Combined 16 normal/narrow GUI probes + warnings history PASS; raw rename с clipboard/reader и copy/RenameAll внутри raw destination PASS. Native Weston clipboard interoperability по-прежнему не пройдена; Paste не реализован. Arbitrary byte-mode creation/toggle, FS-specific limits/reserved names, mixed scripts/confusables/default-ignorables, all RTL/isolation/truncation/graphemes/native IME/AT-SPI/performance gates остаются открытыми. REQ-I18N-025/028/029/033/036 и REQ-SEL-931 partial, не полный Unicode/security acceptance. Вся спецификация/VIS supplement сохраняется. HICS checkout чистый; установка/default handlers не менялись.


## Стабильное обновление открытого каталога (27.11.2026)

F5 и завершение owned Copy в открытый destination используют асинхронный refresh: один активный запрос и один объединённый ожидающий, отдельные generation/cancellation guards, forced metadata refresh. Worker сверяет raw names и доступную физическую identity, сохраняет EntryId существующих объектов и выдаёт новые монотонные IDs известным заменам. Qt main thread применяет incremental projection без обычного model reset. Ошибка чтения оставляет предыдущий snapshot и видимое объяснение. Это ещё не внешний watcher; identity при неполных наблюдениях provisional.

List/grid сохраняют selection, cursor и первый видимый EntryId с pixel offset. Prefix остаётся текстом; n/N — буквы, переход F3/Shift+F3 по решению пользователя. Незавершённый rename draft/focus сохраняется; известная замена или удаление source инвалидирует target и блокирует Enter без mutation. Все подробности и ограничения в implementation/REFRESH.md. Mkdir/rename пока используют прежний reload; aliases/ancestor invalidation, watcher, полная native/performance/a11y матрица остаются открытыми.

Проверено: 127 workspace tests PASS; build и strict Clippy all-targets/all-features без diagnostics; fmt, changed QML parse, Python syntax, 20 glyphs и 1865 normative definitions без duplicates PASS. Четыре refresh GUI probes list/grid × normal/narrow проходят persistent index/zero resets/selection/pixel offset, draft, controlled distinct-inode replacement, read error/recovery и автоматическое появление owned copy. Combined 16 GUI probes normal/narrow, warning history, raw rename/clipboard reader, raw source+destination RenameAll и space warning PASS. Narrow draft/error frames просмотрены. Harness исправления URI encoding/readiness не выдаются за естественное воспроизведение продуктовых багов.

Это software/offscreen acceptance. Native Weston clipboard gate остаётся непройденным, Paste не реализован. Установка/default handlers не менялись. Вся спецификация из 1865 требований и VIS supplement сохраняется, полная цель активна.


## Mkdir/rename без полной перезагрузки (27.11.2026)

Успешные операции создания папки и переименования теперь используют existing incremental refresh вместо start_listing. Другие строки сохраняют EntryIds и Qt persistent indexes; результат операции явно выбирается и доводится в видимую область. Завершённый rename очищает свой target до reconciliation, а защита незавершённых drafts от внешней замены source сохраняется. Pending result хранит поколение на момент commit: ранее запущенное чтение не может забрать этот hint. Конец refresh сам обрабатывает coalesced pending запрос без зависимости от FileView, что нужно destination picker.

Финальные workspace tests: 127 PASS; build и strict Clippy all-targets/all-features PASS без diagnostics; fmt/Python syntax/1865 normative definitions без duplicates PASS. GUI normal mkdir+rename и narrow/reduced-motion hidden mkdir+rename PASS: перед подтверждением запускается конкурирующий refresh, после операции нет modelReset, persistent index другой строки остаётся действительным, результат выбран. Это реальный overlap admission, не детерминированное доказательство всех interleavings; generation guard проверен по коду. Raw-byte rename/invalid escape/bidi/no-op/hex properties PASS. Destination picker mkdir/conflict→open created folder→copy→RenameAll PASS с проверкой данных, сохранности конфликтов и journal terminals. Grid narrow refresh/draft/replacement/read-error recovery/owned-copy regression PASS. Narrow creation result просмотрен визуально; палитра/контролы/анимации продолжают использовать общий HICS Theme.

Документация REFRESH.md/COPY_UI.md/README и evidence ledger обновлены. REQ-SEL-934/935, REQ-UI-030 и остальные затронутые требования остаются partial. External watcher/overflow/rescan, полная физическая identity/capabilities, native clipboard/Paste, все layouts/a11y/performance gates и остальная спецификация ещё требуют реализации; общая цель активна. Установка и default handlers не менялись.


## Внешнее shallow наблюдение через inotify (27.11.2026)

Добавлены независимые Watcher/WatchSubscription в VFS и локальный inotify implementation. Shallow/DirtyOnly отдают Rescan hints; Recursive явно Unsupported. Registration использует bounded blocking pool, ожидание — native nonblocking fd через Tokio AsyncFd/reactor, без постоянного blocking thread на каталог. Tokio net feature и Cargo.lock расширены штатными mio/socket2/target dependencies, runtime app/CLI enable_all; Rust 1.85 сохраняется. До 32 process subscriptions, 64 KiB read buffer на каждую, pull stream и owned fd/permit без detached backend producer.

Обычные события объединяются фиксированным монотонным окном 200 ms; Overflow не скрывается, включая совместный terminal record. Self move/delete/ignored/unmount останавливают подписку. Qt observer имеет navigation-owned serial/token, не больше одного queued callback с acknowledgment; старт регистрации запрашивает fresh read для startup gap. Callback использует stable refresh, не reset/navigation. Навигация/Drop/закрытие destination dialog отменяют наблюдение; F5 повторяет остановленную/неудачную регистрацию. Ошибка автообновления видна plain text в существующей HICS Theme error area. Полная архитектура/границы в implementation/WATCHER.md.

Итог: 130 workspace tests PASS, build и strict Clippy all-targets/all-features без diagnostics; fmt, changed QML parse, Python syntax, 20 glyphs и 1865 normative definitions без duplicates PASS. Три новых backend tests: decoder/malformed/raw/overflow+ignored/flags, real raw-parent burst 100/coalescence/quiet, cancel/deadline/unsupported recursion/delete/terminal. Real inotify GUI list и narrow grid/reduced-motion PASS без F5 на external create/delete/change/replacement: persistent index/cursor/selection/prefix/EntryId+pixel offset, draft/focus и stale-source refusal сохраняются. Move HOME даёт invalidation/read error с прежним snapshot, return+F5 восстанавливает наблюдение. Test actor внутри harness, отдельный process и все interleavings этим не доказаны.

Combined 16 GUI probes normal/narrow + warning history и destination mkdir/copy/RenameAll PASS. Raw-byte rename/hex, sparse space confirmation/cancel regression PASS на final binary. Narrow grid draft/error frame просмотрен. Первый strict lint нашёл сложную public future signature — заменена именованным WatchRegistration; C++ misleading indentation warning исправлен, финальные проверки чистые. HICS checkout чистый, установка/default handlers не менялись.

Требования REQ-VFS-060/063/064/067/068/069/070 остаются partial. Real kernel overflow fault injection, full event algebra/cookie pairing/order, shared recursive budget/dynamic children, ENOSPC→adaptive polling, background/suspend/network/mount/rebind policy, complete capabilities/WatchId API, все native/performance/a11y gates ещё открыты. Native clipboard gate не пройден, Paste не реализован. Вся спецификация и VIS supplement сохраняются, полная цель активна.


## Адаптивный polling и восстановление после потери inotify (27.11.2026)

Добавлены VFS PollState/PollPolicy и LocalBackend directory metadata fallback: process budget/ENOSPC/EMFILE/ENFILE/ENOMEM/ENOSYS/EOPNOTSUPP переходят на polling, ошибки доступа/cancel/timeout не скрываются. Native inode subscription после self move/delete/ignored/unmount освобождается; adaptive owner продолжает следить за исходным URI. Missing→Present автоматически перечитывает вернувшийся каталог без F5. WatchSubscription сообщает текущий механизм, Qt обновляет status и debug diagnostics.

Polling использует monotonic 1/5/30/∞ policy, 600 s unfocused idle pause и resume по доступу/фокусу; latest-value channel и transparent QObject input observer не перехватывают ввод. Window focus/visibility и destination picker activity подключены, скрытый picker снимает subscription. Next_due сохраняется между receive calls, frequent input не отодвигает tick, missed ticks не догоняются. Probe через shared bounded metadata pool с ≤5 s deadline; fingerprint kind/dev/inode/mount/birth/mtime/ctime/size, NotFound отдельный Missing. Это directory-only metadata polling: child content change без изменения parent может быть пропущен.

Найдена и исправлена receive-cancellation гонка при регистрации fallback: pending transition/event теперь живёт в owner, а не только receive future. Controlled test удерживает admission slots, удаляет ожидающий future, меняет activity и проверяет успешное возобновление без ложного terminal None. Не выдан за естественное воспроизведение kernel бага.

Проверки: 134 workspace tests PASS; build и strict Clippy all-targets/all-features без diagnostics; changed QML parse/fmt/Python syntax/20 glyphs/1865 normative definitions PASS. Real raw-parent metadata/missing-return/paused-cancel, exhausted injected instance-budget fallback и errno policy, pure 599/600 s intervals/resume, native delete→polling и receive-drop tests PASS. Poll GUI list и narrow grid/reduced-motion проверяют реальный принудительно выбранный polling, pause→keyboard input observer→resume, namespace updates без F5, selection/cursor/persistent index/pixel anchor, draft/stale source и автоматический возврат каталога. Native observer grid regression также проверяет переход на Polling и автоматический return; debug GUI показал Inotify→Polling. Software/offscreen fixture, Poll GUI принудительно Active; полная native focus/power матрица этим не доказана.

Combined 16 GUI probes normal/narrow + warning history и mkdir/copy/RenameAll PASS; raw-byte rename/hex properties и sparse-space warning/cancel regressions на final binary PASS. Narrow polling draft/status frame просмотрен: существующие HICS surfaces/fonts/colors/motion policy, поле остаётся в фокусе. HICS checkout чистый; установка/default handlers не менялись. Новые сведения — implementation/POLLING.md; WATCHER.md/README/requirements ledger обновлены.

REQ-VFS-062/065/066/069/070 остаются partial: real kernel ENOSPC/overflow, recursive trees/budgets/new children, full event algebra/cookie pairing/caches, network/mount/rebind/backoff, native 10-minute idle/power/a11y/performance и child content freshness ещё требуют работы. Native clipboard gate не пройден, Paste не реализован. Вся спецификация из 1865 требований и VIS supplement сохраняется, цель активна.


## Идентичность при внешнем переименовании и поиск на новом снимке (27.11.2026)

Reconciliation сохраняет ID между различными raw names только при однозначном полном dev/inode/birth/mount наблюдении и неизменном kind в обоих snapshots. Same-name matches резервируются первыми; provisional запись не может украсть ID и выдать его второй строке. Проверяются duplicate old IDs; observed hardlink ambiguity и incomplete identity не угадываются. Maps строятся worker-ом без Vec allocation на каждый уникальный inode. Это UI observation matching, не доказательство истории rename/capability.

Добавлен cache update_rows: batch валидируется до изменений, payload меняется после согласования Rust entries/visible/by_id/selection, selected/id не перезаписываются, actual changed ranges получают payload dataChanged roles. Persistent index/cursor/selection сохраняются без reset/remove/reinsert известного того же объекта. Context menu пересчитывает row по stable targetIdentity после refresh и может оставаться открытым при same-count rename; закрывается при исчезновении target. Capture anchor больше не закрывает меню безусловно. Immutable rename draft не переносит сохранённый source URI на другое имя автоматически: известная смена raw name инвалидирует target и сохраняет draft.

Полная регрессия выявила race поиска с новым read generation: worker reply мог устареть между Backspace/F3 и публикацией. refreshApplied теперь повторяет актуальный активный noncomposing input с сохранёнными reverse/include-current intent, не продлевая 1000 ms expiry на каждом filesystem event. Детерминированная GUI проверка запускает refresh сразу после F3/Shift+F3/Backspace до доставки queued reply; направление и результат сохраняются, expiry/IME/reentrant cancel проверки прежние. Первичные ошибки новой inherit declaration и проверки меню обнаружены и исправлены; early full-probe timeouts не выданы за успешную проверку.

Проверено: 136 workspace tests, build и strict Clippy all-targets/all-features PASS без diagnostics; fmt/changed QML parse/Python syntax/1865 normative definitions без duplicates PASS. Два новых reconciliation tests покрывают swap/raw rename/selection и conservative ambiguity/incomplete/provisional/duplicate guards. Native cache contract проверяет payload roles/no-op/invalid batch/selection/persistent index и zero resets. GUI manual refresh list, inotify narrow grid и real polling narrow grid проверяют rename туда/обратно, сохранённый ID/index/cursor/selection, cache/Rust name+URI/selectedUris и открытое menu targetRow. Existing replacement/draft/missing-return/owned-copy checks PASS. Combined 16 probes normal/narrow reduced-motion + warning history/mkdir/copy/RenameAll PASS с новым generation race case. Raw-byte rename/hex properties regression PASS. Narrow view frame просмотрен; native popup rendering целиком screenshot основного window не доказывает.

Обновлены REFRESH.md и evidence ledger. REQ-VFS-037/REQ-UI-030/REQ-VIEW-005/REQ-SEL-934/REQ-KBD-021 остаются partial. Birth/mount unavailable filesystems, hardlinks вне snapshots, parent identity/rebind, cookie rename protocol, source pinned preconditions, native IME/a11y/performance/full layouts и остальная спецификация открыты. Native clipboard gate по-прежнему не пройден, Paste не реализован. Установка/default handlers не менялись; HICS checkout чистый. Все 1865 требований и VIS supplement сохраняются, цель активна.


## Captured source preconditions для переименования (27.11.2026)

RenameTarget сохраняет LocalIdentity показанного source; изменённое имя без captured identity не запускает mutation, draft получает инструкцию cancel/F5/reselect. Snapshot проходит через shared Qt operations adapter в Mutation::Rename.expected_source. Engine проверяет fresh no-follow observation до Begin; старый selected occupant не подменяется новым автоматически. Unknown expected birth/mount могут укрепиться, известные поля не могут исчезнуть/измениться. Library SourceChanged error теперь общий для источника copy/rename, UI не утверждает злонамеренную подмену при просто неподтверждённой identity.

Engine rename использует NoReplaceChecked с fresh admission identity. LocalBackend держит parent FDs и source O_PATH|NOFOLLOW fd, проверяет pinned identity и текущее имя перед renameat2(RENAME_NOREPLACE). Namespace::opened переиспользуется copy/rename; copy flags/ownership сохранены. SourceChanged после Begin даёт Abort без Step/Commit. После успешного syscall full known target identity mismatch/observation failure остаются Uncertain/recovery; отмена не скрывает actual result. Подробнее implementation/RENAME_PRECONDITIONS.md.

Это не атомарный conditional source rename: Linux syscall проверяет no-clobber destination, но не expected source inode. Окно последнего stat→syscall остаётся; нет FD lifetime от UI selection/editor до admission, parent identity/volume/containment/cookie capabilities и полного cross-backend протокола. Полная цель и эти требования не сокращены.

Проверки: 141 workspace tests PASS (5 новых: expected-field predicate, two local real-file/symlink guards, stale pre-Begin и injected post-Begin boundary). До Begin journal records отсутствуют; после Begin controlled replacement даёт ровно Begin+Abort одного op, оба объекта сохраняются. New engine tests сначала неправильно читали recovery после drain, который закрывает admission; порядок проверки исправлен, Backend(Cancelled) не выдан за отказ source guard. Тип аргумента PathBuf в fixture также исправлен до финального прогона.

GUI normal/narrow reduced-motion с остановленным watcher выполняет real F2→draft→distinct-inode replacement→Enter: source guard отказывает независимо от live reconciliation, draft/focus/error и оба contents сохранены, target/mutation records отсутствуют. Final narrow error frame просмотрен: HICS Theme fonts/surfaces/radii/colors, перенос текста и доступные кнопки. Combined 16 GUI probes normal/narrow + warning history/mkdir/rename/copy/RenameAll, raw-byte rename/hex и polling refresh/identity/menu/draft/missing-return regressions PASS. Build и strict Clippy all-targets/all-features PASS без diagnostics; fmt/Python syntax/20 glyphs/1865 normative definitions без duplicates PASS.

Обновлены README/REFRESH.md/evidence ledger. REQ-VFS-037/057 и REQ-SEL-935 остаются partial, все исходные 1865 требований и VIS supplement сохраняются. Native clipboard gate не пройден, Paste не реализован; native a11y/IME/security/performance и остальные главы ещё в работе. Установка/default handlers не менялись, HICS checkout чистый; цель активна.


## Снимок источников при открытии Copy To (27.11.2026)

Root/CopyDialog теперь используют selectedSourcesJson: ordered raw URI + observed LocalIdentity выбранных видимых entries, не только пути. Отдельный bounded codec в copy_sources.rs передаёт inode/mount u64 и birth seconds i64 строками, не теряя precision в JS. Source QString frozen при showFor, смена main selection и watcher не переопределяют намерение. selectedUrisJson/clipboard formats остались URI-only; Paste этим не реализован. Limit 10 000 records/4 MiB включает metadata, encoder не append-ит record сверх budget.

CopyJob принимает только structured sources; URI-only/malformed/conflicting records не превращаются в live-path request. Missing identity — отказ элемента. Fresh no-follow stat должен удовлетворять captured fields; accepted fresh identity далее защищается existing engine/native source pin. All-source failure завершается до space query без mutation records; valid sources смешанной batch продолжаются. Low-space Continue повторно проверяет исходный snapshot. Явная parent cancellation после последнего stat проверяется перед early-failure shortcut и не становится ошибкой источника.

Проверки: 145 workspace tests PASS. Три новых source codec/batch checks плюс controlled last-preflight cancellation покрывают raw/LF URI, u64::MAX/i64::MIN, bounds/invalid schema/URI-only/conflicting duplicates, stale/missing identity/space override и mixed valid/stale journal. Initial early-failure processed counter был увеличен дважды; тест выявил 2/1 и код исправлен до acceptance. Path-invalid tests переведены на valid source record, чтобы не проходить из-за schema failure. Existing private batch tests фиксируют реальную FS identity через helper, unguarded production path не добавлялся.

GUI Copy Guard normal/narrow reduced-motion: открывает реальный dialog, выбирает destination, останавливает main watcher, меняет main selection и заменяет source distinct inode. Frozen source string остаётся прежней; mouse Start даёт понятный file2 identity error, оба contents сохраняются, target/journal mutation records отсутствуют. Report scroll/summary 1 из 1/0 copied/1 failed и narrow frame просмотрены: existing HICS Theme surfaces/fonts/radii/error colors и кнопки остаются доступными. Private fixture actor не выдан за отдельный процесс/естественный редкий race.

Combined 16 normal/narrow GUI probes + warning history/destination mkdir/copy/RenameAll PASS; raw source+raw destination+RenameAll и sparse space warning/cancel PASS. Final build и strict Clippy all-targets/all-features PASS без diagnostics; fmt/changed QML parse/Python syntax/20 glyphs/1865 normative definitions без duplicates PASS. Документация — implementation/COPY_SOURCE_SNAPSHOT.md, COPY_UI.md и README; evidence добавлено к REQ-VFS-037/057 и REQ-OPS-005, статусы остаются partial.

Не реализованы source FD lifetime selection→native open, target directory capability на всю batch, parent/volume/opaque cross-backend identity, content-version snapshot, recursive/link/overwrite/merge/resume/Undo/full native/a11y/performance/large-selection latency matrix. Inode reuse/aliases/mount rebinding не объявлены решёнными metadata record. Native clipboard gate остаётся непройденным, Paste не реализован. Все 1865 требований и VIS supplement сохраняются, цель активна; установка/default handlers не менялись, HICS checkout чистый.

## Проверка каталога назначения копирования (27.11.2026)

CopyJob теперь сохраняет LocalIdentity direct directory в начале batch и передаёт её как expected_target_parent всем file copy, включая KeepBoth retry. Отсутствующая identity запрещает запуск. LocalBackend проверяет known identity fields на открытом O_PATH parent FD до создания O_TMPFILE; публикация использует тот же FD. DestinationChanged закрывает текущий journal Begin через Abort и останавливает остальные элементы, не откатывая предыдущие Commit. UI показывает понятную причину без ложного требования recovery для доказанного отказа до публикации.

147 workspace tests PASS: добавлены реальные directory/symlink replacement guards без выходных файлов, successful explicit use переименованного исходного каталога с той же identity, controlled replacement после batch preflight с отказом только первого элемента и остановкой остальных. Проверены ровно Begin+Abort и пустой recovery pending. Strict Clippy первоначально выявил два expect в новом тестовом callback; они заменены передачей io::Result наружу, без изменения production алгоритма.

Ограничения: это observation condition от начала batch, не FD lifetime от browser selection и не pinned directory capability всей batch. Переименование каталога после открытия FD не перенаправляет запись, но результат может оказаться в переименованном исходном каталоге; engine post-observation по URI может потребовать recovery. Runtime target condition не сериализован в journal CopyPolicy и не даёт права replay. Полная mount/alias/inode-reuse модель, recursive/links/overwrite/merge/resume/Undo и остальные требования остаются открытыми; цель активна. Подробнее implementation/COPY_SOURCE_SNAPSHOT.md и COPY_UI.md.

Финальная проверка этого изменения: build, строгий Clippy all-targets/all-features, fmt и 147 workspace tests PASS; 1865 normative definitions без duplicates. Обычный QML copy и повторный copy с KeepBoth/RenameAll PASS, включая реальные содержимое/сохранность source/conflict и durable terminals. Первый комбинированный GUI запуск одновременно с tests достиг 20-секундного timeout после сохранения copy frame; отдельный повтор прошёл. Причина единичного timeout не установлена, это не объявляется исправленной race. Установка/default handlers не менялись, checkout оболочки чистый.

## Прогресс внутри текущего файла (27.11.2026)

OpContext.copy_progress передаёт Arc bounded latest-value CopyProgress через shared engine и child scopes к native copy. Snapshot содержит pinned total, monotonic logical coverage и Preparing/Data/Finalizing; короткий mutex не охватывает I/O/callbacks. Backend обновляет покрытие после transfer chunk, sparse holes включаются как логический диапазон; reflink/empty могут сразу перейти к finalizing. После staged data до source checks/metadata/fsync/publication выставляется Finalizing. Observer никогда не подтверждает успешную операцию: completed bytes/counts изменяет только engine receipt.

Batch теперь ожидает тот же copy future с 100 ms sampling/Skip и общим throttle между periodic reports. Не добавлены process/thread/service, не бросается mutation future ради progress tick; Qt pending-update gate/serial сохранены. QML показывает точные decimal strings и отдельную finalizing строку; data bar использует приблизительную долю с unknown/zero/clamp guard. Существующие HICS Theme surfaces/fonts/colors и layout tokens сохранены, новые искусственные задержки/анимационные циклы не введены.

150 workspace tests PASS: unknown/empty/u64::MAX/bounded/monotonic/reset snapshot; реальные dense+sparse native data-complete→cancel без publication; controlled gate демонстрирует data/finalizing callbacks до настоящего LocalBackend copy/Commit с интервалом ≥100 ms. Gate не выдаётся за естественно медленный диск. Build и строгий Clippy all-targets/all-features PASS, fmt/QML parse/Python syntax и 1865 normative definitions без duplicates PASS. Настоящий narrow reduced-motion copy + conflict RenameAll прошёл с проверкой contents/source/conflict/journal terminals.

Synthetic transfer rendering fixture отдельно показывает data/finalizing с точными >2^53 strings и не выполняет mutation. Первый просмотр выявил захват до конца enter transition; fixture исправлен ожиданием штатного Popup.opened без sleep. Для узкого data frame viewport позиционируется к текущему файлу; это rendering setup, не доказательство пользовательской прокрутки. Реальная wheel scrolling проверяется отдельным обычным Copy Job probe.

Полная цель сохраняется: EMA speed/ETA, полная batch byte-total модель, taskbar/notification, pause/resume/job manager, все операции/remote traversal, screen-reader live announcements и аппаратная performance/latency matrix остаются открытыми. REQ-OPS-120/121 остаются partial: periodic copy reports не доказывают global rate всех phase transitions. Подробнее implementation/COPY_PROGRESS.md. Установка/default handlers не менялись; checkout оболочки чистый.

Итоговая проверка render fixture: normal и narrow/reduced-motion data+finalizing PNG просмотрены после Popup.opened; узкий data frame после позиционирования ScrollView показывает оба точных счётчика, bar, текущий путь и доступную кнопку отмены без обрезки. Новые fixture states не создают journal mutation records/выходных файлов. После последней правки только rendering fixture повторные build и 150 workspace tests PASS. Синтетические кадры не выданы за native I/O/performance evidence.

## EMA и ETA текущего файла (27.11.2026)

Добавлен TransferEstimate: logical byte delta вычитается в u64 до преобразования в f64, speed сглаживается time-weighted EMA τ=3 s через exp_m1. Учитываются реальные интервалы наблюдений/Skip, нулевые delta затухают. ETA доступна только после >=2 s наблюдения попытки и >=5% logical coverage (u128 comparison), finite positive и <=7 дней. Более далёкий прогноз скрывается как дополнительный product guard, не как требование спецификации. Finalizing/preparing/unknown/empty/terminal/new file не получают старого прогноза.

CopyProgressSnapshot теперь несёт checked attempt epoch. Retry сбрасывает оценку, даже если его новый counter уже больше предыдущего между ticks. Смена total, counter regression и backwards observation clock также сбрасывают baseline. Epoch exhaustion отключает telemetry без wrap/reuse. >=3 s без наблюдавшегося продвижения скрывают speed/ETA и показывают waiting state; новые данные возобновляют сглаживание. Это не physical disk/network throughput и не общий ETA задания.

QML показывает «Темп подготовки» и оставшееся время **текущего файла**, числа форматируются через Qt.locale(). Tooltip объясняет sparse/logical coverage и отдельную финализацию; повторяет существующие HICS surfaces/font/radius/fastEffects/reduced-motion, описание доступно через Accessible.description. Во время пользовательской отмены estimates сразу скрываются; данные и busy сохраняют реальные границы завершения engine.

Проверено: 156 workspace tests PASS. Шесть новых deterministic checks покрывают EMA decay/recovery/irregular cadence/same instant, два ETA gates, finalizing, unknown/empty, retry/size/regression/clock reset, точность small deltas возле u64::MAX, integer threshold и cap, checked epoch exhaustion. Без sleep и без аппаратных performance claims. Build и strict Clippy all-targets/all-features PASS; fmt/Python syntax/Qt6 QML parse PASS. /usr/bin/qmlformat оказался старым и отвергал ComponentBehavior pragma также в неизменённом PropertiesDialog; использован правильный /usr/lib/qt6/bin/qmlformat.

Synthetic QML fixtures normal en_US и narrow ru_RU/reduced-motion прошли, rate+ETA/stalled/finalizing frames просмотрены. Русский кадр показывает 6,8 МиБ/с, 43 с; waiting скрывает estimate, finalizing не оставляет rate, длинные exact byte strings и cancel доступны после positioning viewport. Fixture проверяет отсутствие journal/output mutations; это rendering evidence, не native I/O benchmark. Отдельный настоящий narrow Copy Job + RenameAll PASS с проверкой данных, source/conflict preservation и durable terminals.

REQ-OPS-122/123 остаются partial: batch-wide ETA, другие операции, job manager/taskbar, полная locale/a11y matrix и реальные hardware latency/performance gates не закрыты. Все 1865 требований и VIS supplement сохраняются; полная цель активна. Установка/default handlers не менялись, checkout HICS чистый. Подробнее implementation/COPY_PROGRESS.md.

## Кооперативная пауза Copy To (27.11.2026)

CopyJob.requestPause с немедленным pauseRequested управляет отдельным CopyPause gate каждого запуска. Requested/Paused различаются: QML показывает «Приостановка… Текущий шаг завершается» до safe-boundary acknowledgement и «Приостановлено» после. Mouse pause и Space resume используют настоящую кнопку/инвокабл; HICS ToolbarButton styles и animations сохранены. Footer адаптивный GridLayout с правым размещением, ScrollView учитывает actual header/footer/padding heights. Текущий minimum window 640×480; полный matrix меньших размеров не объявлен принятым.

Gate использует bounded watch state/RAII parked scope, async cancellation/deadline wakeup без sleep/polling. OpContext children разделяют control; copy_with_policy ждёт до admission/retry, native blocking worker — на local phase/chunk/write boundaries через Handle.block_on. UI/Tokio executor не блокируется gate. Текущий syscall/metadata helper/fsync не прерывается, acknowledgement не выдаётся преждевременно. После publication пауза не задерживает подтверждение committed side effect.

После pause перед publication повторно revalidate source metadata: изменение источника даёт SourceChanged без final entry. Atomic content snapshot/полная race-free parent capability этим не объявлены. Pause/requested сбрасывают ETA/EMA; watch change version ловит и короткий request/resume между ticks. После terminal новый run получает новый gate. Cancel/Drop parent token будит paused worker.

163 workspace tests PASS: request/ack/resume/cancel/deadline/drop, multiple waiters/rapid repause/coalesced changes; real native pause до publication с resume/cancel/source-change refusal; pause+cancel после publication сохраняют success receipt. Abort реального mutation owner во время acknowledged pause будит spawn_blocking worker, освобождает unpublished temporary inode и сохраняет source/no target. Batch pause до Begin может закончиться Commit либо cancel без mutation records. Это управляемые fixtures, не естественное воспроизведение медленного диска.

Final build, strict Clippy all-targets/all-features, fmt, Qt6 QML parse, Python syntax PASS; 1865 normative definitions без duplicates. Normal и narrow reduced-motion synthetic frames pending/paused/resumed/stall/finalizing прошли; narrow pause frames просмотрены, footer/cancel доступны. В них actual button mouse/Space проверяются, но backend acknowledgement синтетический и файловых mutation records нет. Отдельный настоящий narrow Copy Job + RenameAll прошёл с source/conflict/data/journal validation.

Открыто: scanning/preflight pause, общий job manager/all operations/remote backends, aggregate acknowledgement, pause-aware scheduler с освобождением worker permits/engine locks, taskbar, crash persistence/resume, hardware/a11y/latency matrix. Native paused job удерживает свои FDs/O_TMPFILE/permit/locks; existing admission limits ограничивают количество, но это не замена полному scheduler. REQ-OPS-125 остаётся partial, вся исходная цель активна. Установка/default handlers не менялись; checkout оболочки чистый. Подробнее implementation/COPY_PAUSE.md.

## Пауза preflight выбранных источников (27.11.2026)

preflight_step ожидает CopyPause до вызова FnOnce factory следующего backend запроса. Gate стоит перед target/source stat, space query и завершающими границами перед all-error result/space confirmation/transfer. Уже выданный request остаётся тем же future и завершается штатно; до следующей boundary acknowledgement не выдаётся. Во время pending I/O/parked gate UI получает 100 ms Skip reports с общим throttle; UI/thread не ждёт диск.

checkedSources отдельно считает законченные source checks, включая identity refusal, а не successful copies. Cancelled/Timeout в ожидании/запросе не превращается в failed source и не увеличивает счётчик невыданного query. Phase 1 показывает «Проверка источников и назначения» и «Проверено источников: N из M»; bar отражает выбранные корни, не неизвестное recursive file count. Pause/resume доступны уже на этой фазе. Header/счётчики/кнопки используют существующие HICS controls/tokens.

165 workspace tests PASS: управляемый первый source stat остаётся pending после запроса паузы; после его завершения next source method и space query не создаются до resume. Resume копирует оба real files с двумя Commit; cancel оставляет checkedSources=1 и пустой mutation journal. Второй сценарий отменяет paused preflight до target query: backend request count, checkedSources и mutation records нулевые. Это controlled backend gates, не естественно медленная FS/замер syscall latency.

При проверке переходов дополнительно найден и исправлен stale transfer state: новый current source теперь сбрасывает предыдущие file bytes/stage/estimates до возможного progress report. Старое Finalizing не выдаётся за подготовленность нового файла. Полный regression suite после исправления прошёл; отдельный rare-race/performance claim не делается.

Final build, strict Clippy all-targets/all-features, fmt, Qt6 QML parse и Python syntax PASS; 1865 normative definitions без duplicates. Normal/narrow reduced-motion synthetic figure проверяет preflight count, request/ack states, actual mouse pause и Space resume; narrow phase-1 frames просмотрены, cancel доступен. Backend acknowledgement в figure синтетический; mutation records/output files отсутствуют. Отдельный настоящий narrow Copy Job + RenameAll PASS, включая data/source/conflict preservation и durable terminals.

Не закрыты recursive scanning/pause, все виды операций/remote backends, общий job manager и aggregate acknowledgement, scheduler освобождения permits/locks, crash resume и hardware/a11y/latency matrix. REQ-OPS-125 остаётся partial, вся исходная цель активна. Установка/default handlers не менялись; checkout HICS чистый. Детали — implementation/COPY_PAUSE.md, COPY_UI.md, COPY_PROGRESS.md.

## Сохраняемый отчёт последнего копирования (27.11.2026)

CopyJob сохраняет все processed results отдельно от UI preview 200/512 characters: canonical source URI, исходный detail; подтверждённые копии дополняются exact targetUri/operationId/logicalBytes/metadataWarnings, известный Uncertain — explicit flag/op ID. Requested source URI list и unprocessed counter отличают partial cancellation/stop от обработки всей выборки. Phase-6 space confirmation не заменяет completed report. Последний completed Arc переживает закрытие/reset CopyDialog, новый terminal result заменяет его.

Новый HICS CopyReportDialog доступен из завершённого CopyDialog и через журнал после закрытия. Показывает outcome/counters/cause, явное сохранение private JSON и «Показать в папке». Modal/keyboard guards включают новое окно; переключение popup ждёт закрытия предыдущего. На narrow viewport outcome/counters закреплены, пояснения прокручиваются отдельно, status/URI имеют bounded scroll areas, действия остаются в footer. Первые кадры выявили clipping результата после layout expansion; интерфейс исправлен, а не скрыт повторным screenshot. Final narrow error/success кадры просмотрены: причина, счётчики, URI, close/show-folder доступны.

Report write идёт в spawn_blocking по явному user action: существующий tempfile crate теперь runtime dependency, mode0600 temp в private0700 direct reports directory, bounded64MiB JSON serialization/flush/file sync/atomic persist/directory sync. Prepublication failure сохраняет old report; final symlink target sentinel не перезаписывается. Postpublication directory-sync failure сообщает durability warning. Capture Arc/report serial исключают прикрепление старого export URI к новому completed report. Экспорт — application diagnostic slot, не undo/replay и не запись user namespace через новый shell command.

168 workspace tests PASS: 500 raw/LF URI records/long reasons против preview200, partial requested/processed; actual raw KeepBoth targetUri/opId correlation; all-record JSON persistence/mode0600; symlink sentinel; unsafe directory refusal и64MiB failure preserving previous file/no leftover temp. Final build, strict Clippy all-targets/all-features, fmt/Qt6 QML parse/Python syntax PASS; native misleading-indentation warning в private C++ probe исправлен, clean Clippy log без warnings. 1865 normative definitions без duplicates.

Real GUI normal/narrow reduced-motion выполняет copies+RenameAll, закрывает CopyDialog, открывает report через журнал, получает видимый private-directory error, исправляет только fixture permissions и успешно повторяет сохранение. Валидируются schema/full result counts/0600 и source/target/op correlation с журналом; настоящая кнопка «Показать в папке» загружает каталог с report file, reset сохраняет report state. Error/success frames — реальные UI/file operations, не synthetic backend ack. Отдельно прошли sparse space warning/cancel с hasReport=false до confirmation и warning-history regression; journal/source/conflict preservation сохранены.

Ограничения: только последний completed Copy To report окна и fixed exported slot, нет all-job persistent history/load, virtual full-results viewer/search/filter, arbitrary destination/portal export, whole errors clipboard shortcut, streaming worst-case RAM/export, parent-FD containment/cross-process coordination, full shutdown/crash/hardware/locale/a11y matrix. Экспорт >64MiB явно отклоняется без truncation/замены old file; crash может оставить private temp. REQ-OPS-142 остаётся partial, вся цель и VIS сохраняются. Установка/default handlers не менялись; checkout HICS чистый. Подробности — implementation/COPY_REPORTS.md.

## Постраничный просмотр результатов Copy To (27.11.2026)

ReportPages строит immutable all/problems indices в общем Arc archive без клонирования всего отчёта на каждый filter. Только запрошенная страница (<=25 records) сериализуется на Rust runtime, без filesystem I/O. Unprocessed URI определяются по requestedSources минус result source URI, явно помечаются unprocessed и не называются ошибкой файла. Полные строки detail/URI остаются доступны после preview200. Backend archive/export не меняется от текущего фильтра.

CopyJob async page loader ограничен одним active и одним coalesced latest pending query. Checked page serial + report serial исключают старый page/filter/старый report response. Summary refresh запрашивается через Qt.callLater без imperative reentry в Rust setter. Скрытый viewer не парсит page JSON/не держит QML delegates; in-memory archive остаётся доступным. Cache indices O(records), а QString/page model включает только страницу; фиксированный byte size/latency не обещается.

QML режим «Результаты»: ListView, problems toggle, Previous/Next и page count, отдельные outcome labels. «Подробности» раскрывают весь detail, source/actual target URI/op ID/logical bytes и текст metadata warning categories в readonly selectable TextArea. Word-boundary wrap сохраняет читаемость обычного текста с fallback для длинных URI. Используются HICS surfaces/radii/font/ToolbarButton и existing popup/reduced-motion animations. Нет отдельного native window на каждую запись.

170 workspace tests PASS: page URI225 за старым preview200, bounded25, raw/LF unprocessed record, long detail, warning/cancelled/uncertain membership, empty и invalid page. Big real GUI fixture103 sources выполняет copy/KeepBoth, next page, быстрые all/problems requests с устаревшим active all response, фильтр до одного отказа, actual detail click/expand, full103 unfiltered JSON export, error/retry/save/show-folder/reset. Первый private probe не нашёл delegate control в QObject parent tree; исправлен обходом visual tree, production button не подменён. Final normal/narrow reduced-motion viewer/detail frames просмотрены; URI и полный текст читаемы.

Build/strict Clippy all-targets/all-features PASS без warnings, fmt/Qt6 QML parse/Python syntax PASS. Исходный scope1865+VIS сохраняется. Persistent all-job history/load, text search/advanced filters, arbitrary destination/portal export, whole errors clipboard shortcut, worst-case byte/RAM/latency, keyboard/Orca/RTL/large-text/hardware/crash matrix остаются открытыми. REQ-OPS-142 partial. Установка/default handlers не менялись; checkout HICS чистый. См. implementation/COPY_REPORTS.md.

## Unicode-поиск по полному отчёту Copy To (27.11.2026)

Режим результатов получил буквальный substring search по всем records последнего snapshot, совместимый с problems filter. Переиспользована ICU NFC/full-case-fold/NFC подготовка: имя, причина, operationId, canonical source/target URI, valid-UTF8 decoded paths и active warning tokens. Raw names не преобразуются с потерями; доступны percent URI/escaped name. Поля не склеиваются. Unprocessed записи включены. Один кэш folded-query+filter хранит только индексы; переход страницы повторно не сканирует archive.

QML поле использует HICS palette/font/radius, debounce150ms без задержки ввода, IME composition guard, Enter, Ctrl+F в results, Escape и clear button. Ожидающий запрос скрывает старые строки, ошибки видимы. Cancellation token проверяется между records/fields; новый запрос/закрытие/новый report/Drop отменяет устаревшее сканирование. Один active/один latest pending и page/report serial guards сохранены. Export всегда полный независимо от поиска.

173 workspace tests PASS; build, strict Clippy all-targets/all-features, fmt, Qt6 QML parse, Python syntax PASS. Проверены Unicode/канонические акценты, raw URI, filters, cancellation, record299 за preview200, отсутствие cross-field match, explicit size refusal и cache page/scope. Actual GUI normal и narrow640×480/reduced-motion PASS: copy/KeepBoth, поиск позднего REPORT-0099.TXT в103-source report, competing queries/latest response, no-match/clear, full export/error/retry/show-folder/reset. Оба search frames просмотрены. Реальные IBus/Fcitx/Orca этим не подтверждены. Реестр1865 definitions без duplicates; HICS checkout чистый.

Ограничение существующего ICU helper: query/проверяемое поле <=16KiB UTF8, превышение — explicit error без truncation; раннее совпадение короткого поля допустимо до длинного detail. Streaming beyond-field-limit search, full persistent all-job history, advanced filters/sort, arbitrary export/portal, clipboard errors, worst-case RAM/page-byte/latency и hardware/crash/a11y matrix остаются открытыми. REQ-OPS-142 partial; вся спецификация и VIS продолжают действовать. Установка/default handlers не менялись. Подробности — implementation/COPY_REPORTS.md.

## Длинные Unicode-поля отчёта и blocking pool (27.11.2026)

Отделён бюджет полей отчёта от коротких type-ahead/query keys. Новый ICU entry point переиспользует ту же NFC/full-fold/NFC реализацию, принимает до64MiB UTF8, ограничивает intermediate expansion256Mi UTF16 units и явно отказывает сверх лимита. Запрос/type-ahead сохраняют16KiB/64Ki units. Long detail больше16KiB больше не обрывает поиск; архив/выданный detail не усекаются. Нормализация остаётся whole-field, с cancellation перед/после ICU, без обещания мгновенного прерывания одного вызова или streaming peak RAM.

Page search/render перенесён в tokio spawn_blocking; outer async worker только ждёт результат и ставит Qt callback. JoinError преобразуется в видимую ошибку, report_loading освобождается прежним callback, pending/latest и generation/cancellation guards сохранены. Qt QObject не захватывается blocking closure.

175 workspace tests PASS: >100KiB detail, Unicode match после старого16KiB порога и в конце строки, точный неизменённый detail, no-match/cancellation, независимые short-key/report budgets и >64MiB refusal. Build/fmt/реестр1865 без duplicates PASS. Actual103-source GUI narrow/reduced-motion PASS с search/competing queries/no-match/clear/full export/error/retry/show-folder/reset после переноса на blocking pool. HICS checkout чистый; установка/default handlers не менялись. Потоковая нормализация, per-field cooperative interrupt, bounded peakRAM/page bytes/latency, persistent all-job history и остальные требования остаются открытыми; REQ-OPS-142 partial.

Финальный strict Clippy workspace/all-targets/all-features с -D warnings PASS после изменения ICU bridge и blocking worker; предупреждений нет.

## Загрузка явно сохранённого Copy To отчёта после перезапуска (27.11.2026)

В журнал операций добавлена команда «Загрузить сохранённый отчёт», доступная при отсутствии current report. Она читает fixed last-copy-report.json, а не запускает копирование/replay/Undo. После загрузки доступны прежние summary/results/problems/search/detail/export/show-folder; статус объясняет, что snapshot может относиться к предыдущему запуску. Сохранение по-прежнему явное, поэтому slot может быть старше последнего задания. Это не persistent all-job history.

Чтение/parse/validation/indexing идут в spawn_blocking; loading state ограничивает повторные запросы, отсутствие slot нейтрально, malformed/permission/version/counter errors видимы и допускают retry без изменения файла. Existing current report/busy/save не заменяются. Task serial исключает поздний restore после начала новой copy; progress snapshot не получает исторические данные. Worker владеет данными, Qt queue не удерживает уничтоженный QObject.

Directory fd открывается O_DIRECTORY|O_NOFOLLOW, проверяются euid/private mode; leaf через openat O_NOFOLLOW|O_NONBLOCK|O_CLOEXEC, затем regular/owner/private fstat. FIFO не ждёт writer. Metadata size и take64MiB+1 ограничивают чтение. Валидируются format/version/resultsComplete, <=10000 unique canonical local requested URI, results subset без дублей, outcome/text/optional typed metadata, terminal phase и counters по records. QML получает sanitized summary. Ancestor symlink containment/подлинность файла/конкурентные изменения same-user не обещаны; диагностический JSON не authoritative journal.

178 workspace tests PASS: raw/LF/cancelled/unprocessed roundtrip; malformed/version/counter/status/URI/flag rejection без переписывания; permissions/directory/leaf symlink, FIFO и sparse>64MiB отказ. Build/strict Clippy all-targets/all-features/fmt/Qt6 QML parse/Python syntax PASS,1865 normative definitions без duplicates. Normal и103-source narrow/reduced-motion GUI PASS: первый process выполняет copy/KeepBoth/full export, второй новый process нажимает journal→load→report→results и проверяет total/page. JSON/journal byte snapshots подтверждают отсутствие мутаций при restore. Narrow restored frame просмотрен; обнаруженная тёмная placeholder исправлена явным HICS onSurfaceVariant token. Финальные178 tests/build/strict Clippy и103-source двухпроцессный GUI после исправления placeholder и superseded-restore status PASS; итоговый кадр с читаемой подсказкой просмотрен.

Открыты all-job history/произвольный import/migration, автоматическое durable хранение всех terminal outcomes, streaming parse/normalization/peakRAM/page bytes/latency, full locale/Orca/hardware/crash matrix и остальная спецификация. REQ-OPS-142 partial. Установка/default handlers и checkout HICS не менялись. Детали — implementation/COPY_REPORTS.md.

## Ограничение summary transport и GUI retry повреждённого отчёта (27.11.2026)

Для загружаемого отчёта причина terminal summary проецируется максимум4096 Unicode scalars плюс явный marker полного JSON; errorTruncated отражает сокращение. Полная archive.summary.error сохраняется без изменений. Даже6x JSON escaping управляющих символов удерживает короткий transport<30KiB; длинные detail/page bytes остаются отдельным открытым бюджетом. Rust boundary tests включают NUL, multibyte Unicode, exact4096 и сохранность исходной причины.

179 workspace tests PASS; build/fmt/Python syntax и реестр1865 без duplicate definitions PASS. GUI normal и103-source narrow/reduced-motion PASS: реальный copy/export, новый process restore, ещё один process с malformed JSON показывает error/empty report/доступный retry, после ремонта только private fixture actual click загружает records в том же process. Journal bytes до/после совпадают; полный saved report восстановлен exactly fixture bytes. Production loader не исправляет файл. Narrow error frame просмотрен: причина и retry/close доступны без выхода за границы.

Это укрепление existing latest saved slot, а не all-job history. Streaming/page-byte/RAM/latency, полная persistent history, все остальные операции и исходная1865+VIS спецификация остаются открытыми. REQ-OPS-142 partial; установка/default handlers не менялись, checkout HICS чистый. Детали — implementation/COPY_REPORTS.md.

Финальный strict Clippy workspace/all-targets/all-features с -D warnings PASS; предупреждений нет.

## Итеративный план рекурсивного копирования и guarded listing (27.11.2026)

Добавлен read-only hics-fm-ops::plan_tree, а не альтернативный copy engine. Root/child directory observations проверяются NoFollow stat и новым ListOptions.expected_directory: LocalBackend сверяет именно opened fd до выдачи rows, с O_NOFOLLOW и защитой от trailing-slash leaf symlink. Default navigation behavior не изменён. Итеративный Work stack выдаёт CreateDirectory → files/special/link entries → subdirectories → FinalizeDirectory; сохраняет исходный directory StatxLike, raw names/URI и hardlink groups(device,inode,birth). Directory visited(dev,inode) выявляет repeated alias/cycle. Ни links, ни special, ни hidden не теряются молча.

Explicit entries/URI-byte/depth budgets отказывают без partial executable plan; unknown size даёт logical_bytes=None. Это не filesystem snapshot/space reservation/ancestor containment. Каждый будущий mutation обязан ещё проверить captured source/target parent; metadata/xattr/ACL/hardlink executor и whole-job journal ещё нужны. Full-path URI backend не доказывает работу на реальной глубине10000, несмотря на iterative depth limit; компактный descriptor-relative traversal остаётся требованием.

copy_step gates стоят на consumer boundaries, local producer использует blocking_copy_step перед open/getdents/entry/EOF, pause не оставляет его читающим бесконтрольно. Уже идущий syscall не прерывается; parked worker не означает aggregate job acknowledgement. После batch consumer yield_now сохраняет fairness. EOF/generation/name uniqueness/identity обязательны; ошибки/Drop используют owned stream cancellation.

184 workspace tests PASS. Реальное дерево с raw FF/LF/hidden/hardlink/nested-empty/link-outside/self-link/UNIX socket проверяет observations/order/nontraversal; guarded listing rejects replacement/leaf/trailing slash до rows; default link navigation сохранена. Реальные200 уровней без Rust recursion, budget refusal/pause/resume/cancel; faults cycle/duplicate/missing identity/stale generation/no EOF/worker error. Отдельный producer pause тест ждёт acknowledgement без sleep, проверяет отсутствие batch до resume и освобождение при cancel/close. Первоначальный test compile отказал на missing crate doc; добавлен doc, итоговый workspace run PASS.

Build/strict Clippy all-targets/all-features/fmt/Python syntax PASS без warnings;1865 normative definitions без duplicates. Narrow GUI regression сначала дважды отказала при restored-report stage4: diagnostic показал loaded status при уже закрытом popup и пустой page. Private probe кликал footer до layout polish после открывания restored summary. Добавлен rendered grabToImage-ready barrier перед координатным click и stage diagnostics, без sleep. После исправления прошли narrow3-source и103-source copy/report/save/restart-load/error-retry/results; journal/source/data preservation сохранены. Это исправление fixture, не объявление нового production tree UI. Итоговый summary frame просмотрен.

Copy To **ещё не копирует папки**. Следующие обязательные части: journaled tree executor, target-parent mkdir preconditions, directory metadata/hardlinks/symlinks, self/descendant target detection, recursive conflict/progress/reports/Undo/resume и вся остальная спецификация. REQ-OPS-025 partial; scope1865+VIS не сокращён. Установка/default handlers не менялись; checkout HICS чистый. Детали — implementation/TREE_COPY.md.

## Guarded journaled mkdir для будущего tree executor (27.11.2026)

Добавлены Mutation::MkdirChecked и VFS mkdir_checked без implicit unchecked fallback. LocalBackend сверяет statx удерживаемого parent fd с captured device/inode/known birth/mount до mkdirat, соблюдает pause/cancel boundary и no-clobber/single-component policy. После publication child открывается NoFollow относительно того же parent, наблюдается identity, child и parent fsync выполняются без отмены результата уже созданной записи. Любая postpublication ошибка — Published, не обычный abort/rollback. Legacy Mkdir оставлен совместимым; он не объявлен hardened tree step.

Optional Begin v1 mkdir policy сохраняет mode/parent identity/session mount/strict durability. Journal валидирует kind/mode/birth nanoseconds и поддерживаемую durability до append; None читает legacy records без новой политики. Recovery JSON включает policy. Engine независимо от поздней cancellation проверяет directory type/identity по requested target; mismatch/disappearance оставляет pending/reconciliation без ложного Commit/Abort. Receipt.created_directory сохраняет full LocalIdentity для следующего child precondition, а не ослабляет его до ObjectIdentity без mount. Это наблюдения, не owned FD/deletion/resume authority; same-user mkdir→open replacement gap и ancestor containment остаются ограничениями.

189 workspace tests PASS: actual raw/permissions/no-clobber/wrong-parent/symlink refusal; parent fd pinned при rename во время pause, replacement sentinel не затронут; nested child создан с full receipt parent condition; exact Begin policy/Step/Commit/reopen; invalid policy/legacy deserialize; injected postpublication replacement/Published EINVAL → Pending с policy, late cancel → Commit, Unsupported → no unchecked fallback. Первоначальная policy test fixture не создала journal parent и получила ENOENT; исправлена fixture, полный набор повторён успешно. Новых runtime/dev dependencies в результате нет.

Final build/strict Clippy all-targets/all-features/fmt PASS без warnings;1865 normative definitions без duplicates. Narrow reduced-motion103-source GUI regression PASS после последней правки Receipt: real copy/KeepBoth/export, restart saved-report load и malformed/error/retry; journal/source preservation сохранены. Existing GUI mkdir/rename legacy semantics не переключены без captured-parent UI observation. Установка/default handlers не менялись; checkout HICS чистый.

Полное выполнение TreePlan ещё не подключено. Directory metadata/hardlink/symlink mutations, descendant/alias target checks, conflict tree merge/progress/aggregate report/Undo/resume и вся остальная1865+VIS спецификация остаются открытыми. REQ-OPS-003 partial. Детали — implementation/TREE_COPY.md.

## Journaled hardlink для сохранения copied inode group (27.11.2026)

Добавлены VFS hard_link и Mutation::Hardlink: captured regular source/target-parent identities, pinned O_PATH|O_NOFOLLOW source, trusted procfs fd linkat с no-clobber target под held parent fd. Перед syscall — cooperative pause/cancel и fresh source-name check; подмена source pathname после проверки не переключает ссылку на victim inode. После publication inode+parent fsync и target identity check не маскируются late cancellation; ошибки становятся Published. Byte-copy fallback отсутствует. Существующие directories/source symlinks/special не используются как regular group member.

Journal v1 расширен kind=hardlink и required policy(parent identity/session mounts/strict durability)+source observation; invalid kind/missing policy/observation/durability/birth отклоняются. Recovery JSON сохраняет policy; QML показывает «Жёсткая ссылка». Engine проверяет source до Begin, target после backend result, требует одной inode; Commit=1 item/0 transferred bytes, mismatch/Published → Pending без ложного Commit/Abort. Старые record kinds совместимы. EMLINK добавлен в known prepublication errno classification, без claims remote exactly-once.

196 workspace tests PASS: actual CopyFile(original hardlink group leader)→Hardlink(first COPIED URI) даёт одну НОВУЮ inode для двух copied names, отличную от source inode; original nlink остаётся2. Проверены raw FF/LF, payload/inode/nlink, all existing target no-clobber, source symlink refusal, changed source/parent, pause/resume/cancel; deterministic private before-link hook заменяет pathname после проверки и подтверждает сохранность victim и ссылку на retained selected inode. Engine tests покрывают exact policy/Commit/reopen, no Begin при source mismatch, invalid policy/kind/observation, postpublication replacement/Published EINVAL pending recovery, late cancel Commit, Unsupported без alternate copy.

Build/strict Clippy all-targets/all-features/fmt/Qt6 QML parse/Python syntax PASS;1865 definitions без duplicates. Narrow reduced-motion GUI hardlink pending fixture: показывает новый kind, pointer→keyboard review, original history/source nlink/target absence сохранены, после review разрешён ordinary mkdir. Первый fixture click215 был ниже viewport: private probe теперь scrolls to review button и ждёт rendered frame, не меняя production layout. Затем исправлен NameError нового Python assertion (records читались до определения); финальный весь fixture PASS. Legacy normal review и103-source copy/report/export/restart-load/error-retry GUI PASS. Scroll-ready recovery frame просмотрен; действия доступны. UI synthetic journal fixture не выдаётся за естественный crash; native hardlink/data tests реальные.

Полный TreePlan executor/default GUI group copy ещё не включён. Strict link требует procfs/readable source; unreadable copied-file mode000 требует retained fd/deferred final metadata, без скрытого chmod или распада группы. Directory metadata/symlink policy/self-descendant checks/aggregate progress/report/Undo/resume, remote/NFS/hardware/crash matrix и остальная1865+VIS спецификация открыты. REQ-OPS-025/META-097/OPS-003 partial. Установка/default handlers не менялись; checkout HICS чистый. Детали и первичный link(2) reference — implementation/TREE_COPY.md.

## Post-order метаданные каталогов, access/default ACL и journaled finalization (27.11.2026)

Добавлены DirectoryMetadataOptions/Receipt, VFS set_directory_metadata и Mutation::DirectoryMetadata для существующего captured target directory после его детей. Options фиксируют initial source mode/atime/mtime, source ctime и full source/target identities; from_source использует только preservation flags CopyFileOptions. Source/target NoFollow fd checks, source ctime до/после bounded Snapshot чтения и после pause защищают от известной подмены/изменения. Own enumeration atime не заменяет initial snapshot. Owner/group этим API не копируются; source==target inode отклоняется.

Snapshot переиспользует mature libacl: access+default ACL для каталогов через owned-fd procfs path. Empty default ACL удаляет inherited target default, не разбирается как raw xattr и не меняет ACL существующих детей. Directory ordering: non-ACL xattrs → default ACL → source access ACL → final mode → initial times → optional strict fsync → exact observation. Это предотвращает раннее unmask inherited named ACL через chmod; regular unlinked-file staging сохраняет прежний порядок. Изменения идут по удерживаемому fd, не по повторно разрешаемому target path. Не обещаны filesystem-wide snapshot/atomic multi-syscall metadata/ancestor containment.

После первой возможной записи любая ошибка/cancel становится Published/uncertain, без заявления rollback и без удаления target. Общий Published message теперь говорит completion OR durability uncertainty, корректно и для partial metadata. Source ACL loss не превращается в xattr warning. Engine target mode/time/type/id проверяются независимо от late cancel. New journal kind/policy валидируют source observation, captured target/session mounts/ctime/mode/times/flags; policy boxed, чтобы не раздувать остальные EventKind variants, JSON прозрачен. StepDone.created=None (это не новая запись), Commit1 item/0 transferred bytes. Политика не содержит старые target metadata values для per-operation Undo; automated replay не добавлен. Recovery/warnings имеют отдельный kind и HICS подписи; directory warnings не называются data copy.

204 workspace tests PASS: actual populated-directory mode/nanosecond times/user xattr/named access+default ACL, original atime after readdir, empty default removal при non-ACL xattrs off, существующий child ACL неизменен; source ctime change/target replacement/symlink/invalid bounds/pause/resume/cancel preserve victim. After-mode hook подтверждает changed mode при Published cancel; injected attr failure доказывает отсутствие раннего source-ACL grant. Engine mkdir→copy child→directory metadata восстанавливает времена после наполнения, exact intent/receipt/reopen и no false created entry. Injected target identity/mode change/Published EINVAL/denied warnings дают Pending, late cancel и allowed warnings дают Commit; policy invalid kind/mode/ACL/time/source отклоняется.

Final build/strict Clippy workspace/all-targets/all-features с -D warnings/fmt/Qt6 QML parse/Python syntax PASS;1865 definitions без duplicates. Clippy сначала выявил large EventKind variant и nonminimal bool; policy перенесена в Box, condition упрощён, затем весь набор повторён. Narrow reduced-motion pending-metadata review и committed metadata-warning UI PASS: synthetic records не переприменяют attrs к target, mode/ctime/child bytes сохранены, actual pointer/keyboard review и warning wheel scrolling проверены. Legacy warning GUI и103-source copy/KeepBoth/report/export/restart/error-retry regression PASS. Pending/warning кадры просмотрены; long headings wrap и используют прежние HICS fonts/surfaces/animations. GUI journal fixtures synthetic, native metadata tests actual filesystem/libacl; это не natural crash или hardware durability acceptance.

Full TreePlan execution/default directory-copy UI ещё не подключены. Нужны symlink policy, grouped executor/progress/report, descendant/alias target rejection, retained-FD/unreadable-file hardlink groups, Undo/resume/old metadata storage, full ACL editor/hint, timestamp precision/capability/hardware/remote/crash matrix и вся остальная1865+VIS спецификация. OPS-024/META-056/OPS-003 partial. Установка/default handlers не менялись; HICS checkout чистый. Детали и primary libacl references — implementation/TREE_COPY.md.


### Буквальное копирование символических ссылок — backend и журнал

Добавлены VFS/engine CopySymlink, обязательная typed journal policy, recovery data и отдельные подписи операции/предупреждений в QML. Закреплённый O_PATH источник читается без перехода к referent; сохраняются raw link bytes и выбранные времена/xattr, существующий target не заменяется. Ошибки после публикации остаются Pending для reconciliation. Детали, ограничения procfs/durability и тесты — `implementation/TREE_COPY.md`, раздел «Копирование символической ссылки как отдельного объекта».

Проверки: 213 workspace tests PASS; offline locked workspace build PASS; Clippy всех targets с `-D warnings` PASS. GUI gate нового вида журнала выполнен на synthetic pending/warning fixtures в narrow/reduced-motion режиме; это не native crash acceptance. Общий TreePlan executor, копирование каталогов/ссылок через GUI, групповые progress/report/Undo/resume и полное соответствие спецификации остаются открытыми. Установка/default handlers не менялись; HICS checkout чистый.


### GUI-проверка журнала CopySymlink

`scripts/gui-smoke.py` поддерживает `HICS_FM_SMOKE_SYMLINK_COPY=1` отдельно для `--journal-fixture gui-reviewed` и `warnings`. Fixtures находятся вне отображаемого HOME; политики и observations используют lstat ссылок, не stat referent. Проверка через настоящий QML root подтверждает сохранение исходных link bytes, отсутствие создания pending target, сохранение completed link и неизменность mode/ctime/atime/mtime/payload referent. Существующий prefix журнала сохраняется, subsequent mkdir проходит с реальными begin/step/terminal records. Длинные заголовки pending операций получили перенос строк.

Оба сценария PASS после rebuild; кадры pending/warnings просмотрены. Legacy regular-file warning fixture также PASS, QML parser и requirement index (1865, без дубликатов) PASS. GUI использует offscreen/software и synthetic journal records: нативная платформа, реальный crash, полная визуальная/анимационная матрица и полный TreePlan executor остаются открытыми.


### Проверка назначения TreePlan перед рекурсивным копированием

Добавлены `TreePlan::check_destination` и VFS/local `check_tree_destination`: read-only bounded O_PATH/openat ancestry, проверка expected parent, сравнение со всеми captured directory dev/inode источника, повторная pathname identity проверка перед возвратом. Self/descendant/symlink alias отклоняются; sibling с похожим именем разрешён. Unsupported backend не выдаёт фиктивный успех. Проверка не является namespace lease; concurrent rename/mount после неё требуют execution-time revalidation. Общий executor и GUI пока не вызывают gate: REQ-OPS-026 partial.

215 workspace tests PASS; расширенный TreePlan suite (5 tests) и ancestry integration (2 tests) повторно PASS. Strict all-target Clippy PASS после исправления unwrap в новых test helpers; первоначальный Clippy отказ не считается успехом. Requirement index1865/0 duplicates PASS. Privileged bind mount/chroot/namespace/race matrix не проверена. HICS checkout чистый; установка/default handlers не менялись. Подробности и primary open(2) reference — `implementation/TREE_COPY.md`.


### Последовательное рекурсивное исполнение TreePlan в backend

`OperationEngine::copy_tree` валидирует полный план до создания первого объекта, выполняет его через существующие journaled mutations и повторяет destination ancestry + captured parent/source checks перед каждым шагом. MkdirChecked receipts задают identities родителей, hardlink группы используют новую скопированную inode, DirectoryMetadata завершает каталоги post-order. TreeCopyError сохраняет successful receipts и исходный OperationError; автоматического rollback/cleanup нет. GUI и групповой durable lifecycle пока не подключены. Подробности и текущие ограничения — TREE_COPY.md.

Проверки: 218 workspace tests PASS; расширенный tree_execute suite (3 actual filesystem tests) повторно PASS после budgets/order/cancel refinements; offline locked workspace build и strict all-target Clippy PASS. Requirement index1865/0 duplicates PASS. Тесты проверяют nested/empty/raw/symlink/hardlink/mode/journal reopen, no-clobber/self/order/cancel отказ и retained partial outcomes при source replacement. Source snapshot, special files, unreadable hardlink FD, grouped progress/report/Undo/resume, conflict merge, prepared ancestry performance и native FS/metadata/race/crash matrix ещё открыты. HICS checkout чистый, установка/default handlers не менялись.


### Рекурсивное копирование и буквальные ссылки в «Копировать в…»

CopyJob preflight теперь строит TreePlan для каждого выбранного каталога, с общим budget100000 tree entries/16 MiB URI и учётом вложенных regular files в conservative space estimate. Подготовка использует новый borrowed-backend plan_tree_ref, execution — существующий OperationEngine::copy_tree. Отдельные symlink используют CopySymlink; hardlink topology внутри дерева сохраняется. Общий naming helper реализует no-clobber/keep-both для файлов, ссылок и directory roots, retry дерева разрешён только до первого committed step. Отдельно выбранные hardlink groups/special files всё ещё не поддержаны.

Report сохраняет все completedSteps, агрегированные metadata warnings и подтверждённые bytes; partial failure/cancel явно сообщает о созданной части дерева и вызывает destination refresh даже при copied=0. Page renderer не клонирует огромный steps array: показывает25 steps/count, полный export сохраняет всё; поиск охватывает все шаги с отменой. Report loader валидирует steps/URI/ID и общий budget200000. Подробный живой tree progress пока отсутствует: QML сообщает о копировании дерева, без ложного ETA/процента последнего файла. Использованы прежние Theme/Styled surfaces/motion; новых визуальных primitives нет.

DestinationInsideSource — отдельный typed VfsError с русским UI сообщением; EEXIST теперь говорит «объект», поскольку target может быть папкой/ссылкой. В narrow режиме сокращено вступительное пояснение, чтобы folder picker оставался видимым: первый GUI gate обнаружил вытесненный длинным текстом ряд, исправление проверено повторным pointer-сценарием.

Проверки: 221 workspace tests PASS, offline locked workspace build и strict all-target Clippy PASS после итогового typed-error изменения. Actual filesystem batch tests: recursive/link keep-both, hardlink identity, literal broken links, full report save/load; source replacement показывает retained partial root/steps/detail/refresh. Report page cap25 и поиск по шагу99 из100 PASS. GUI COPY_TREE PASS в normal и narrow/reduced-motion; private captured directory/link sources добавлены test-only snapshot injection, затем настоящий QML picker/start/retry и actual filesystem/journal assertions (это не native selection/crash acceptance). 103-source keep-both/report/export/restart/error-retry regression PASS. Кадры picker/result просмотрены; QML parser и requirement index1865/0 duplicates PASS.

Открыто: detailed live tree progress, complete step pagination в GUI, grouped durable lifecycle/Undo/resume, merge/replace, отдельные hardlink selections, unreadable group FD, special entries, efficient shared ancestry policy, полная native FS/metadata/race/crash/power-loss/visual matrix и остальная спецификация. HICS checkout чистый; установка/default handlers не менялись. Детали — COPY_UI.md/TREE_COPY.md; README и requirement evidence обновлены, статусы затронутых требований остаются partial.

## SDF-мембрана HICS (BlobGroup) и полный набор токенов (27.11.2026, dpfm)

Портирован механизм блобов оболочки (`shell/plugin/src/Hyprstack/Blobs`) в крейт `hics-fm-qt` как модуль `Hics.Blobs`: `BlobGroup` (общий цвет, smoothing, тень), `BlobShape` (скруглённый прямоугольник с независимыми радиусами углов) и `BlobInvertedRect` (рамка с вырезом для popup-мембран). Шейдеры `dpfm_blob.{vert,frag}` скопированы из HICS и скомпилированы `qsb` при сборке; умолчательный бюджет — 16 прямоугольников на группу.

Важное отличие от HICS-оригинала: Qt 6.12 batch-рендерер всегда инициализирует материал батчабельным вариантом вершинного шейдера, поэтому шейдер компилируется с `--batchable` (без этого материал молча не рисует). Uniform-блок заполняется только в пределах реального размера буфера (Qt берёт его из рефлексии шейдера), лишние прямоугольники отбрасываются — запись за границу буфера ранее приводила к повреждению кучи.

Без шейдера (программный растеризатор) мембрана деградирует до `QSGSimpleRectNode` с тем же цветом, как и требует VIS-188; hit testing и раскладка не меняются.

Оформление: `Theme.qml` дополнен полным набором токенов HICS — spacing/rounding/padding (4…48), размеры шрифтов, все кривые движения (`standard`, `emphasized`, `fast/default/slow spatial/effects`) и длительности; радиус мембраны 28 (`blobLargeRadius`).

Проверено: `HICS_FM_SMOKE_BLOB` рендерит фикстуру через настоящий шейдер (surfaceless EGL + OpenGL RHI) и проверяет пиксели — плита залита, два острова на месте, внешний угол скруглён, ниже фигур ничего не рисуется; на программном растеризаторе прогон честно сообщает `BLOB RENDERER: no shader path` и сохраняет кадр. Регрессия: 221 тест, строгий Clippy, GUI-smoke NAV/SELECTION/VIEWS PASS.

## Motion-паспорта и мембрана в меню (27.11.2026, dpfm)

Введён singleton `Motion` (`qml/Hics/Files/Motion.qml`) — единственная точка, где живут тайминги. Он реализует паспорта M01–M12 из `docs/DESIGN_REQUIREMENTS.md` §19.1: для каждого зафиксированы свойства, профиль (HICS-кривая и длительность) и поведение при reduced motion. Компоненты берут значения только оттуда (`Motion.hoverDuration`, `Motion.popupEffectsCurve`, …), поэтому reduced motion обнуляет все анимации сразу и без «зависшей» геометрии (VIS-171/172/174/181).

`scripts/check-motion.py` — статический контроль: любая анимация (`NumberAnimation`, `Behavior on …` и т.п.) с литеральной длительностью или прямой ссылкой `Theme.*Duration`/`Theme.*Curve` роняет проверку. Проверено негативным тестом: искусственно испорченный `RiskDialog.qml` даёт нарушение, восстановленный файл проходит.

Мембрана применена к реальным поверхностям: новый `HicsMenu.qml` (плита на `HicsBlob` + `BlobShape`, M03 открытие/закрытие) заменил обычные `Menu` в контекстном меню файлов и в четырёх меню панели (выделение, вид, сортировка, места). Дублирующий `background`/`enter`/`exit` из этих меню удалён.

Проверено: `check-motion.py` PASS (18 QML-файлов), регрессия NAV/SELECTION/VIEWS в обычном и `HICS_FM_REDUCED_MOTION=1` режимах PASS, узкий reduced-motion COPY_JOB PASS; 221 тест и строгий Clippy без изменений. Сквозной кадр меню с мембраной в синтетической пробе получить не удалось: popup в первый кадр попадает в закрывающийся путь, поэтому визуальная приёмка меню пока отмечается как невыполненная (проба `scripts/menu-shot.py` сохранена для ручного запуска).

## Корзина по trash-spec 1.0 (27.11.2026, dpfm)

Добавлен `crates/hics-fm-backend-local/src/trash.rs`: `trash`, `list`, `restore`, `purge`, разбор и запись `.trashinfo` по freedesktop trash-spec 1.0 (домашняя корзина `$XDG_DATA_HOME/Trash`, per-mount `.Trash/$uid`/`.Trash-$uid` с проверкой владельца и прав, percent-encoded `Path`, `DeletionDate` в локальном времени, режим `0600`, `O_NOFOLLOW`). Имя объекта сохраняется целиком, `.trashinfo` получает суффикс; коллизии разрешаются уникальным именем. Восстановление отказывается молча переименовывать при занятом исходном пути (REQ-OPS-065). Битые и «обходящие» записи возвращаются как проблемы списка, а не пропускаются.

Найдена и исправлена ошибка: `Path::with_extension("trashinfo")` заменял расширение объекта, из-за чего `report.txt` превращался в `report` и восстановление искало несуществующий файл.

Ограничения: кросс-томная отправка (copy+delete) не реализована; UI-срез (Delete → корзина, диалог очистки, восстановление) ещё не сделан; обнаружение immutable-файлов (`EPERM` + `FS_IMMUTABLE_FL`) и отдельные сообщения для него не реализованы. Подробности — `docs/implementation/TRASH.md`.

Проверено: 10 интеграционных тестов на реальных временных ФС (спека `.trashinfo`, percent-encoding и round-trip точных байтов, уникальные имена, битые записи, отказ при отсутствующем/занятом пути, восстановление, безвозвратное удаление каталога); 231 тест в workspace, строгий Clippy без предупреждений.

## Удаление через UI: Delete → корзина, Shift+Delete → подтверждение (27.11.2026, dpfm)

`FolderModel.trashSelection()` подключён к клавише Delete и к пункту контекстного меню «Переместить в корзину»: выделение переносится асинхронно на Rust runtime (блокирующие вызовы — в blocking pool), модель публикует `trashing`/`trashTotal`/`trashDone`/`trashError` и перечитывает каталог только после завершения пакета. Клавиша `cancelTrash()` прерывает очередь, уже перенесённые объекты остаются в корзине.

Безвозвратное удаление доступно только через Shift+Delete или пункт «Удалить безвозвратно…» и требует явного подтверждения в `PermanentDeleteDialog`: перечислены объекты, прямо сказано, что корзина обходится, фокус по умолчанию на «Отмене», а сама модель отказывает в удалении папок (`deleteSelectionPermanently`), пока нет журналируемого удаления дерева. Ошибки операций (нет прав, только чтение, занят, другая ФС) показываются баннером.

Проверено: новая GUI-проба `HICS_FM_SMOKE_TRASH` проходит полный сценарий на настоящих файлах — Delete переносит файл в корзину (проверяются `Trash/files/file2.txt` и `Trash/info/file2.txt.trashinfo` с корректным `Path`), Shift+Delete открывает диалог, до нажатия кнопки ничего не удаляется, после подтверждения файл исчезает, папка и остальные объекты не тронуты. Прогон PASS в обычном и в узком reduced-motion режимах; 231 тест, строгий Clippy, motion-контроль PASS.

## Панель корзины (27.11.2026, dpfm)

Добавлен `TrashModel` (Rust/CXX-Qt) и `TrashPanel.qml`: список корзины с исходными путями и временем удаления, восстановление по одному, восстановление под новым именем при занятом пути (отдельный диалог, REQ-OPS-065), удаление одной записи, «Очистить корзину…» с двойным подтверждением в отдельной опасной кнопке (REQ-OPS-064). Всё файловое I/O выполняется в blocking pool, Qt получает готовый JSON-снимок; повторный запрос отменяется флагом `busy`.

Проверено: три интеграционных теста на реальной корзине — список и восстановление двух объектов, отказ от молчаливого переименования при занятом пути, удаление по одному и очистка до пустого `files/`; 236 тестов в workspace, строгий Clippy, motion-контроль PASS, GUI-проба Delete/Shift+Delete и регрессия NAV/SELECTION/VIEWS PASS.

Ограничение: сквозная GUI-проба панели в этой итерации не доведена — состояние `stage 10` застаивается из-за того, что модель перечитывает каталог асинхронно; поведение панели подтверждено Rust-тестами и общим regression-прогоном, но не пиксельной проверкой открытой панели. Кросс-томная отправка в корзину остаётся нереализованной.

## Перемещение (27.11.2026, dpfm)

`crates/hics-fm-backend-local/src/move_entry.rs`: `renameat2(RENAME_NOREPLACE)` на одной файловой системе; на разных — копирование, проверка размера, затем удаление источника (REQ-OPS-041). `EXDEV` — единственный признак, включающий копирование. Непустые каталоги между ФС отвергаются до изменений. Занятый источник (`EBUSY`/`ETXTBSY`) остаётся на месте, операция возвращается как `Published` — то есть частичный результат, а не откат. Интерфейс: `MoveDialog.qml` с отдельной `FolderModel`, `Ctrl+X`, пункт меню «Переместить в…» и кнопка панели; `FolderModel.moveSelectionTo` принимает URI или путь.

Проверено тогда: 6 интеграционных тестов на реальных ФС (включая межФС `/tmp`→`/dev/shm`), GUI-проба `HICS_FM_SMOKE_MOVE` PASS. Подробности — `docs/implementation/MOVE.md`.

## Аудит корзины: устранённые дефекты и проверка (28.11.2026)

Аудит нашёл дефекты в корзине; все исправлены и **проверены тестами на реальных ФС**:

| Находка | Исправление | Проверка |
|---|---|---|
| Имя `...trashinfo` давало объект `..` → `purge` удалял соседнее содержимое корзины | `valid_object_name`: пустое, `.`, `..`, `/`, NUL отвергаются до любых действий; удаление через дескриптор `files/` (`sys::metadata_at` + `unlinkat`) | `purge_of_a_forged_dot_entry_cannot_escape_files` — **падает на старом коде**, проходит на новом |
| `restore` проверял занятость и затем использовал обычный `rename` (перезапись) | `rename_noreplace` (`renameat2(RENAME_NOREPLACE)`); при `EEXIST` — понятный отказ | `restore_never_overwrites_an_object_created_after_the_occupied_check` |
| `trash` мог перезаписать объект, появившийся между поиском имени и перемещением | `claim_name` с `O_EXCL`, перемещение через `rename_noreplace` | `the_move_into_files_uses_rename_noreplace` — **падает при подмене на `fs::rename`** |
| Безвозвратное удаление записи из корзины без подтверждения | `TrashPanel` открывает `trashPurgeConfirm` с именем объекта | GUI-проба корзины |
| `ensure_layout` следовал симлинкам `files/`/`info/` | `create_dir_all`/`set_permissions` только для настоящих каталогов; симлинк отвергается | `ensure_layout_refuses_a_symlinked_files_directory` |
| FIFO вместо `.trashinfo` блокировал, содержимое читалось повторно по pathname | `O_NOFOLLOW|O_NONBLOCK`, `fstat`, проверка regular/одной ссылки/размера, чтение из уже открытого дескриптора | `fifo_trashinfo_is_opened_without_blocking`, `read_info_never_reads_a_non_regular_body` |
| Не-UTF-8 имя сохранялось в корзину, но выпадало из списка | имена — `OsString` на всём пути, `index_of` по байтам, отображение не используется как идентификатор | `non_utf8_object_name_survives_trash_list_restore_and_purge` |

Дополнительно исправлено: `trash()` делал `lstat` по ненормализованному пути, поэтому `/a/b/../file.txt` ошибочно давал «не найдено»; корневой путь теперь нормализуется **до** проверки, а симлинк-лист не разворачивается.

Тесты, которые осознанно не заявляют атомарность «по чёрному ящику»: гонку внутри одного вызова `trash()`/`restore()` нельзя воспроизвести детерминированно, поэтому гарантия закреплена проверкой исходника (никакого `fs::rename` в пути перемещения) — это слабее поведенческого теста и так и названо.

Проверено: **292 теста** в workspace, строгий Clippy по всем targets, GUI-пробы NAV/SELECTION/VIEWS, корзины (Delete → корзина, Shift+Delete → подтверждение) и перемещения — PASS. Тестовые песочницы теперь удаляют себя сами: раньше прогоны оставляли каталоги в `/tmp` и в итоге заполнили 16 ГБ tmpfs.

Обновление: перечисленные ограничения с тех пор закрыты — панель показывает все видимые корзины, `directorysizes` ведётся (Trash spec §7), межФС-отправка в домашнюю корзину реализована для регулярных файлов (failsafe §5). Остаётся: безвозвратное удаление папок из основного вида и межФС-копирование каталогов в корзину.

## Интернационализация, RTL и реестр требований (28.11.2026, dpfm)

Исходный язык строк переведён на английский (§4.9), русский вынесен в каталог.
Реализовано и проверено: коды сообщений вместо строк в Rust (`cpp/messages.cpp` переводит),
множественные формы `%n` с тремя русскими формами, размеры через `QLocale::formattedDataSize`
(SI по умолчанию, точные байты в свойствах), относительное время по порогам §4.3,
изоляты bidi (`FSI…PDI` для имён, `LRI…PDI` для путей), зеркалирование раскладки в RTL
с исключениями для путей и строк списка, обрезка по графемным кластерам с шириной из
`TextMetrics`, псевдолокаль, которая не попадает в релиз.

Проверки, которых раньше не было: `scripts/check-translations.py` (глоссарий, формы,
склейки), `scripts/make-pseudolocale.py`, `scripts/check-requirements.py` (запрещает
статус `met` без доказательств), пробы `HICS_FM_SMOKE_LANGUAGE`, `HICS_FM_SMOKE_RTL`,
`HICS_FM_SMOKE_TRUNCATE`.

**Реестр**: 37 требований переведены в `met` с указанием теста или пробы, 131 — `partial`,
1697 — `unassessed`. Это 2,0 % по реестру — цифра честная, а не утешительная: она отражает
только то, что действительно проверено, а не объём кода.

**Отставание реестра устранено и закреплено**: `scripts/check-requirements.py` падает на
статусе `met` без `verification_evidence` и на неизвестном статусе (проверено подстановкой
обоих дефектов).

Перемещение: рекурсивное межФС-перемещение каталогов, проверка свободного места до
копирования (для файлов и деревьев), сохранение hardlink-групп при переносе дерева.

## Реестр: выбор, сеть и что это значит (28.11.2026, dpfm)

**REQ-SEL** (interaction, 186 требований): модуль `crates/hics-fm-core/src/selection.rs`
реализует семантику выбора; добавлены тесты на правила §3. Реестр: 5 требований в `met`
с именами тестов, остальные остаются `unassessed` — покрытие тестами не равно покрытию
всей семьи.

**REQ-NET** (сеть и удалённые ФС, 136 требований): **не реализовано ничего**. В коде нет
SFTP, SMB, NFS, WebDAV, MTP, GVfs-моста, менеджера соединений и оффлайн-режима —
поиск по `crates/` не находит ни одного упоминания. Все 136 остаются `unassessed`, и это
честная оценка, а не недоработка реестра. Спецификация §17 описывает целую подсистему,
которой в проекте нет.

**REQ-META** (метаданные, 134): частично — xattr/ACL/время сохраняются при копировании
(`copy_metadata`, `directory_metadata`), но теги, комментарии и пользовательские поля не
реализованы.

Итог по реестру: **42 из 1865 (2,3 %)** в `met`, 127 `partial`, 1696 `unassessed`.
Цифра низкая, потому что реестр считает только доказанное, а не написанное.

## Фильтр каталога: базовая реализация (28.11.2026, dpfm)

Спецификация §09 (93 требования) описывает язык запросов, индекс Tantivy, smart folders и
фильтр. **Ничего из этого не было реализовано.** Начата реализация с фильтра — того, что
спецификация называет уровнем 1.

`crates/hics-fm-core/src/filter.rs`: `DirFilter` с явным `MatchMode` (Plain/Glob/Regex/Fuzzy),
регистронезависимым сопоставлением через Unicode-фолдинг, glob-матчером без рекурсии и
сужением уже отфильтрованного набора. 11 тестов, проверенных на дискриминацию: при возврате
авто-детекта по `*` падают два теста.

**Честные ограничения:**
* **Скрытые записи**: фильтр сначала отбрасывает записи, скрытые по правилу show_hidden,
  и только потом сопоставляет — иначе `.cache` попадал в выдачу, потому что модель держит
  его в памяти, но не показывает. Этот дефект нашла проба, а не чтение кода.
* **Regex не реализован**: в офлайн-кэше нет крейта `regex`, а писать свой движок и
  называть его regex — хуже, чем честный отказ. Режим существует и возвращает
  `FilterError::RegexUnavailable`; UI-бар ошибки не подключён.
* Индекс Tantivy, smart folders, `SearchProvider` и фоновый обход (REQ-SEARCH-013/015/020)
  не реализованы вовсе.
* UI-фильтр подключён: `FilterBar.qml` (кнопка «Фильтр», поле, `Aa`, выбор режима,
  `Esc` для сброса), `FolderModel.setFilter/clearFilter`, дебаунс 50 мс по §4.3.
  Проба `HICS_FM_SMOKE_FILTER` проверяет, что игла сужает список, что `*` в режиме Plain
  остаётся литералом, что недоступный regex не обнуляет список и сообщает причину, и что
  сброс восстанавливает прежнее число строк.
* Тест на Unicode-фолдинг **не различает** ошибку в фолдинге иглы: сторона имени фолдится
  тоже, и такие пары маскируют друг друга. Это записано в комментарии к тесту.

Реестр: **47 из 1865 (2,5 %)** в `met`, 128 `partial`, 1690 `unassessed`.

## Язык запросов: парсер (28.11.2026, dpfm)

`crates/hics-fm-core/src/query.rs` реализует грамматику §3.2: термы, `-`-отрицание, `or`/`|`/
неявный `and`, скобки с ограничением глубины 32, кавычки, поля `name/path/ext/mime/content/
tag/type/in` и диапазоны `size:`/`mtime:` (с единицами, `last7d`, даты).

Ошибки несут байтовый span для подсветки (REQ-SEARCH-002) и не паникуют (REQ-SEARCH-003).
Неизвестное поле остаётся термом (REQ-SEARCH-004) — ровно так, как требует спецификация,
потому что люди ищут файлы с двоеточием в имени.

**Найден настоящий баг:** брутфорс-тест на 3-байтовых входах **завис** — парсер крутился на
байте, который не потреблял. Добавлена гарантия прогресса; без неё тест снова виснет
(проверено).

Обновление: `type:` (класс через `EntryClass`), `path:` (подстрока пути) и `in:` (префикс
пути) теперь **применяются по-настоящему** — модель передаёт класс и полный путь.
Проверено модульными тестами и пробой (`type:dir` + `type:file` = все строки).
Остаются распознаваемыми, но не применяемыми: `mime:`, `content:`, `tag:` — этих данных у
записи каталога нет. `size:`/`mtime:` разбираются,
но не применяются. Булев `or` трактуется как разделитель (семантика «все термы»), а не как
дерево выражений.

Реестр: **51 из 1865 (2,7 %)**.

### Применение диапазонов (28.11.2026, dpfm)

`FilterEntry` теперь несёт `size` и `modified`, и фильтр применяет `size:`/`mtime:`
(REQ-SEARCH-002 по существу).

Три дефекта нашли тесты, не чтение:
1. запрос **из одного `size:`** не применялся: в нём нет термов, и ветка «запросная
   синтаксис» не срабатывала;
2. диапазон `1M..10M` разбирался в два условия `==`, то есть «равно и 1 МиБ, и 10 МиБ» —
   не выполнимо ни для одного файла. Теперь два границы без оператора трактуются как
   интервал;
3. запись **без размера** не удовлетворяет `size:>…`, и это намеренно: иначе запрос по
   размеру молча показывал бы всё.

Проверено: 5 модульных тестов на диапазоны и проба `HICS_FM_SMOKE_FILTER`
(`size:>0` — 3 строки, `size:>100M` — 0).
Ограничение: `mtime:` различает «длительность» и «абсолютный момент» по величине
(< 10 лет в секундах), что является эвристикой, а не типами; это записано в коде.

## Быстрый просмотр и семантика выбора (28.11.2026, dpfm)

Добавлен `QuickView.qml`: `Space` показывает предпросмотр записи и **не запускает файл**
(REQ-SEL-015). Просмотр честно говорит, что для этого типа предпросмотра нет, вместо
пустого окна.

**Настоящий дефект нашла проба:** `FileView.currentIndex` был `-1` до первого
взаимодействия с клавиатурой, поэтому `Space` не делал ничего, если пользователь вошёл
в каталог и сразу нажал пробел. Это нарушение REQ-SEL-022 (курсор обязан существовать при
непустом списке). Добавлен `cursorRow` с запасным значением «первая строка».

Тесты семантики выбора: неподвижный anchor при Ctrl-клике (REQ-SEL-019), диапазон по
порядку отображения (REQ-SEL-023), «выделить всё» только по видимым (REQ-SEL-024).
Каждый проверен на дискриминацию подменой реализации.

Реестр: **56 из 1865 (3,0 %)**.

## Состояние вида по каталогам (28.11.2026, dpfm)

`views.json` не существовал: каждый каталог открывался с настройками по умолчанию.
Добавлены `crates/hics-fm-core/src/view_state.rs` (хранилище, наследование, LRU) и
`crates/hics-fm-qt/src/view_store.rs` (путь по XDG, атомарная запись, дебаунс 2 с).

Правила §3.2: состояние по URI (REQ-VIEW-001), наследование от ближайшего предка
(REQ-VIEW-002), скролл как `(EntryId, offset)` (REQ-VIEW-005), лимит 5 000 с вытеснением
LRU и защитой важных мест (REQ-VIEW-004), атомарная запись с дебаунсом (REQ-VIEW-006).

**Настоящий дефект нашла проба:** сортировка не записывалась в состояние — `remember_view`
вызывался только при переключении скрытых файлов. После добавления вызова в путь
завершения сортировки наследование заработало (`field=1 desc=1` в подкаталоге).

Реестр: **61 из 1865 (3,3 %)**.

## Таблица горячих клавиш (28.11.2026, dpfm)

Реестра привязок не было: сочетания жили только в обработчиках QML, и проверить
инварианты спецификации было нечем. Добавлен `crates/hics-fm-core/src/keymap.rs`:
таблица из 24 команд по §7 и валидатор, который находит использование `Meta`
(REQ-KBD-006), `Ctrl+Alt` в основной привязке (REQ-KBD-007), дубли сочетаний и
непереносимую запись (REQ-KBD-004).

Валидатор сразу нашёл одно срабатывание — собственную строку спецификации
`Ctrl+Alt+V` («вставить в папку»); она закреплена тестом как единственное
исключение, а не спрятана.

Добавлены недостающие привязки §7: `Ctrl+K` (фильтр) и `Ctrl+H` (скрытые файлы).
Проба `HICS_FM_SMOKE_KEYS` проверяет обе через производственный путь.

Реестр: **66 из 1865 (3,5 %)**.

## Колонки списка (28.11.2026, dpfm)

Список показывал только имя и тип. Добавлены колонки **размера** и **даты изменения**:

* `UiRow` несёт `size` и `modified`; роли `size`/`modified` отдаются в QML;
* размер берётся из того же прохода `statx`, что и листинг — теперь `stat_all`
  включён всегда, а не только при сортировке по размеру или дате;
* числовая колонка выровнена вправо (REQ-VIEW-035), каталог показывает «—»;
* дата форматируется через `Format.relativeTime` по порогам §4.3, поэтому локаль
  учитывается автоматически (REQ-I18N-014).

Кадр проверен глазами: `6 байты`, `20,00 кБ`, `Только что`, каталог — «—».
Реестр: **68 из 1865 (3,6 %)**.

## Заголовок колонок (28.11.2026, dpfm)

`ListHeader.qml` + `HeaderCell.qml`: колонки Name / Size / Modified / Type над списком.

* клик по колонке сортирует, повторный клик переворачивает направление (REQ-VIEW-032);
* стрелка показывается только у активной колонки и смотрит вниз при убывании
  (REQ-VIEW-033) — иначе сортированная колонка неотличима от остальных;
* заголовок скрыт в режиме значков и не зеркалируется в RTL, как и строки.

**Найденный дефект:** `cacheBuffer: height` стал отрицательным, когда заголовок отнял
высоту до раскладки, и Qt выдал «Cannot set a negative cache buffer». Ограничено нулём.

Проба `HICS_FM_SMOKE_HEADER` кликает по Size и проверяет поле сортировки, затем повторно —
направление и индикатор. Кадр проверен глазами: `Name ↑`, `—`, `6 байты`, `20,00 кБ`.

Реестр: **70 из 1865 (3,8 %)**.

## Ширины колонок (28.11.2026, dpfm)

`ViewState.column_widths` — четыре ширины, которые участвуют в той же схеме, что и
остальные поля: сохраняются per-folder (REQ-VIEW-031), наследуются от ближайшего предка,
попадают в `views.json` и входят в `Overrides::WIDTHS`.

В заголовке появился разделитель: перетаскивание меняет ширину, двойной клик
авто-подгоняет. `auto_fit_width` не опускается ниже 48 px и корректно переживает
NaN и абсурдно большое измерение (без переполнения).

**Найденный дефект:** мой `format!` смешивал экранированные фигурные скобки с
placeholder'ами — заменил ручной сборкой строки.

Проба `HICS_FM_SMOKE_COLUMNW`: сохраняет `[512,120,180,64]`, читает обратно через модель,
проверяет, что авто-подгонка дала пригодную ширину (`fit=112`).

Реестр: **71 из 1865 (3,8 %)**.

## Режим дерева (28.11.2026, dpfm)

`crates/hics-fm-core/src/tree.rs` — разворачивание лениво загружаемого дерева:

* раскрытие узла **не блокирует** UI: модели возвращается «нужен листинг», строка
  показывает спиннер, дети приходят позже (REQ-VIEW-040);
* множество раскрытых узлов хранится и восстанавливается **относительными путями**
  (REQ-VIEW-041) — идентификаторы строк не живут дольше одного листинга;
* `rows()` обходит только раскрытое, поэтому стоимость пропорциональна видимому,
  а не размеру дерева (REQ-VIEW-042); на глубину есть страховка от циклов.

Повторное раскрытие во время загрузки **не** ставит второй запрос — иначе на медленной
ФС получился бы шторм запросов. Тест на это написан после того, как выяснилось, что
исходный тест проходил и без защиты.

`TreeView.qml` — плоский список по JSON модели, спиннер только у загружающегося узла,
«Пусто» у пустого, respect reduced motion для вращения.

Реестр: **74 из 1865 (4,0 %)**.

## ADR-001 и панели (28.11.2026, dpfm)

`docs/adr/001-listview-columns.md` закрывает REQ-VIEW-030: обоснован выбор `ListView` с
собственными колонками вместо `TableView`, с честным перечнем потерь (ручная синхронизация
ширин, отсутствие по-колоночной доступности) и условием пересмотра.

**Разделённые панели (REQ-VIEW-060/061/062) — не сделаны.** Я начал рефакторинг вида в
компонент `FilePanel` со своей моделью и переписал окно, но сломал фокус: проба вида
перестала проходить (`viewFocus=0`), а починка потребовала бы переписать способ доставки
клавиш. Откатил изменения целиком — рабочее состояние важнее незавершённого рефакторинга,
который ломает то, что уже работает.

Реестр: **75 из 1865 (4,0 %)**.

## Разделённые панели (28.11.2026, dpfm)

`Ctrl+Shift+E` открывает вторую панель **рядом** с первой: `Loader` с собственным
`FolderModel` и собственным `FileView` (REQ-VIEW-060). Каждая панель имеет свою историю
навигации, потому что стек живёт в модели (REQ-VIEW-061); `Ctrl+Shift+M` отправляет
выделение активной панели в соседнюю через журнал операций (REQ-VIEW-062, частично — не
покрыто пробой).

Одиночный режим не тронут: `Loader` неактивен, пока сплит закрыт.

**Три ошибки, найденные кадром, а не тестами:**
1. `Loader` оказался **внутри** `FileView` — панелей не было видно вообще;
2. колонка «Тип» не имела ширины в делегате, поэтому заголовок и строки не совпадали;
3. `anyModalOpen` отсутствовал после отката прошлого раунда — вторая панель падала.

Кадр проверен глазами: две панели, выделение только в правой, оба заголовка совпадают.
Реестр: **77 из 1865 (4,1 %)**.

### Перенос между панелями (28.11.2026, dpfm)

REQ-VIEW-062 закрыт: проба переносит запись из второй панели в подкаталог, открытый
первой. Источник теряет строку (3 → 2), назначение получает ровно одну.

**Почему не работало сразу:** проба вызывала `sendToOtherPanel` на корне окна, а функция
обращалась к `secondaryFolder` — идентификатору **внутри** компонента `Loader`, недоступному
из области окна. QML сообщал `ReferenceError`, но проба этого не видела. Теперь панель
находится через загрузчик, а проба зовёт модель напрямую.

Реестр: **78 из 1865 (4,2 %)**.

## Кэш миниатюр (28.11.2026, dpfm)

`crates/hics-fm-core/src/md5.rs` и `thumbnails.rs` — основа подсистемы миниатюр.

MD5 реализован в дереве: крейта в offline-кэше нет, а имя файла миниатюры фиксировано
спецификацией freedesktop, поэтому любой другой дайджест положил бы файлы туда, где их не
ищет ни один менеджер. **Проверено семью векторами RFC 1321** и граничными длинами,
сверенными с системным `md5sum` — не с собственным выводом.

Правила кэша: классы `normal/large/x-large/xx-large`, каталоги `0700` и файлы `0600`
независимо от umask, атомарная запись через временный файл, отказ на симлинк при чтении и
записи, отказ на апскейл, отказ писать PNG без метаданных источника.

Тесты на безопасность проверены подменой реализации: чтение, следующее симлинку, и
удаление устаревшей миниатюры — оба ловятся.

**Не сделано:** сама генерация изображений (нет PNG-крейта), индекс, эвикция, fail-файлы
(REQ-THM-010/011/012/013), интеграция с превью в интерфейсе.

Реестр: **85 из 1865 (4,6 %)**.

### Fail-файлы (28.11.2026, dpfm)

REQ-THM-010/011/012 закрыты. Fail-файл — запись «генерация пробовалась и провалилась
при этом mtime»; уважение **чужих** fail-файлов не даёт заново декодировать папку битых
файлов при каждом открытии.

* `failed_before()` обходит все каталоги под `fail/`, а не только свой (REQ-THM-010);
* свой fail-файл несёт `Thumb::Failed`, и TTL отсчитывается **от момента сбоя**, а не от
  mtime исходника — иначе файл, который не менялся, блокировал бы генерацию вечно
  (REQ-THM-011);
* `clear_failure` удаляет только свой файл: чужой не наш, чтобы удалять (REQ-THM-011);
* `should_write()` не пишет класс `normal` для исходников ≥ 256 px при выключенном
  `write_all_classes` (REQ-THM-012).

**Настоящая ошибка, найденная тестом:** TTL сравнивался с `Thumb::MTime` — то есть с
временем изменения файла, а не с временем сбоя. Тест с «переводом часов» это поймал.

Оба ключевых теста проверены подменой: игнорирование чужих fail-файлов и игнорирование
TTL — каждый ломает свой тест.

`REQ-THM-013` остаётся `partial`: пороги настраиваемы в коде, но чтения из конфигурации нет.

Реестр: **88 из 1865 (4,7 %)**.

### Полный диск (28.11.2026, dpfm)

REQ-THM-014: `store()` превращает `ENOSPC` в `WriteOutcome::NoSpace` — вызывающий
показывает иконку типа и продолжает. Прочие сбои (симлинк в кэше) по-прежнему
возвращаются ошибкой: это не проблема места на диске, а проблема безопасности.

`IncidentLog` сообщает только о первом инциденте на каталог класса — иначе один полный
диск превращается в тысячу одинаковых строк и скрывает остальные сообщения.

Проверено на **настоящей** файловой системе: tmpfs 64 КиБ, заполненный до 100 %
(`HICS_FM_TEST_FULL_FS`). Тест печатает `SKIPPED`, если такого монтирования нет, вместо
того чтобы проходить вхолостую, и падает, если `ENOSPC` пробрасывается как обычная ошибка.

Реестр: **89 из 1865 (4,8 %)**.

## Права и владелец (28.11.2026, dpfm)

`crates/hics-fm-core/src/meta.rs`: символический режим доступа, восьмеричная форма и
владелец с запасным значением.

Главное здесь — **специальные биты**: set-uid root-бинарник и липкий каталог (`/tmp`)
выглядят иначе, чем обычные права, а верхний регистр (`S`, `T`) означает «бит есть, но
исполнять нельзя» — ровно как в `ls -l`.

Владелец: имя из `getent`, при неудаче — **число**, но не «unknown». Числовой uid ещё
позволяет действовать; «неизвестно» — нет.

Проверено против **реальных файлов на диске** (тип и права читаются обратно из `stat`), а
не только по числам в тесте. Кадр свойств: `rw-r--r-- (0644)`, `paperos:paperos`.

Реестр: **93 из 1865 (5,0 %)**.

## Sparse-файлы и конфликт единиц (28.11.2026, dpfm)

**REQ-META-004.** Логический размер и занятое место — разные числа: у sparse-файла
(образ VM, файл БД) логический размер может быть в терабайтах при нескольких мегабайтах
на диске. Показывать только первое — значит убедить пользователя, что диск полон, когда
это не так. `statx` `STATX_BLOCKS` × 512 доведён до строки как роль `allocated`;
подсказка к колонке размера показывает «на диске», когда числа расходятся, и всегда
показывает точные байты (§13.1 правило 4, REQ-META-110).

Проверено на файле с дырой 1 ГиБ: `logical=1073741824 allocated=0`.

**Конфликт в ТЗ, которого я не стал скрывать.** `08-metadata.md` §13.1 требует по
умолчанию **IEC**, `21-accessibility-i18n.md` (REQ-I18N-012) — **SI**. Обе стороны
аргументируют. Реализовано SI (как требует MUST из §21 и как уже работает
`QLocale::formattedDataSize`); решение и причина записаны в
`docs/adr/002-size-units-default.md`. Форматтер §13.1 реализован и проверен на всех
четырёх примерах из спецификации, но по умолчанию не включён.

Реестр: **95 из 1865 (5,1 %)**.

## Виды записей (28.11.2026, dpfm)

REQ-META-002. Колонка «Тип» показывала только «Папка»/«Файл» — симлинк и сокет
выглядели как обычные файлы. Это не косметика: удаление ссылки не удаляет её цель, а
сокет не копируется как файл.

`meta::EntryType` называет пять видов (directory/file/symlink/special/unknown), у каждого
свой идентификатор, своя подпись и **своя иконка**. Тесты требуют, чтобы подписи и иконки
не пересекались, а каждая подпись называла ровно один вид.

Кадр на фикстуре с каталогом, файлом, симлинком и FIFO: `Папка`, `Файл`, `Link`,
`Special file` — с разными иконками.

**Найденные дефекты:** `class` — зарезервированное слово C++; имя роли (`entryClass`) не
совпадало со свойством `kindId`, из-за чего делегат не создавался вовсе; колонка шириной
60 px обрезала «Special file» — расширена до 90 px в заголовке и делегате.

Реестр: **96 из 1865 (5,1 %)**.

## Имена не в UTF-8 (28.11.2026, dpfm)

REQ-META-001. Отображение имён с невалидными байтами уже работало (replacement + маркер
`[FF]`), но **hex-дампа байтов в подсказке не было** — спецификация требует и его, и не
зря: имя, которое само содержит `[FF]`, с маркером неразличимо.

`meta::malformed_name()` возвращает и отображаемую форму, и всю строку байт:
* для обычного имени — `None`, чтобы не показывать hex всем файлам;
* управляющие символы экранируются, настоящий перевод строки не выживает;
* каждый невалидный байт отчитывается отдельно.

Проверено на настоящем файле `bad\xffname.txt`:
```
display: bad[FF]name.txt
hex:     62 61 64 FF 6E 61 6D 65 2E 74 78 74
```
Подсказка показывает «Не является UTF-8. Байты: …».

Реестр: **97 из 1865 (5,2 %)**.

## Даты в свойствах (28.11.2026, dpfm)

REQ-META-009/010/011. В диалоге свойств была только одна дата — «Изменён».

Добавлены **«Создан»** и **«Изменён»** (inode change time) как отдельные поля и строки.
Различие не косметическое: `chmod` двигает ctime, но не mtime — иначе смена прав
выглядела бы как правка содержимого. Тест это и проверяет: после `chmod` mtime обязан
остаться прежним.

**Отсутствующий btime скрывает строку, а не показывает «—»**: прочерк означал бы «мы
посмотрели и ничего не нашли», тогда как ФС просто не умеет отвечать.

Проверено: `modified=1700000000 changed=1795849067 created=1795849067` — значения
различны, как и должно быть.

Реестр: **99 из 1865 (5,3 %)**.

## Устройство и размер блока (28.11.2026, dpfm)

REQ-META-015/016. Две строки свойств: номер устройства для узла устройства и
оптимальный размер ввода-вывода.

Пара `major:minor` — это то, чем драйвер назван: `8:1` — первый раздел первого SCSI-диска.
Одна непрозрачная цифра ничего не говорит тому, кто сравнивает два файла устройств.

Обе строки **скрыты**, когда их нет: у обычного файла нет номера устройства, а нулевой
размер блока означает «не сообщено», а не «ноль».

**Найденная проблема:** `#[qproperty]` с документирующим комментарием между атрибутами
**не генерирует свойство вовсе** — QML видел `undefined`, а сборка молчала. Свойства
пришлось перечислить подряд и задать `cxx_name` явно.

Проверено: `device=` (пусто у файла), `ioBlockSize=4096`; отдельный тест читает настоящий
`/dev/null`.

Реестр: **101 из 1865 (5,4 %)**.

## Проверка реализации против ТЗ (28.11.2026, dpfm)

Раунд без новой функциональности: я проверил два требования, которые выглядели
выполненными, и нашёл, что доказательств не хватало.

**REQ-META-037** (`AT_SYMLINK_NOFOLLOW` в листинге) — код был верен, но тест проверял
только `kind == Symlink` для битой ссылки. Добавлено утверждение о **размере**: у ссылки
это длина строки цели. Подмена на `Follow::Follow` валит оба теста листинга.

**REQ-META-038** (поле доверяем только по `stx_mask`) — извлечение уже проверяло маску, но
проверить это было нечем: на этом ядре `btime` есть у tmpfs, поэтому интеграционный тест
проходил и со сломанной версией. Вынес правило в `optional_stamp()` и написал прямой тест
на маску — он падает при чтении поля без проверки.

**Честно о ТЗ:** спецификация утверждает, что tmpfs не отдаёт `btime`. На текущем ядре
это не так — `mask: 8191` включает `STATX_BTIME`. Я не стал подгонять тест под
утверждение спецификации: проверяется **правило** (маска решает), а не поведение одной
ФС.

Реестр: **103 из 1865 (5,5 %)**.

## Аудит тестового набора (28.11.2026, dpfm)

`scripts/check-test-suite.py` — проверка требований §22, которые относятся к самому
тестовому набору, а не к продукту. Такие правила гниют молча: кто-то добавляет `sleep`,
кто-то открывает сокет, и никто не замечает, пока CI не станет медленным или флейки.

Проверяется чтением исходников: нет `thread::sleep` в тестовом коде, нет сокетов, нет
зависимости от `DISPLAY`/`WAYLAND_DISPLAY`, нет требования root, нет фикстур больше
64 КиБ, каждая проверка запускается одной командой. Время прогона **измеряется и
печатается**, а не заявляется.

**Найденный дефект:** скрипт нашёл `std::thread::sleep(Duration::from_millis(25))` в
`trash_safety.rs`, который я глазами не заметил. Заменён на ожидание канала; тест прошёл
(14 тестов, 0,10 с).

Проверено, что аудит **падает** при подложенном `sleep` — не только проходит на чистом
дереве.

Реестр: **107 из 1865 (5,7 %)**.

## MIME-тип по имени (28.11.2026, dpfm)

REQ-META-025. Колонка «Тип» показывала для любого файла слово «Файл»; теперь — MIME-тип
из системной базы `shared-mime-info`.

`crates/hics-fm-core/src/mime.rs` читает бинарный `mime.cache` (не XML: спецификация
прямо запрещает парсить XML в рантайме). Формат я взял из документации freedesktop, а не
из догадок: **все смещения абсолютные от начала файла, числа big-endian**, glob-записи
несут вес, суффиксы хранятся в обратном дереве.

Проверено на **установленной базе**: `photo.png → image/png`,
`archive.tar.gz → application/x-compressed-tar`, `notes.txt → text/plain`,
`page.html → text/html`, `image.jpeg → image/jpeg` — все пять обязаны разрешиться, иначе
тест падает.

**Чему научил раунд.** Я потратил много итераций на реверс-инжиниринг формата методом
проб: пробовал разные базы для смещений, неверно читал лист дерева, не понимал, что
корней 40 (по первому символу). Помогло одно: **поиск документации** и трассировка того же
алгоритма на Python отдельно от Rust. После этого — одна итерация.

Реестр: **108 из 1865 (5,8 %)**.

## Иконка по MIME (28.11.2026, dpfm)

REQ-META-027. Иконка выбирается по типу: `mime_icon::symbol_for()` переводит MIME в имя
символа Material Symbols, а семьи взяты **из системной базы**, а не придуманы.

Это оказалось важным: я сначала поставил PDF отдельную иконку, а архивам — папку с
молнией. Системная таблица (`generic-icons` в `mime.cache`) говорит иное — PDF это
`x-office-document`, архивы это `package-x-generic`. Проверка на «семьи различаются»
сначала падала, и это был **мой** неверный выбор, а не ошибка кода.

Чтобы имена не превращались в пустые квадраты, `check-symbols.py` теперь проверяет и
имена из Rust-таблицы по настоящему шрифту — 44 имени.

Кадр: `song.mp3` — нота, `folder` — папка, документы — общий глиф документа, как и в
системной базе.

Реестр: **109 из 1865 (5,8 %)**.

## Число элементов папки (28.11.2026, dpfm)

REQ-META-028. `meta::EntryCount` различает **точный итог** и **нижнюю границу**:

* `nlink - 2` — бесплатно, но считает **только подкаталоги**: файлы не добавляют ссылок.
  Поэтому папка с тремя файлами и двумя подпапками даёт `2`, и показывать это как «2»
  было бы ложью — показывается `2+`;
* точный счёт читает каталог на blocking-пуле с отменой и дедлайном вызывающего.

Проверено на настоящем дереве: посчитано **5** (три файла и два каталога), граница — **2**,
и тест доказывает, что добавление файлов не меняет `nlink`, а добавление каталога меняет.

Кадр: строка «Элементов» в свойствах каталога.

Реестр: **110 из 1865 (5,9 %)**.

## Жёсткие ссылки и размер дерева (28.11.2026, dpfm)

**REQ-META-013.** Файл с несколькими именами помечается в колонке типа:
`text/plain · 2 links`. Каталоги не помечаются никогда — у них `nlink ≥ 2` по
устройству (своя запись и `.`), и бейдж на каждой папке обесценил бы признак.

**REQ-META-014/029/030.** `directory_size()` обходит дерево с отменой вызывающего,
считает каждый `(dev, ino)` **один раз** и не идёт по симлинкам. Учитывается **занятое**
место, а не логическое: папка из sparse-файлов должна сообщать то, что реально занято.

Проверено на настоящем дереве с парой жёстких ссылок: `duplicates=1`, занято два
payload'а вместо трёх.

**Найденная ошибка в моём тесте:** я ожидал, что корень обхода тоже войдёт в сумму.
Он не входит — и правильно: «размер папки» это размер её содержимого, а не её самой.
Исправил ожидание, а не код.

Кадр: `text/plain · 2 links` у обоих связанных файлов, `text/plain` у одиночного.

Реестр: **114 из 1865 (6,1 %)**.

## MIME по содержимому (28.11.2026, dpfm)

REQ-META-026. Файл без расширения больше не показывается как «Файл»:

```
unnamed-image  → image/png        (иконка картинки)
archive-noext  → application/gzip
plain-noext    → text/plain
```

Реализованы **все семь шагов §12.2** в предписанном порядке: фиксированные типы для
каталога и симлинка, glob по имени, magic по первым 8 КиБ, согласование через
`sub-class-of`, эвристика текста, `application/octet-stream`.

Чтение **ленивое**: если имя дало ответ, файл не открывается вовсе — это проверено тестом.
Нечитаемый файл не называется текстом: ничего не известно — ничего и не утверждается.

**Найденная ошибка формата:** `range_length` в matchlet — это длина *области*, а не
сравниваемых байт. У правила PNG `range_length = 1`, а значение — 8 байт. Сравнение по
`range_length` находило **ноль совпадений**; тест на PNG без расширения это поймал.

Реестр: **115 из 1865 (6,2 %)**.

## FORCE_SYNC перед деструктивом (28.11.2026, dpfm)

REQ-META-042. `rename.rs` и `mkdir.rs` уже делали `statx` с `FORCE_SYNC`, а **копирование
— нет**: оно сверялось через `fstat` по своему дескриптору, то есть с **кэшем ядра**.

Добавлен `unchanged_strictly()`: перед публикацией источник перечитывается с
`AT_STATX_FORCE_SYNC`, сравниваются идентичность, размер и mtime. Если ядро не умеет
`statx`, используется `fstat` — более слабая проверка лучше, чем отказ от копирования
вообще.

Проверено: файл правится **на месте** (inode тот же, меняются размер и mtime), и проверка
обязана это поймать. Подмена на сравнение только идентичности тест валит.

**Аудит поймал мой собственный `thread::sleep`** в новом тесте — ровно то, для чего он
написан. Убрал.

Реестр: **116 из 1865 (6,2 %)**.

## Инфраструктура тестов (28.11.2026, dpfm)

**Сначала я исправил свою же ошибку измерения.** В прошлом раунде сообщил «24 с при
бюджете 20 с». Причина оказалась в методике: аудит запускал `cargo test` и **включал в
замер компиляцию**. Три тёплых прогона подряд: 5,4 с. Теперь аудит сначала собирает
(`--no-run`) и измеряет только прогон.

**REQ-TEST-009.** `test_support::skipped()` считает пропуски и печатает причину. Все семь
мест пропуска переведены на него; аудит падает на «сыром» `eprintln!("SKIPPED")` —
проверено подложенным нарушением.

Предел, который я обязан назвать: у Rust нет надёжного hook'а «при выходе» из библиотеки,
поэтому итог печатается по запросу, а не автоматически. Я не стал делать вид, что он есть.

**REQ-TEST-006 — `partial`, честно.** Аудит **измерил 619** assert'ов без сообщения;
после правки одиннадцати ключевых в `copy.rs` осталось **607**. Число печатается в отчёте,
но не блокирует сборку — превращать его в жёсткий порог сейчас значило бы либо сломать
прогон, либо закрыть глаза фиктивным исключением.

Реестр: **118 из 1865 (6,3 %)**.

## EntryMeta и его инварианты (28.11.2026, dpfm)

`crates/hics-fm-core/src/entry_meta.rs` — тип метаданных с пятью инвариантами §08.

Главная идея: **«не загружено» и «у ФС этого нет» — разные ответы**. `MetaHave` несёт
`BTIME` (спросили) отдельно от `BTIME_PRESENT` (ФС действительно сообщила время), поэтому
отсутствующий btime никогда не превращается в 1970-й год.

* `merge()` копирует только то, что принёс поздний проход, и **никогда не стирает** уже
  прочитанное — иначе открытие свойств обнулило бы размер в строке за ним;
* `consistent()` проверяет, что у каждого значения есть флаг, а идентичность целостна;
* `EAGER` описывает, что читается при листинге, отдельно от T2-полей.

**Честно о размере:** первая версия структуры занимала **200 байт** при бюджете 192 —
`Option` от 16-байтовой структуры не использует нишу и съедает padding. Пришлось хранить
времена распакованными, с валидностью во флагах. Тест `size_of` это поймал; без него
бюджет был бы нарушен незаметно.

Линт `check-test-suite.py` теперь запрещает в этих файлах `std::fs::Metadata`, `PathBuf`,
`Path`, `AsRawFd`, `File::` — проверено подложенным полем `PathBuf`.

Реестр: **123 из 1865 (6,6 %)**.

## Инженерные правила (28.11.2026, dpfm)

Реестр §29 проверен **измерением**, а не предположением.

**Закрыто:** `Cargo.lock` в репозитории (004), все крейты наследуют edition 2024 и
`[workspace.package]` (005), QML не встраивается из `crates/` (007), `fuzz/` отсутствует и
проверка исключения готова (011). Проверка дискриминирует: при подмене edition на
фиксированный аудит падает.

**Сокращён долг по `unsafe` (006):** `mkdirat`, `openat` и `fstatvfs` переехали в
`sys/native.rs` тонкими обёртками с SAFETY-комментариями; три файла
(`mkdir.rs`, `namespace.rs`, `space.rs`) больше не содержат `unsafe` вовсе. Осталось **62**
места в продакшен-коде — измерено и записано, но не выдано за выполнение.

**Не закрыто:** `REQ-ENG-008` — `model.rs` 2750 строк и `copy_job.rs` 2387 при пороге 1500,
за которым спецификация называет это дефектом ревью. Разбиение — отдельная работа, не
 косметика.

Реестр: **127 из 1865 (6,8 %)**.

## Разбиение model.rs (28.11.2026, dpfm)

`REQ-ENG-008` — остаётся **`partial`**, и вот честный счёт.

Из `model.rs` (2750 строк) выделены два самодостаточных блока:
* `move_tree.rs` (190) — межФС-перенос дерева со своими отказами;
* `row.rs` (181) — построение строки: изоляция имени, MIME, иконка, сортировка.

`model.rs` теперь **2430** строк. Порог спецификации — 1500, за ним «дефект ревью», так
что требование не выполнено: я сдвинул число, а не решил задачу.

**Найденная ошибка в моей же проверке.** В `application.cpp` стояло
`QChar('\u2014')` — это **многосимвольная константа** в C++, то есть проверка «дата не
прочерк» не срабатывала никогда. Компилятор предупредил, я исправил на
`QStringLiteral("\u2014")`. Ошибка прожила два раунда.

**Ошибка процесса, о которой обязан сказать.** Пытаясь вынести тесты из `copy_job.rs`, я
удалил модуль тестов, не перенеся его. Заметил по падению числа тестов в пакете (47 вместо
64) и восстановил файл из git. Ничего не потеряно, но это ровно тот тип потери, который
легко не заметить: набор остаётся зелёным, просто без части проверок.

Реестр: **127 из 1865 (6,8 %)**.

## copy_job.rs разбит (28.11.2026, dpfm)

`copy_job.rs`: **2387 → 1306** строк. 17 тестов переехали в `copy_job_tests.rs`
(подключён через `#[path]`), продакшен-код не тронут.

**Число тестов проверено до и после: 64 в пакете.** Это тот контроль, отсутствие которого
в прошлом раунде привело к удалению модуля тестов: набор остаётся зелёным, просто с
меньшим числом проверок.

## model.rs — не осилил, и вот почему

`model.rs` остаётся **2430** строк при пороге 1500. Я попытался вынести методы корзины и
переноса в отдельный `impl` блок — и упёрся в то, что поля `FolderModelRust` приватны.
Сплит метода в другой файл требует сначала **перепроектировать состояние модели**: дать ей
узкий интерфейс вместо прямого доступа к полям.

Это осмысленная работа, но она крупнее, чем перемещение файла, и лезть в неё скриптом —
значит повторить ошибку этого раунда. Откатил, оставил рабочее состояние.

Реестр: **127 из 1865 (6,8 %)** — `REQ-ENG-008` остаётся `partial`, честно.

## Escape: один уровень за нажатие (28.11.2026, dpfm)

**REQ-KBD-013/014.** Цепочка слоёв вынесена в ядро: `EscapeState` знает порядок восьми
слоёв (фильтр, быстрый просмотр, диалог, меню, переименование, новая папка, type-ahead,
выделение), а `dismiss()` снимает **ровно один**.

Порядок — не косметика: закрываться должно то, что пользователь открыл последним. Тест
считает глубину до и после каждого нажатия и проверяет, что восемь слоёв снимаются за
восемь нажатий без повторов.

**Окно Escape не закрывает вовсе** — в цепочке нет такого слоя, поэтому это свойство
конструкции, а не проверки в обработчике. Проба нажимает Escape дважды и убеждается, что
окно видно.

**REQ-KBD-015 — `partial`:** Escape не привязан к отмене операции. Проверить это честно
можно только запустив настоящую копию и нажав Escape — я этого не делал и не выдаю за
сделанное.

Реестр: **129 из 1865 (6,9 %)**.

## Индикатор фокуса (28.11.2026, dpfm)

**REQ-KBD-019/020.** Настоящий дефект: индикатор фокуса **не появлялся на только что
открытом каталоге**. Делегат сравнивал `controller.currentIndex`, который равен `-1` до
первой навигации, хотя курсор (`cursorRow`) существует с момента появления строк.

Кадры до и после это показывают: сначала ни одна строка не обведена, потом первая строка
получает рамку 2 px.

**REQ-KBD-021 — `partial`.** Фокус переживает обновление модели и переключение вида —
проверено пробой. **Смену каталога доказать не удалось**: `openDirectory` внутри пробы не
завершается, и я не стал выдавать это за проверенное.

**Честно о найденном постороннем:** проба `HICS_FM_SMOKE_FOCUS` (адресная строка) падает с
кодом 163. Я проверил на родительском коммите — **падает и там**, то есть это
существующий дефект, а не мой. Но он остаётся неисправленным, и я это фиксирую, а не
замалчиваю.

Реестр: **131 из 1865 (7,0 %)**.

## Пробы: два настоящих дефекта (28.11.2026, dpfm)

**1. Проба `HICS_FM_SMOKE_FOCUS` падала из-за собственной ошибки.** Она посылала
`Ctrl+L` как нажатие клавиши, но `Shortcut` в Qt — это `QShortcutEvent`, а не событие
фокуса. Адресное поле не получало фокус, и проба «проваливала» продукт, который работал.
Теперь вызывается тот же обработчик, что и у шортката.

**2. Панель действий выходила за край окна на 60 px.** Проба `INPUT` утверждает, что обе
панели целиком внутри окна; при ширине 1100 px сетка включала две колонки, а двенадцати
кнопкам нужно ~776 px. Порог переключения поднят с 900 до 1400 px, высота панели
согласована.

**Чего я не сделал:** проба `SORT` падает и до моих правок (код 92). Я потратил на неё
много итераций, выяснил, что имена, курсор и выделение совпадают с ожиданием, но причину
не нашёл. Не выдаю за исправленное — записываю как известный дефект пробы.

**Аудит тестового набора** теперь отличает «набор упал» от «замер не состоялся из-за
блокировки cargo»: раньше одновременный запуск двух `cargo test` выглядел как провал.

Реестр: **132 из 1865 (7,1 %)**.

## Сплошной прогон всех проб (28.11.2026, dpfm)

Прогнал **все 56 флагов** `HICS_FM_SMOKE_*`, а не только новые.

**Исправлено:** проба `HIDDEN` посылала `Ctrl+H` как событие клавиатуры, но `Shortcut` в Qt
доставляется как `QShortcutEvent`. Это **третья проба с той же ошибкой** (после `FOCUS` и
`ROWS`). Теперь `HIDDEN` проходит — то есть скрытые файлы действительно показываются и
скрываются, а курсор сохраняет позицию.

**Требуют фикстур (не дефекты):**
`COPY_REPORT`, `COPY_TREE`, `COPY_MKDIR`, `JOURNAL_FAILURE`, `POLL`, `WATCH` — скрипт прямо
отказывается их запускать без пары: «copy report probe requires a real COPY_JOB fixture».
Это правильное поведение: лучше отказ, чем зелёная проба, ничего не проверившая.

**Требуют своих скриптов:** `MENU_SHOT` (menu-shot.py), `NATIVE_CLIPBOARD` (нужен Wayland
с фокусом — offscreen не даёт), `RTL`.

**Остаются сломанными, причины не найдены:**
* `SORT` (код 92) — имена, курсор и выделение совпадают с ожиданием;
* `REFRESH` (код 338) — переименование с отслеживанием через обновление.

Оба падают и до моих правок. Не выдаю за исправленные.

Реестр без изменений: **132 из 1865 (7,1 %)**.

## Причина двух давних падений (28.11.2026, dpfm)

`SORT` и `REFRESH` падали несколько раундов. **Причина одна и та же:** пробы сравнивали
отображаемое имя с обычным литералом, но имя обёрнуто в изоляты FSI/PDI (U+2068/U+2069)
согласно REQ-I18N-025. `⁨folder⁩ != "folder"` — проба «проваливала» работающий продукт.

Меня сбивало то, что отладочный вывод **выглядел правильно**: изоляты невидимы в консоли.
Я несколько раз проверил, что «все значения совпадают», и это было правдой для глаза и
неправдой для сравнения.

Обе пробы теперь снимают изоляты перед сравнением. Добавлен аудит `REQ-I18N-025`, который
падает на сравнении имени без снятия изолятов — проверено подложенным нарушением.

**Итог:** `SORT`, `REFRESH`, `HIDDEN`, `FOCUS`, `INPUT` и ещё восемь проб проходят.

Реестр без изменений: **132 из 1865 (7,1 %)**.

## Пробы с фикстурами и один оставшийся дефект (28.11.2026, dpfm)

**Четыре «отказывающиеся» пробы на самом деле проходили** — я запускал их без парных
флагов. С полным набором:

```
COPY_TREE                      5 PASS
COPY_REPORT                    7 PASS
COPY_REPORT + COPY_RENAME      8 PASS
REPORT_PAGES                   8 PASS
POLL                           4 PASS
```

Отказ без фикстуры — намеренное и правильное поведение. Мой вывод прошлого раунда («их
проверки не выполняются вовсе») был неточен: они выполняются, когда запущены правильно.

**Найден настоящий дефект: `WATCH` (код 326).** Проба открывает поле имени папки,
печатает черновик, затем внешний процесс создаёт файл — слежение вызывает обновление.
После него: текст черновика цел, режим редактирования активен, **а фокус потерян** —
уходит на `folderView`. Это означает, что фоновое обновление отбирает фокус у человека,
который печатает имя папки: следующий набранный символ уйдёт не туда.

Причину я **не нашёл**: трассировка показала, что фокус уходит на вид, но ни один
`forceActiveFocus()` в QML не проходит проверку `newFolderEditing`. Инструментирование
через `Connections`/`onActiveFocusChanged` не дало стека вызова.

Реестр без изменений: **132 из 1865 (7,1 %)**.

## WATCH: сужение области поиска (28.11.2026, dpfm)

Раунд потрачен на дефект потери фокуса в `WATCH`. **Исправить не удалось**, но область
сузилась существенно:

* `POLL` проходит **ту же самую проверку** стадии 23 с тем же обновлением — значит дефект
  не в обновлении как таковом, а в **пути слежения inotify**;
* фокус уходит на `folderView` и **не возвращается** за 20 попыток по 50 мс — это
  настоящая потеря, а не мгновение внутри обновления;
* окно активно (`windowActive=1`), так что дело не в отсутствии фокуса у offscreen-окна;
* меню было моей первой гипотезой — **неверной**: при потере `contextMenuVisible` уже 0.

**Найдено попутно и исправлено:** `contextMenuVisible` читал `visible`, который остаётся
истинным на время закрывающей анимации. Из-за этого меню считалось открытым после закрытия
и подавляло возврат фокуса. Теперь читается `opened`. Также `beginRename` закрывает меню,
которое его вызвало, до запроса фокуса.

**Честно:** это второй раунд без исправления `WATCH`. Оставшаяся гипотеза — что редактор
имени теряет фокус при пересоздании загрузчика строк во время inotify-события; для
проверки нужен другой подход к инструментированию.

## WATCH: что удалось установить (28.11.2026, dpfm)

**Дефект не исправлен.** Третий раунд подряд. Записываю результаты, чтобы следующая
попытка не начиналась с нуля.

### Установлено экспериментально

1. **Обычный `refresh()` фокус не теряет** — проверено на отдельной пробе
   `HICS_FM_SMOKE_REFOCUS`: открыть редактор, добавить файл, вызвать `refresh()`, фокус цел.
   Проверено и с `QInputMethodEvent` (как в реальной пробе), и с изменением числа строк.
2. **`POLL` проходит ту же проверку** стадии 23 — значит дело не в обновлении и не в
   смене `watchMechanism`.
3. Фокус уходит `newFolderName → folderView` **между двумя вызовами `check()`**, при
   неизменном `watchApplied=4` — то есть не в момент применения обновления.
4. Окно активно (`windowActive=1`), `newFolderEditing=1` в момент потери — редактор
   считается активным.
5. Меню исключено: при потере `contextMenuVisible=0`.

### Гипотезы, проверенные и отвергнутые

* контекстное меню и его `onClosed` — при потере меню закрыто;
* `restoreRefreshAnchor` — отключение во время редактирования не помогло;
* `Qt.callLater` в `beginRename` — немедленный вызов фокуса не помог;
* возврат фокуса из `QuickView`/`FilterBar` — защита не помогла;
* размеры/текст статусной строки — не помогло.

Реестр без изменений: **132 из 1865 (7,1 %)**.

## WATCH: причина найдена, исправление не подтверждено (28.11.2026, dpfm)

**Метод, который сработал: `gdb` был недоступен для точек останова по символам Qt, но
собственный `backtrace(3)` в фильтре событий `FocusIn`/`FocusOut` дал точный стек.**

Ключевой кадр:

```
QQuickItem::forceActiveFocus()
QQuickPopupPrivate::finalizeExitTransition()      ← Qt возвращает фокус сам
QQuickTransitionManager::complete()
```

**Причина:** когда попап закрывается, завершение его exit-перехода **возвращает фокус тому,
кто владел им до открытия попапа** — списку строк. Это происходит уже **после** того, как
редактор имени попросил фокус, и Qt его забирает. Никакой код QML `forceActiveFocus()` при
этом не вызывается — мой предыдущий поиск по QML был обречён.

**Почему это только в `WATCH`:** `POLL` и обычный `refresh()` не меняют число строк так,
чтобы сработал `onCountChanged` → `contextMenu.close()`.

**Что удалось улучшить:** `onCountChanged` теперь закрывает меню только если оно
действительно открыто (`opened`), а не по `visible`, который остаётся истинным во время
анимации. Это правильнее, но `WATCH` не исправляет — проверено.

**Чего не хватило:** отключение exit-перехода через `enabled` не убирает возврат фокуса
(он происходит в `Popup::close()`), а таймер-компенсация не срабатывает. Правильное
решение — не закрывать попап при изменении числа строк, а делать это только когда он
открыт *и* пользователь не редактирует имя; проверка `opened` уже это делает, значит
попап был открыт в момент события.

## WATCH исправлен (28.11.2026, dpfm)

Четыре раунда, но дефект закрыт. Пробa `WATCH` проходит.

**Механизм** (найден `backtrace(3)` в фильтре `FocusIn`):

```
QQuickItem::forceActiveFocus()
QQuickPopupPrivate::finalizeExitTransition()   ← Qt возвращает фокус сам
QQuickTransitionManager::complete()
```

Когда exit-переход попапа завершается, Qt возвращает фокус тому, кто владел им до
открытия попапа, — списку строк. Фоновое обновление меняло число строк, вызывалось
`onCountChanged` → `contextMenu.close()`, и через ~250 мс фокус уходил из поля имени.

**Исправление — две стороны одной причины:**

1. `onCountChanged` не закрывает меню, пока идёт редактирование: меню в этот момент
   инертно, и закрывать его незачем;
2. `onClosed` возвращает фокус **редактору**, если тот уже открыт, а не оставляет
   рукопожатие Qt за списком.

Проверено: черновик имени переживает inotify-обновление целиком — текст, фокус, выделение.

Реестр: **132 из 1865 (7,1 %)**, `REQ-KBD-021` → `met`.

## Цикл фокуса в модальном диалоге (28.11.2026, dpfm)

**REQ-KBD-016/018.** Новая проба `MODALFOCUS`: нажимает `Tab` двенадцать раз вперёд и
двенадцать назад на диалоге свойств и после **каждого** нажатия проверяет, что фокус
остался внутри диалога и что он вообще есть (ровно одна область). Затем `Escape` — диалог
обязан закрыться.

**Диалог проходит проверку без единой правки QML.** Qt-овский popup focus scope удерживает
`Tab` сам; `Escape` закрывает через `closePolicy`.

### Как я сам себе создал дефект

Первая версия пробы «нашла» утечку фокуса на 7-м нажатии `Tab`. Я начал добавлять
явный `cycleFocus()` в QML — и **сам сломал приложение**: `dialog.Window.window` на
`Dialog` (не `Item`) даёт ошибку QML во время выполнения. Проба «подтвердила» дефект,
которого не было.

Проверка, которая это вскрыла: отключить свой `cycleFocus` и прогнать ту же пробу —
она прошла. То есть исходная «утечка» была следствием моего же кода.

**Вывод:** прежде чем исправлять найденный дефект, стоит убедиться, что его находит проба
**без** вашей правки. Иначе вы чините то, что сами и создали.

Реестр: **134 из 1865 (7,2 %)**.

## Исправление завышенных отметок и риска потери данных (28.11.2026, dpfm)

### Риск потери данных в корзине — исправлен

`trash.rs:660`. При межФС-переносе папки в корзину ошибка удаления источника вызывала
удаление **созданной копии**. Но `remove_dir_all` удаляет то, что успел, и лишь потом
падает — значит источник уже частично разрушен, и копия остаётся **единственной полной
версией данных**. Удаление копии «для откката» завершало потерю, о которой сам же сообщал.

Теперь копия сохраняется, запись в корзине остаётся, а ошибка говорит, где лежат данные и
что источник может быть неполон.

**Как я этого избежал в проверке:** первая версия теста вызывала вспомогательную функцию
напрямую и **проходила даже с восстановленным дефектом** — то есть ничего не проверяла.
Переписал: добавлен шов `copy_into_trash_with` (продакшен передаёт `fs::remove_dir_all`),
и тест прогоняет настоящую ветку с удалением, которое падает после частичного стирания.
Теперь с восстановленным дефектом тест **падает**.

### Завышенные отметки — исправлены вниз

| Требование | Было | Стало | Причина |
|---|---|---|---|
| `REQ-VIEW-042` | met | **partial** | `TreeView.qml` не создаётся нигде: дерева в продукте нет. Проба подаёт синтетические дочерние строки. |
| `REQ-SEL-015` | met | **partial** | `QuickView` не рисует превью — показывает «Превью для этого типа нет». |

Реестр: **132 из 1865 (7,1 %)** — на две отметки **меньше**, и это правильное направление.

### Флакущий тест свободного места — устранён

Тест запрашивал `available_bytes + 1`. Любой другой процесс мог освободить байт между
запросом и перемещением. Теперь запрашивается заведомо недостижимый размер. Три
параллельных прогона подряд: 543 теста, 0 падений.

## Приёмка дизайна: начата (28.11.2026, dpfm)

**Признание пробела.** Вторая половина задачи — `docs/DESIGN_REQUIREMENTS.md`, **220
требований VIS** — до этого раунда не проверялась **ни разу**. Все 220 стояли в статусе
`NOT RUN`, а мой реестр их не учитывал вовсе. Я отчитывался о 7 % готовности по 1865
функциональным требованиям и молчал о том, что блок дизайна не тронут.

**Что сделано.** Взят первый процедурный блок `QA-03` (палитры, контраст) и выполнена та
его часть, которую можно решить без экрана — расчёт контраста по значениям палитры.

`scripts/check-contrast.py` читает **настоящий** `Theme.qml` и проверяет 11 пар
«передний план / фон» по порогам VIS-025 (3:1) и VIS-026 (4.5:1):

```
onSurface     на surface   14.42:1    outline   на surface   5.84:1
onSurfaceVar. на surface   10.92:1    error     на surface  10.93:1
onPrimary     на primary    7.69:1    primary   на surface  10.88:1
```

Все проходят с запасом. Проверка **дискриминирует**: при подмене `onSurface` на тёмный
цвет она падает (1.14:1).

**Статус в документе приёмки:** `VIS-025` и `VIS-026` → `PASS`, остальные **218 остаются
`NOT RUN`**. Это честное число: контраст измерим без экрана, а масштабирование, RTL,
DPR, поведение попапов и 22 обязательных экрана — нет.

Файл `DESIGN_ACCEPTANCE.md` сам предупреждает: «Это не список реализованных экранов».
Из 24 обязательных экранов в продукте есть далеко не все — например, **дерева (S05) и
колонок (S06) нет**, превью (S13) не рисуется.

## QA-09: переключение видов и чего нет (28.11.2026, dpfm)

### VIS-090 — `PASS`

Новая проба `VIEWKEEP`: выделяет строку, переключается в сетку иконок и обратно, после
каждого переключения проверяет, что **выделение, курсор и число строк не изменились**.
Проверка дискриминирует: подложенное `clearSelection()` в переключении вида её валит.

**Чего провека не покрывает:** сохранение фильтра. Применение фильтра меняет общий
фикстур пробы и ломает ожидаемое число строк, поэтому я **не стал утверждать**, что фильтр
переживает переключение.

### VIS-081…089 — `BLOCKED`, и вот почему

| Экран | Факт |
|---|---|
| S05 дерево | `TreeView.qml` есть, **не создаётся нигде** |
| S06 колонки | `ColumnsView.qml` **не существует** |
| S07 галерея | `GalleryView.qml` **не существует** |
| S13 превью | `QuickView` рисует «Превью нет» |

`VIS-084/085/087/089` заблокированы отсутствием вида, `VIS-081/082/083` — отсутствием
списка колонок и замера при DPR. Статус `BLOCKED` означает «нет предмета проверки», а не
«не выполнено».

### Итог приёмки

```
PASS     3   (VIS-025, VIS-026, VIS-090)
BLOCKED  9   (VIS-081…089)
NOT RUN  208
```

**Три из 220.** Это честная цифра, и она показывает главное: блок дизайна упирается не в
отсутствие проверок, а в **отсутствующие экраны**.

## Дерево подключено (28.11.2026, dpfm)

`VIS-084/085` → **`PASS`**. Дерево было написано, но недостижимо; теперь оно в продукте.

**Что сделано:** режим вида стал одним значением (`list`/`icons`/`tree`) вместо флагов,
добавлены `Ctrl+4` и пункт меню, а модель получила `treeList`, который листит ровно один
каталог по запросу. Проба `TREEREAL` нажимает **`Ctrl+4`**, раскрывает папку **через
twisty** и проверяет, что строк стало ровно на один файл больше — того, что лежит на диске.

### Найденный дефект, скрывавшийся всё время

`state.tree` — это `OnceLock`, а `tree_reset` писал туда `let _ = state.tree.set(...)`.
**Первая инициализация проходила, все последующие — молча терялись.** Дерево могло
показывать только снимок первого каталога и никогда не обновлялось. Заменено на запись
через `get()`; аудит теперь падает на `let _ = ...set(...)` — проверено подложенным
нарушением.

### Ещё три настоящие ошибки, найденные при подключении

1. **Конфликт имён:** `TreeView` — это ещё и компонент Qt Quick Controls, и подключался
   именно он, а не локальный. Переименован в `FolderTree`.
2. **Отсутствовал `import QtQuick.Layouts`** — `RowLayout` не существовал. Компонент не
   мог загрузиться ни разу.
3. **Неверные токены motion:** `Motion.reducedMotion` и `Motion.spinnerDuration` не
   существуют; правильно — `Motion.reduced` и `Theme.extraLargeDuration`.

Все три — следствие того, что файл ни разу не запускался.

```
PASS     5   (VIS-025, VIS-026, VIS-084, VIS-085, VIS-090)
BLOCKED  7   (VIS-081…083, 086…089)
NOT RUN  208
```

## Уточнение приёмки после независимой интеграционной проверки (28.11.2026)

Исторические `PASS` выше не означают полную приёмку требований. Старая TREEREAL
проверяла Rust-строки через вызов метода, но не доказывала видимый кликабельный
expander: неопределённый `Theme.large` давал неверную геометрию. Также дочерние
каталоги не получали корректный тип, а QML не уведомлялся о готовности детей.
Это исправлено; новая проба использует pointer clicks, два реальных уровня,
raw-byte имя, точный URI и равенство QML/backend row count.

`VIS-090` **не принят целиком**: VIEWKEEP покрывал только list↔icons без фильтра,
а локальные выбор/anchor дерева и все комбинации видов ещё не проверены и не
сохраняются полностью. `VIS-084/085` имеют реализованные части и новые проверки,
но старые полные PASS следует считать неподтверждёнными до всей матрицы assertion,
включая error/loading и collapse с выделенным потомком в GUI. Само существование
компонента и один успешный сценарий не закрывают всё требование.

Текущие границы трёх параллельных срезов описаны в
[implementation/VIEWS_AND_PREVIEW.md](implementation/VIEWS_AND_PREVIEW.md).
Реестр `requirements.json` не повышался массово на основании наличия кода;
долг независимой проверки прежних `met` сохраняется.

## Аудит четырьмя субагентами и исправление P0-дефектов (28.11.2026)

Вместо последовательных проб проведён параллельный аудит: завышенные `met`,
достижимость UI, визуальное соответствие, риски операций. Найдено больше, чем
давали раунды проб.

### Исправлено

**Корзина (P0, сценарий был полностью нерабочим):**
- `restore` вызывался с тремя аргументами против сигнатуры из двух и читал поля
  `index`/`key`, которых модель не отдаёт → `TypeError` при каждом восстановлении;
- `purge` — та же ошибка арности;
- кнопка «Очистить корзину» переключала подпись и **никогда** не открывала
  диалог подтверждения;
- `totalSize` не объявлял `cxx_name`, поэтому объём корзины не показывался.

**Копирование в корзину (P0, риск потери данных):**
- копия не синхронизировалась с диском перед удалением источника: при сбое
  питания данные могли исчезнуть **из обоих мест**;
- `read_dir().flatten()` молча пропускал нечитаемый элемент, после чего
  исходное дерево удалялось целиком.

**Фильтр:** `applyNow` обращался к несуществующему `caseBox` →
`ReferenceError` при каждом нажатии «Aa».

**Счётчик элементов:** `nlink−2` — это число подкаталогов, а не элементов.
Теперь при открытии свойств каталога выполняется точный подсчёт.

**Инфраструктура:** `build.rs` не отслеживал `application.cpp`, поэтому правки
главного C++ файла **не вызывали пересборку** — Cargo писал «Finished», а
работал старый бинарник. Теперь отслеживается весь каталог `cpp/`.

### Понижено в реестре (35 → 29 `met`)

`REQ-OPS-064/065` (корзина), `REQ-META-028` (счётчик), `REQ-META-033`
(`EntryMeta` не используется вне тестов), `REQ-SEARCH-002` (span не доходит до
UI), `REQ-I18N-029` (сравнение по отображаемой строке).

### Осталось открытым

- `REQ-VIEW-031`: заголовок получает сохранённые ширины, **строки — нет**;
  проба теперь честно сообщает об этом вместо ложного PASS.
- `HICS_FM_SMOKE_TRASH` падает (2 → 1 PASS) **и на исходном HEAD** — это не
  регрессия этого среза, но дефект.
- `BlobPopup` — мёртвый компонент, как ранее `TreeView`.

Тесты: 648, 0 падений. Реестр: **29 met, 239 partial, 1610 unassessed** (1878).

## Открытый дефект: второй Delete не доходит до обработчика (29.11.2026)

`HICS_FM_SMOKE_TRASH` даёт 1 PASS вместо 2. **Дефект воспроизводится на исходном
HEAD** — это не регрессия какого-либо среза.

### Что доказано экспериментом

| Факт | Как проверено |
|---|---|
| Первый Delete (без модификатора) доходит | `DEL:` в обработчике, `mods=0` |
| Второй (Shift+Delete) **не доходит до QML** | `SHOWPERM` не вызывается, `DEL:` появляется один раз |
| Событие при этом **доставлено и принято** | `sendEvent=1 accepted=1` |
| Фокус корректен | `focusObject=typeAheadInput`, `owner=QQuickTextInput`, `parent=FileView` |
| Окно активно | `window->isActive()=1` |
| Выделение установлено | `selectedCount=1` перед отправкой |

### Что прочитано в исходниках Qt

`qquicktextinput.cpp`, `QQuickTextInput::event`, ветка `QEvent::ShortcutOverride`:
при `modifiers == NoModifier || ShiftModifier` клавиша `Key_Delete` **принимается**
(`ke->accept(); return true;`). То есть `TextInput` заявляет себя владельцем Delete
до того, как событие дойдёт до `Keys.onPressed`.

### Что НЕ подтвердилось

- `Keys.onShortcutOverride` на буфере **не вызывается** — счётчик в обработчике не
  сработал ни разу.
- `Keys.priority: Keys.BeforeItem` не помог.
- `handleViewKey` и `onShortcutOverride` — обе правки откачены как недоказанные.

### Следующий шаг (не начинать с правки)

Проверить, **какое именно** событие видит `QQuickTextInput` при втором нажатии:
поставить `eventFilter` на `window` в C++ и распечатать последовательность
`ShortcutOverride` / `KeyPress` с типом получателя. Только после этого выбирать
между: `readOnly` на буфере, переносом type-ahead на отдельный приём клавиш или
явной маршрутизацией в C++.

Правки без этого понимания запрещены: три попытки подряд были гипотезами.

## Исправление предыдущего отчёта: диагностика была невидима (29.11.2026)

**Ошибка метода, а не продукта.** В прошлом отчёте я утверждал, что «обработчик
`Keys.onPressed` не вызывается», опираясь на `console.warn` из QML. Проверка показала:
**в offscreen-прогоне QML `console` вообще не выводит ничего** — ни `console.warn`,
ни предупреждений QML. Пустой вывод интерпретировался мной как «обработчик не вызван».

Это делает недействительными выводы того отчёта, где я опирался на QML-логи:
- «`SHOWPERM` не вызывается»,
- «`DEL:` появляется один раз»,
- «`BUF:` не появляется»,
- «`PRE-SWITCH` не печатается».

**Что подтверждено и остаётся в силе** (это печаталось из C++, а не из QML):

| Факт | Доказательство |
|---|---|
| Оба нажатия доходят до окна | C++ `eventFilter`: `KEY PRESS key=16777223 mods=0`, затем `mods=33554432` |
| Модификатор Shift корректен | `33554432 = 0x2000000 = Shift` |
| События приходят уже `accepted=1` | в том же фильтре |
| Первое удаление в корзину выполняется | проба проверяет диск |
| Второе (Shift+Delete) не открывает диалог | `exit 465` |

**Найденный структурный дефект QML** (в коммите HEAD, не мой):
в `FileView.qml` блок `Keys.onPressed` (стр. 287) был объявлен с отступом уровня
элемента **внутри** `TextInput`, из-за чего `onTextEdited` и
`onInputMethodComposingChanged` оказывались у `root`, а не у буфера. Исправление
структуры (перенос блока на уровень буфера) применял и откатил: оно **не устранило**
дефект, то есть вторая причина остаётся не найденной.

**Следующий шаг:** трассировать исключительно из C++ (`eventFilter`, логи в
`check()`), не опираясь на QML `console`. Считать QML-логи пригодными только после
того, как они реально появились в выводе.

## Политика деградации при нехватке места (29.11.2026)

Реализовано по вашему решению: при достаточном месте — безопасный путь, при нехватке —
прямой режим с явной маркировкой.

### Что сделано

`core/copy_space.rs` — решение вынесено из работы с файлами, проверяется числами:
- `needed_bytes()` округляет потребность вверх до блоков аллокации (тысяча файлов по
  одному байту стоит тысячу блоков, а не один);
- `headroom()` резервирует 1 % тома, но не меньше 64 МиБ;
- `choose_mode()` выбирает `Safe` / `Direct` и называет причину;
- `direct_mode_allows()` запрещает прямой режим для существующей цели.

`backend-local/space_mode.rs` измеряет **каталог назначения** через `statvfs` и передаёт
числа в решение. `copy.rs` получил `direct_copy`: запись в финальное имя через `O_EXCL`,
удаление созданного при ошибке, `fsync` перед успехом.

### Найденный по ходу дефект собственной реализации

Первая версия передавала в решение размер `0`, а измеряла сам файл, а не каталог. Оба
числа были неверны, и решение принималось бы наугад. Исправлено: размер берётся из
`symlink_metadata` источника, пространство — у родительского каталога.

Второе: `O_TMPFILE` создаётся лениво, поэтому открытие staging-файла **проходит** на
полном диске, а `ENOSPC` наступает на первой записи. Откат по ошибке открытия был мёртвым
кодом; теперь режим выбирается **до** начала по измерению.

### Проверено на реальной ФС

Смонтирован tmpfs 256 КиБ, заполнен до 96 %: `needed=32768`, `available=45056`. Копия
32 КиБ в этих условиях завершается — прямой режим действительно задействован.

`copy_space::tests` (7) и `tests/copy_space.rs` (2). Мутациями проверено, что тесты
падают при: трактовке неизвестного места как безопасного, удалении резерва, отмене
округления по блокам.

657 тестов, 0 падений. Реестр: **35 met** (+6: REQ-OPS-944…947, 949, 953).

## Прямой режим в журнале и отчёте (29.11.2026)

Продолжение среза `REQ-OPS-944…955`. Режим теперь не только вычисляется, но и
фиксируется.

### Что сделано

- `CopyReceipt` получил поле `safety: CopySafety` (`Staged` / `Direct`). Это отдельно
  от `method`, который описывает путь передачи: buffered-копия не то же самое, что
  копия без staging.
- backend помечает `Direct`, когда писал сразу в финальное имя.
- `engine.rs` записывает это в журнал как `StepDone.unsafe_direct` — **из отчёта
  бэкенда, а не из предположения**. Поле `Option`-подобное (`skip_serializing_if`),
  поэтому старые записи читаются как прежде.
- добавлен `MutationKind::CopyFileUnsafe` с `is_unsafe()`: восстановление отличает
  копию, которая могла быть прервана, от атомарной.
- `ENOSPC` в прямом режиме останавливает запись на первом отказе и сообщает, сколько
  байт было записано и что частичный файл удалён.

### Проверено

`journal::unsafe_direct_tests` (2): staged-шаг **не** несёт marker, direct — несёт,
marker переживает сериализацию, запись без поля читается как staged. Тест падает,
если убрать `serde`-атрибуты — проверено мутацией.

659 тестов, 0 падений. Реестр: **38 met** (+3: 950, 954, 955; 951 → partial).

### Остаётся открытым

`REQ-OPS-948` (предупреждение в интерфейсе **до** начала), `REQ-OPS-952`
(перепроверка места перед каждым элементом набора), `REQ-OPS-951` (показ итога
пользователю). Это срез интерфейса: сейчас режим известен модели и журналу, но
диалог копирования его ещё не показывает.

## Предупреждение о режиме в диалоге копирования (29.11.2026)

`REQ-OPS-948` → `met`. Интерфейсная половина политики: режим виден **до** начала.

### Что сделано

Вместо строки, собранной в Rust, отчёт теперь отдаёт `copySafety` (`safe`/`direct`) и
`spaceWarningKind` (`short`/`unknown`/`unreadable`), а текст строит QML и переводит
как все остальные строки.

Кадр подтверждает: одно сообщение, читаемо, по-русски —

> Недостаточно места для безопасного копирования: нужно 12,60 ГБ, доступно 8,30 ГБ.
> Копия будет записана напрямую, и прерывание может оставить неполный файл. Продолжить?

### Найденные по ходу дефекты

1. **Предупреждение было захардкожено по-русски** в Rust — сломало бы i18n.
2. **Кадр показал дублирование:** два предупреждения подряд говорили одно и то же
   разными словами. Второе оставлено только для случая «размеры неизвестны», где
   первого недостаточно.
3. `copy_safety` по умолчанию была пустой строкой — для копии, не дошедшей до проверки
   места, это читалось бы как «неизвестно». Теперь `safe`, потому что staging и есть
   поведение по умолчанию.

Все три видны только при реальном запуске: ни компилятор, ни тесты их не ловят.

### Проверено

`HICS_FM_SMOKE_SPACE_WARNING` (4 PASS) проверяет, что `copySafety=direct`, вид
предупреждения задан, и **видимая** подпись называет последствие при `phase=6` и
`processed=0`. Кадр просмотрен.

659 тестов, 0 падений, строгий Clippy, все гейты PASS. Реестр: **39 met**.

### Остаётся

`REQ-OPS-951` (показ итога после прямого копирования) и `REQ-OPS-952` (перепроверка
места перед каждым элементом набора) — обе `partial`.

## Перепроверка места и итог прямого режима (29.11.2026)

**`REQ-OPS-952` → `met`.** Оценка на старте — прогноз, поэтому батч перепроверяет
место по ходу:

- `core::batch_space` решает для каждого элемента; элемент, который больше не влезает,
  **останавливает** батч;
- неизмеренный диск — `Unknown`, никогда `Room`;
- батч, которому пользователь **явно разрешил** продолжение, перепроверку игнорирует —
  иначе подтверждение в диалоге было бы бессмысленным.

**`REQ-OPS-951` — `partial`.** Отчёт считает прямые копии отдельно, и диалог показывает
«%n файл(ов) записаны без промежуточной копии и могут оказаться неполными». Но
поверхность для *завершённой* прямой копии ещё не проверена GUI-пробой.

### Дефект, найденный существующими тестами

Два теста упали на моём изменении, и **оба были правы**:

1. `space_confirmation_precedes_mutations` — я игнорировал `allow_low_space`, то есть
   перепроверка отменяла решение пользователя. Исправлено.
2. `preflight_pause_finishes_inflight_stat` — утверждал, что измерение места делается
   **ровно один раз**. Это кодировало старое поведение, которое требование как раз
   запрещает. Тест обновлён.

### Проверено

`copy_space::batch_tests` (5, все падают при подложенном дефекте) и `copy_job` (20).
664 теста против 659 в базе — прирост мой. Строгий Clippy, все гейты PASS.
Реестр: **40 met**.

Оговорка: промежуточный замер показал 648 — это был прогон **во время компиляции**,
а не потеря тестов. Проверил повторно на неподвижном дереве.

## Колонки списка: одна геометрия (29.11.2026)

**`REQ-VIEW-031` → `met`.** Разобрано четырьмя параллельными срезами в отдельных
git worktree с последующей интеграцией.

### Что было на самом деле

Первый диагноз «ячейка 14 px» был неверен. Настоящих причин оказалось четыре:

1. `Label` имени с `Layout.fillWidth` раздувал ряд до 1052 px при сумме колонок 876,
   и раскладка сжимала Size/Modified/Type до текста — отсюда «14 px».
2. Строка вообще не читала `columnWidths` до пересоздания делегата: ячейки стояли на
   дефолтах 90/140/150, пока заголовок был на 120/180/64.
3. Заголовок содержал 8-пиксельный handle ресайза как ребёнка `RowLayout` с
   `preferredWidth: 1` — ручная арифметика `rightMargin: columnGap - 3`, дававшая
   дрейф 22 px.
4. Проба не могла этого поймать: она печатала «REQ-VIEW-031 open» и безусловный PASS.

### Что сделано

- `FileView` — единственный источник ширин и `columnGap`; их читают оба layout.
- handle ресайза вынесен из `RowLayout` и привязан к слоту Modified: доля в раскладке
  ноль.
- спейсер иконки удалён из слота Name заголовка: строка рисует иконку **до** слота,
  поэтому слоты заголовка и строки разной ширины по построению.
- проба сравнивает реальную сцену: Size/Modified/Type совпадают по x и ширине точно,
  Name — по правому краю (левый край отличается на ширину иконки намеренно).

### Доказательства

Проба **дискриминирует**: подмена `sizeColumnWidth` на литерал даёт
`the Name column ends at 676,0 but the row's ends at 719,0` и exit 619.

Кадры ru и en просмотрены глазами: все четыре заголовка стоят над своими колонками,
«Текстовый докум…» эллипсится корректно, «Plain text document» влезает целиком.

658 тестов, 0 падений, строгий Clippy, все гейты PASS. Реестр: **43 met**.

## Shift+Delete и предупреждение анкора (29.11.2026)

### REQ-OPS-062 → met: причина найдена

`event.matches(StandardKey.Cut)` на этой платформе совпадает с **Shift+Delete**,
поэтому ветка вырезания съедала жест постоянного удаления до `case Qt.Key_Delete`.
Диалог не открывался, и Delete молча не делал ничего.

Доказательство бисекцией (агент wave2-c):
```
key 16777223 mods 0        -> cut? false -> доходит до case Delete -> PASS
key 16777223 mods 33554432 -> cut? true  -> return, case Delete НЕ достигнут
```

Фикс: `Key_Delete` минует проверку Cut; Ctrl+X не изменился.
`HICS_FM_SMOKE_TRASH`: **1 PASS → 4 PASS**.

Мои прошлые гипотезы (`Keys.onShortcutOverride`, `Keys.priority`, самописная
маршрутизация в `FileView.qml`) оказались неверны и откачены: я искал, кто съедает
событие в Qt, тогда как его съедал **собственный** `StandardKey.Cut` в продукте.

### Предупреждение анкора блокировало все пробы

`ListHeader.qml` ставил `anchors` на ребёнка `RowLayout` и анкорился на сиблинга
ячейки. Предупреждение `Detected anchors on an item that is managed by a layout`
уходило в warnings-гейт, и **ни одна** GUI-проба не давала PASS.

Фикс (агент wave3-d): handle вынесен сиблингом layout-контейнера, позиция считается
через `mapToItem`; `headerTypeSlot` возвращён внутрь `RowLayout`.

Проверено: `VIEWS` 2 PASS (было 0), `TRASH` 4, `COLUMNW` 2, `GALLERY` 2, `TREE` 2,
`FILE_CLIPBOARD` 2, `KEYS` 2, `MOVE` 2.

### Открыто

`CUT_VISUALS` таймаутит, и **не** из-за правки Cut: проверено на отдельном worktree
с коммита до фикса — там тоже таймаут. Дефект существовал раньше.

## Волна 2: обнаруженные циклы и что из них следует (29.11.2026)

### Два агента застряли, и оба — по разным причинам

1. **Переделывание одной проверки шесть раз.** Агент по доступности шесть раз
   переписывал одну и ту же GUI-проверку (модальный диалог), перебирая поведение Qt
   методом проб. Нужно было закоммитить checkpoint и остановиться.
2. **Сорок минут отладки по стухшему бинарнику.** Второй агент правил
   `application.cpp`, `cargo build` рапортовал успех, а объектный файл оставался
   старым. Все промежуточные выводы были артефактами.

Оба случая обнаружились бы за первые 20 минут. Правило записано в `AGENTS.md`
(пункт 6 — пульс раз в 20 минут, пункт 7 — стухший бинарник).

### Дефект сборки, найденный по следам второго случая

`smoke_mime.inc` включался в `application.cpp`, но не входил в
`rerun-if-changed`. Теперь `build.rs` перечисляет **все** `.inc` в `cpp/`
автоматически. Проверено: `touch smoke_mime.inc` → `Compiling hics-fm-qt` (раньше
было 0 пересборок).

### Что дала волна

- `REQ-OPS-062`: Shift+Delete → 4 PASS.
- Предупреждение анкора (`Detected anchors on an item that is managed by a layout`)
  убрано — оно рубило **все** GUI-пробы на warnings-гейте.
- Доступность: 5 из 6 проверок зелёные (дерево как Table с именами и описаниями,
  курсор `focused`, сетка как List, модальный диалог с именем, ошибка Assertive).
  Шестая (прогресс-милстоуны) красная — причина известна и локальна.
- Проброс viewport-API в `AccessibilityHost.qml` — без него `VIEWS` падала с exit 142.

Пробы после слияния: `VIEWS` 2, `TRASH` 4, `COLUMNW` 2, `KEYS` 2, `MOVE` 2,
`A11Y` 0 (ожидаемо). 658 тестов, 0 падений, гейты PASS.

### Осталось

`A11Y` — прогресс-милстоуны (~3 строки). Переводы новых строк доступности в ru/en,
кадр и `read_image`, clippy. Статусы требований доступности **не повышались**:
доказательств GUI-пробой нет.

## Рабочее окружение: только диск (29.11.2026)

`/tmp` на этой машине — tmpfs, то есть RAM. Дважды его заполнение вешало систему
пользователя и роняло приложения. Рабочие копии и сборки переведены на `/var/tmp`
(btrfs):

```sh
export WORK=/var/tmp/dpfm/<срез>
export CARGO_TARGET_DIR=/var/tmp/dpfm/target-<срез>
```

Правила очистки tmpfs удалены как ненужные: освобождать RAM больше не требуется,
а правило уборки уже привело к удалению живого worktree и потере незакоммиченной
работы. Осталось одно ограничение — перед `git worktree remove` проверить, что агент
завершил, `git status` пуст и в каталоге нет сборки.

### Итог волны

- `REQ-VIEW-052`: выход из Columns возвращает в папку, на которой открыта цепочка
  (раньше `setMode` брал `activeLocation` курсора и уводил в подпапку).
- Пробы после слияния: `VIEWS` 2, `TRASH` 4, `KEYS` 2, `MOVE` 2, `COLUMNW` 2,
  `GALLERY` 2. 657 тестов, 0 падений.

## Доступность: проверка, которая не могла пройти (29.11.2026)

### Дефект в проверке

`HICS_FM_SMOKE_A11Y` падал на **любом** завершении копирования с сообщением
«announced a completion it never started», ни разу не поискав старт. Кроме того,
второе задание harness (2 записи, для проверки Assertive) считалось вторым стартом
задания под тестом.

Переписано как состояние по одному окну объявлений: один старт, до трёх вех, одно
завершение. «Copying started» без числа — корректное сообщение, когда задание не может
посчитать записи (в фикстуре копируется одна).

**Проверено, что дискриминирует:** удаление объявления старта даёт `start=0` и провал.

### Дефект в продукте, найденный кадром

Баннер ошибки упирался в края окна и выходил за скругления: `anchors.margins` у
родительского `ColumnLayout` не ограничивает `Layout`-ребёнка. Поверхности нужны
собственные отступы. Кадр после правки: баннер с отступом 12 px и целыми углами.

### Результат

`REQ-A11Y-025/026/027/028` → `met`. `HICS_FM_SMOKE_A11Y` — 2 PASS.
674 теста, 0 падений, все гейты PASS. Реестр: **48 met**.

## Двуязычность по всему проекту (29.11.2026)

Работа по доступности добавила 17 строк, и они не были переведены. Более того,
скрипт добавил их в **корень** `.ts`, а не внутрь `<context>`, и `lrelease` отказался
собирать файл — `Unexpected tag <message>`. Ошибка нашлась только прогоном
`lrelease`, а не чтением.

Исправлено: все 17 строк переведены, плюралы сохранены тремя формами
(`numerusform`), оба каталога собираются — **484 записи, 0 незавершённых,
968 сообщений** проверено.

### Дефект в самой проверке

`HICS_FM_SMOKE_A11Y` искал английское слово `started` и запасное `запущено`,
тогда как перевод — «начато». В русской локали проверка падала. Теперь признак
старта — префикс сообщения, а не слово: текст принадлежит QML, а не тесту.

**Проверено в обоих языках** и проверено, что дискриминирует: удаление объявления
старта даёт `start=0` и в ru, и в en.

658 тестов, 0 падений, все гейты PASS.

## Доступность: доказательство 008/009/011/012/016 (29.11.2026)

Требования были реализованы в прошлой волне, но не доказаны: ни прогона в обоих
языках, ни кадров, ни статусов. При доказательстве нашлись **три дефекта**, каждый
из которых делал честную формулировку невозможной.

### Дефект 1: оба языка мерили русский UI

`scripts/gui-smoke.py` в блоке `if a11y_probe` жёстко ставил
`LANGUAGE=ru, LANG/LC_ALL=ru_RU.UTF-8` **после** общего блока `HICS_FM_UI_LANGUAGE`.
Прогон `HICS_FM_UI_LANGUAGE=en` давал побайтово тот же вывод, что `ru`, и печатал
русские строки в «английском» прогоне. Теперь язык берётся из `HICS_FM_UI_LANGUAGE`
(по умолчанию `ru`), и строка опубликованных описаний различается как положено:

- ru: `Текстовый документ, 11 B, modified 15.11.2023`
- en: `Plain text document, 11 B, modified 11/15/23`

### Дефект 2: строка публиковала свою декорацию (REQ-A11Y-012)

У каждой строки в дереве было **два** ребёнка: подпись имени (голое «folder») и
текст типа («Папка» / «Plain text document»). AT читал имя и тип дважды и ходил по
чисто визуальным элементам. Помечены `Accessible.ignored`: фон строки, подпись
имени, бейдж Cut, размер, дата, тип и подпись под иконкой (`FileDelegate.qml`),
плита шапки и разделитель колонок (`ListHeader.qml`), подчёркивание при наведении
(`HeaderCell.qml`). После правки строка не публикует ни одного ребёнка.

Проба это доказывает, а не верит маркерам: у каждой опубликованной строки
перебираются accessible-дети, любой — выход 731. **Проверено, что
дискриминирует**: снятие маркера с текста типа или с подписи имени даёт exit 731.

### Дефект 3: у дерева не было контейнера (REQ-A11Y-011)

`accessibilityContainerRole` уже отвечал `"list"` для режима `tree`, и комментарий
над ним описывал дерево как List, но контейнера не существовало вовсе. Добавлен
`treeContainer` — сиблинг-`AccessibilityHost`, создаётся только в режиме дерева.

Обёрнуть само дерево (положить `FolderTree` внутрь `Item`) **нельзя**: twisty в
делегате должен быть прямым потомком `ListView` для `delegateModel.itemsIndex`, а
второе дерево внутри первого попадает в ту же область — `Ctrl+4` открывал не то
дерево, TREEREAL падал с exit 725. Это поймано прогоном, не чтением.

Проба читает роль у опубликованного контейнера для каждого режима: Details —
Table, сетка — List, дерево — List (лог `a11y: tree container=List folder=home`).
Этап 2 переписан как машина состояний с опросом: старый ждал `modeReady`, который
сжигался проверкой сетки, и делил с деревом один бюджет попыток.

### Дефект 4: ни один тест не спрашивал, есть ли строки в каталогах

Проба читает **один** каталог за прогон и только тот текст, который данная строка
произвела. Строка, которой нет ни в одном каталоге, проходит: Qt откатывается на
английский исходник, и описание строки выглядит правдоподобно. Так и вышло:
`Contents of folder %1`, `%1, sorted by %2`, `%n entries` и `Quick view: %1` не
было в обоих каталогах, а проба рапортовала ru и en зелёными.

Добавлен `crates/hics-fm-qt/src/catalog.rs`: читает **отгружаемые** `.ts` и отвечает
на вопрос Qt (есть ли этот source в этом контексте) для 12 строк контейнера, строки
и модального диалога. Отвергает отсутствующий контекст, отсутствующий source,
незавершённый перевод, потерянный `%1`/`%n`, а `%n`-строку с менее чем двумя
формами множественного числа. **Проверено, что дискриминирует**: подмена одного
source на несуществующий валит тест с именем контекста, source и причины.

Два факта про контексты, которые тест фиксирует явно: строки контейнера
извлекаются из `HicsFileManager.qml` (FileView только читает переданные свойства),
а `modified %1` и пара `Quick view` лежат под `HicsFileManager`, а не под
`FileDelegate`/`QuickView`.

### Фокус модального диалога (REQ-A11Y-016)

Проба верила собственному отчёту `a11yOpened(true)`. Теперь она читает **фактический**
`activeFocusItem()` окна и требует, чтобы открытый диалог его содержал; иначе —
exit 734. **Проверено, что дискриминирует**: принудительно ложное условие даёт
`a11y probe: the keyboard focus is not inside the dialog`. Возврат фокуса после
закрытия по-прежнему доказывается (exit 717).

### Границы доказательства

- Диалог, который проба открывает и закрывает, — **QuickView**. Остальные восемь
  модалов двигают и возвращают фокус тем же кодом (`onOpened` / `returnFocusItem`),
  но проба их не открывает.
- REQ-A11Y-012: доказано для видимой строки и шапки дерева. Корневые панели
  (боковая панель, заголовки колонок Columns, подвал) пробой не перебираются.
- Дерево и сетка доказаны по опубликованному контейнеру (роль и имя), строки — по
  Details: Qt не даёт `Item`у списка публиковать строки без замены роли.
- Кадры, просмотренные через `read_image`: /var/tmp/dpfm/a11y-en.png (дерево,
  строка с фокусом в en), a11y-ru.png (то же в ru), qv-ru.png (QuickView на
  `file2.txt` в ru, реальный прогон QUICKVIEW). **Чего нет на кадрах:** модального
  диалога, открытого самим прогоном A11Y — к моменту снимка он уже закрыт и
  печатается ошибка про буфер обмена. Модал на кадре — другой прогон, другого
  процесса; что он и есть превью, в кадре не читается (заголовок у попапа
  отдельный), видна только подсветка `file2.txt`.

### Результат

`REQ-A11Y-008/009/011/012/016` → `met`, у каждого — evidence и граница.
Реестр: **53 met**. `HICS_FM_SMOKE_A11Y` — 2 PASS в ru и в en.
TREEREAL, VIEWS, GALLERY, COLUMNS, KEYS — PASS. Тесты: 684, 0 падений
(гейты PASS).

### Нестабильный тест, не относящийся к срезу

`operations::move_tests::crossfs_copy_is_journaled_and_keeps_the_source` падает с
`Error: Io(Os { code: 11, kind: WouldBlock })` примерно раз в три полных прогона
`cargo test -p hics-fm-qt --lib` (в одиночку и в составе `operations::move_tests` —
всегда PASS). **Тот же тест с тем же сообщением падает на базе этого среза**
(detached worktree на `HEAD~6`, отдельный `target/`): дефект существовал до волны,
его файлы срез не трогает. Не исправлен здесь — это чужой срез (`operations.rs`,
`/dev/shm`), и править его вслепую ради зелёной цифры нельзя.

## Волна 96: доступность доказана, найдены дефекты в доказательстве (29.11.2026)

### Что закрыто

`REQ-A11Y-008/009/011/012/016` → `met` (5 требований). `REQ-META-118` (маркер ACL)
и `REQ-META-013` (число ссылок) → `met`. Итого реестр: **55 met**.

### Четыре дефекта, без которых «met» был бы ложным

1. **`gui-smoke.py` жёстко ставил `ru` после `HICS_FM_UI_LANGUAGE`** — прогон «в en»
   мерил русский интерфейс. Мой дефект. Теперь язык берётся от вызывающего.
   Доказано различием: `Папка, modified Только что` против `Folder, modified Just now`.
2. **Строка публиковала декор** — имя и тип как accessible-дети, AT читал их дважды.
   Это и есть нарушение `REQ-A11Y-012`.
3. **У дерева не было контейнера вовсе.** Обёртка ломает `delegateModel.itemsIndex`,
   поэтому контейнер сделан сиблингом, а не родителем.
4. **Ни тест, ни проба не требовали наличия строк в каталогах.** Строки контейнера
   живут в `HicsFileManager.qml`, а не в `FileView.qml`. Добавлен `catalog.rs` —
   парсер `.ts` с проверкой по контексту и 6 тестами (проверено, что дискриминируют).

### ACL: доказательство через независимый oracle

Маркер `+` проверен через **`setfacl` как внешний инструмент**: маркер выключен →
`setfacl -m u:nobody:r` → маркер включился. Кадр подтверждает `rw-r--r--+ (0644)`
и блок ACL с `user:nobody:r--`.

Попутно исправлено: NSS-запросы шли в UI-потоке и могли вешать диалог на LDAP.

### Границы, записанные честно

- Кадр модального диалога внутри `A11Y` снять нельзя: popup-заголовок не попадает
  в захват окна, а к снимку диалог уже закрыт.
- `REQ-A11Y-012` доказан для видимой строки и шапки; корневые панели не перебираются.
- `REQ-META-005` оставлен `partial`: остаток — редактор прав, это мутация, отдельный срез.

695 тестов, 0 падений, все гейты PASS.

## Волна 97: три среза, дефект пробного ввода, нестабильная фикстура (29.11.2026)

### Главное: в offscreen Qt клик без движения не доставляется

Два среза **независимо** упёрлись в одно: нажатие без предшествующего `MouseMove`
не доходит до элемента. Часть проб двигает указатель, часть нет — 38 мест отправки
кликов в 7+ файлах. Записано в `AGENTS.md`.

### Rubber-band: три реальных дефекта продукта найдены и исправлены

1. **Двойная конверсия координат.** `QQuickHandlerPoint.scenePosition` **сценовые**,
   а код конвертировал их как FileView-локальные. Нажатие на заголовок приходило
   внутрь вьюпорта и запускало рамку с чужого нажатия.
2. **Рамка не вставала на точку нажатия** — `onActiveChanged` читал уже уехавший
   `scenePosition` вместо `pressPosition`.
3. **Поверхность перекрывала строки** — объявлена после `Loader` с `anchors.fill`,
   поэтому обработчики фона забирали каждое нажатие. `z: -1` исправляет.

Плюс проба сама маскировала дефекты: при `!bandActive` **вызывала `bandPointer`
напрямую**, то есть стартовала рамку без события указателя. Убрано.

`BAND` по-прежнему красная (stage 3): DragHandler активируется и деактивируется на
ходу. Требования `REQ-SEL-036…040` **не повышены**.

### Редактор прав: backend готов, GUI заблокирован

`fchmod` на удерживаемом дескрипторе, 10 тестов (symlink → отказ, цель не тронута;
FIFO → отказ; setgid/setuid сохраняются; `fchmod` на `O_PATH` = EBADF).
`REQ-META-005` остаётся `partial`: мышиного доказательства нет из-за дефекта пробного
ввода, а дёргать кнопки инвокаблом — не доказательство пользовательского пути.

### Моя ошибка, стоившая времени

Посоветовал агенту симлинк `target` → `target-b`. Через симлинк moc не находит
исходники по относительным путям, сборка падает с 24 ошибками, а проба при этом
крутится на **старом бинарнике** и даёт ложный PASS. Симлинк как способ обойти
`CARGO_TARGET_DIR` — запрещён; собирать надо в дерево worktree.

705 тестов, 0 падений, все гейты PASS. Реестр: **55 met** (не менялся).

## Rubber-band: что установлено и где остановились (29.11.2026)

Требования `REQ-SEL-036/037/038/040` **не закрыты**. Ниже — что доказано, чтобы
следующий заход не начинал с нуля.

### Доказано измерением

- Проба `HICS_FM_SMOKE_BAND` проходит stage 1 (заголовок не начинает рамку) и
  stage 2 (нажатие на строку выделяет её, рамку не начинает).
- Stage 3 (настоящий drag): `beginBand` отрабатывает, `band` создан
  (`bandStart=(1034,411)`), но `bandRect` остаётся пустым.
- **Centroid-события приходят**: счётчик, добавленный внутрь `onCentroidChanged`,
  показал 11 вызовов. Прежний вывод «`centroids=0`» был артефактом пробы: она читала
  свойства `bandCentroidUseful`/`bandCentroidCount`, которых **в QML не существует**,
  и `undefined` давал 0.

### Где расхождение

Внутри `onCentroidChanged` `active` равно `false`, и `root.band` равно `null`, тогда
как C++ в тот же момент читает у `rubberBandDrag` свойство `active` как `true`.
Одно из двух: либо `findChild` в пробе достаёт другой объект, либо `active` читается из
разных контекстов. Это и есть единственный оставшийся вопрос; продукт трогать раньше
времени нельзя.

### Испробовано и НЕ помогло

- убрать `backgroundDrag.grabPointer = false` из `bandPointerRelease`;
- перенести `DragHandler` из поверхности с `z: -1` на корень `FileView`;
- `dragThreshold: 0` — **ломает** stage 1 (рамка начинается с нажатия на заголовок).

### Дефект вёрстки, найденный и оставленный открытым

`PropertiesDialog.qml`: octal-строка рисуется на ~55 px ниже расчётного и обрезана
сверху. Гипотеза «вложенный `contentItem: ScrollView`» проверена **и опровергнута**:
при её применении диалог становится пустым, потому что `ScrollView` без `contentItem`
не имеет высоты. Правка откачена, кадр дефекта сохранён в истории агента.

705 тестов, 0 падений. Реестр без изменений.

## Найдена настоящая причина поломки rubber-band (29.11.2026)

Два раунда ушли на координаты, порог drag и `active` в контексте обработчика.
Причина оказалась проще и была на виду:

```
qrc:/hics/files/FileView.qml:489: Error: Cannot assign to non-existent property "grabPointer"
```

`QQuickDragHandler` в Qt 6.12 **не имеет** свойства `grabPointer`. Строка
`backgroundDrag.grabPointer = false` в `bandPointerRelease()` бросала исключение при
каждом отказе от нажатия, и обработчик оставался нерабочим до конца сессии.

### Почему это не находилось

- Диагностику печатал C++ (`std::fprintf`), а QML-ошибка идёт в `qml:`-канал, который
  в offscreen **не печатается в stderr** при типичном запуске. Я смотрел не туда.
- Проба читала `handler->property("active")` — свойство существует и возвращает `true`,
  потому что ошибка возникает в **другом** обработчике (`onActiveChanged` → `else`),
  а не в самом свойстве.
- Правило `AGENTS.md` про отслеживание `hics-fm-qml`-предупреждений было, но я его не
  применил к этой пробе.

### Исправлено

Строка удалена, комментарий объясняет, почему она была неверна. QML-ошибок в прогоне
больше нет (`Cannot assign` → 0 совпадений).

Пробы после правки: `SELECTION` 2, `PROPERTIES` 2, `VIEWS` 2, `COLUMNS` 3,
`CLICKOPEN` 1 (part A).

`BAND` и `CLICKOPEN` part B по-прежнему красные — но теперь это дефект логики, а не
сломанный QML.

705 тестов, 0 падений, все гейты PASS. Реестр: 55 met (без изменений).

## Rubber-band: выделение работает, отмена нет (29.11.2026)

### Доказано

`HICS_FM_SMOKE_BAND` доходит до последней проверки: рамка рисуется
(`rect=(8,30,21,112)`), попадает в строки и **выделяет их** —
`selection after Escape 3:1,1,1`.

### Причина, найденная замером

`beginBand` вызывался **несколько раз за жест**: `active` обработчика переключается
во время перетаскивания, и каждая активация заново снимала baseline. Замер:

```
b2s0; b2s0; b471s3; esc; r3;
```

Третья активация сняла baseline, когда уже были выделены 3 строки (`s3`, 471 байт),
поэтому Escape «восстанавливал» селекцию самой рамки, а не исходную пустую.

### Что осталось

Не закрывать рамку на промежуточной деактивации, но закрывать на настоящем
отпускании. Проверенное:

- `PointerHandler.Ungrab` **не существует** — сравнение всегда false
  (замер: `handlerReleased` остаётся false весь жест).
- `centroid.pressedButtons` объявлено в `qquickhandlerpoint_p.h`, но в момент
  `active=false` тоже не даёт признака отпускания.

Нужен иной сигнал конца жеста: вероятно, `TapHandler.canceled` соседа или счётчик
событий отпускания в C++.

### Что исправлено в этом раунде (в коммите)

- `selectSources` получает снимок через новый `sourcesSnapshotForRows`, а не голые
  URI — модель отвечала `-1`.
- Попадания считаются в `updateBand` через `itemAtIndex`, а не читаются из
  `bandHits` делегатов, чьи привязки пересчитываются позже.
- `base` хранится строкой, без повторного `JSON.stringify`.

705 тестов, 0 падений, все гейты PASS.


## Интеграционная перепроверка рамки и приёмочных проб (29.11.2026, root)

База проверки: `ba2db1b`. Три свежих агента отдельно проверили продукт, GUI-пробы
и реестр; затем независимые исполнители исправили QML, BAND и CLICKOPEN fixtures.
Оркестратор собирал и запускал проверки последовательно по Cargo, на дисковом
`/var/tmp/dpfm/target-base`, с private HOME/XDG и TMPDIR на btrfs.

### Доказанные исправления

- Qt `grabChanged` получает transition первым, QEventPoint вторым; enum берётся
  из PointerDevice. Завершение обрабатывается на реальном Released, а не на любом
  active=false. Qt сбрасывает active до grabChanged и может сбросить centroid до
  окончания события: нулевой сброс не считается движением; финальная позиция берётся
  из QEventPoint. API сверены с установленными Qt 6.12 headers/qmltypes и исходниками.
- Baseline выделения фиксируется один раз. Escape восстанавливает его; последующее
  отпускание не публикует отменённые попадания. Ctrl добавляет при release, Shift
  использует стартовую базу, Alt/Meta не запускают рамку.
- Геометрия хранится в content coordinates настоящего ListView/GridView. Loader
  содержит AccessibilityHost, поэтому его собственный отсутствующий contentItem
  нельзя использовать как цель mapToItem. Старый побочный bandTouched удалён.
- Пустой набор попаданий действительно очищает выделение. Snapshot передаётся
  в формате существующего API, а не массивом голых URI.
- Новое нажатие на строке/фоне отменяет ожидающее открытие до release.

BAND на финальном коде: PASS. Сценарий проверяет широкий drag, Escape при удержании
и release после него; узкое пересечение только последней строки без её центра;
точные наборы для Replace/Ctrl/Shift, игнорирование Alt/Meta, освобождение рамки,
header/row-click/sub-threshold негативы. Кадр просмотрен глазами.
Evidence: `/var/tmp/dpfm/root-source-final-band.log`,
`root-source-final-band.png.band.png`. Это управляемая offscreen/software проба,
а не доказательство host HICS/Hyprland/native input, GPU или полного VIS.
SELECTION, VIEWS и INPUT проверены отдельными GUI-запусками на том же бинарнике
(`/var/tmp/dpfm/root-source-final-*.log`).

### CLICKOPEN остаётся открытым — без ложного PASS

Убраны ошибки самой пробы: connect к сигналу FileView вместо окна, смешение pending
с фактической активацией, запрет штатного открытия после интервала, случайные double
taps между независимыми кликами, неверная передача координат MouseMove. Удерживаемое
новое нажатие проверяется отдельно от нового клика, который может образовать release.
Wheel завершается ScrollEnd, viewport получает отдельный readiness этап.

Часть «single_click_open=false» и отмена ожидания движением/клавишей/новым нажатием
проходят. Полная CLICKOPEN остаётся FAIL 835: фоновый клик не снимает выделение.
Временная диагностика показала delta press/tap=0/0 у backgroundTap в этом сценарии;
последний зарегистрированный tap принадлежит предыдущей строке. Перенос handler
к Loader не исправил результат и ОТКАЧЕН как неподтверждённый; counters удалены.
Не объявлять это доказанным дефектом Qt/offscreen или причиной z-order без нового
независимого воспроизведения. Evidence: `/var/tmp/dpfm/root-source-final-clickopen.log`;
диагностический прогон — `root-clickopen-stage.log`. Нужна проверка реальной доставки
ввода и отдельная native fixture. Позитивное delayed opening и двойной клик в части B
пока не достигнуты в полном сценарии; исправление их oracle не является PASS.

Дополнительный открытый риск: pendingOpenRow хранит индекс, а не EntryId/generation;
смена порядка/каталога до timeout не должна открыть другой объект. Пользовательская
настройка single-click-open ещё не завершена. Рамка тоже требует Icons/scrolled/native,
nonempty Escape baseline, Ctrl+Shift, model-change и полной negative-target матрицы.

### Инфраструктура проверки

Исправлен ложный REQ-ENG-007 gate: упоминание `.qml` в комментарии рядом с include_str
каталога `.ts` не означает встраивание QML. Узкий lexical scanner проверяет реальные
пути include_str и QML в строковых литералах; семь parser tests включают положительные
и отрицательные fixtures. Это не полный Rust macro expansion и не обещание анализа
произвольных вычисляемых путей. Проверка canonical qrc-ссылок не менялась.

Перенос временных fixtures на btrfs выявил три старых тестовых предположения о nlink:
backend metadata, core count и Qt properties. Каталог btrfs может иметь nlink=1,
поэтому эвристика отсутствует, хотя STATX_NLINK присутствует. Тесты теперь проверяют
реальное поле/маску и обязательный точный count, сохраняя строгие проверки nlink-2
для ФС с этой семантикой. Production формулы не менялись. Также устранены старые
unused import/dead helper/useless conversions, мешавшие строгому Clippy.

### Реестр

SEL-002/003/036/037/038/039/040 переведены из unassessed в partial с scoped evidence
и явными gaps. Новых met не добавлено: 55 met, 242 partial, 1581 unassessed из 1878.
Это прогресс проверяемости, не процент завершённости продукта. Полная исходная цель
и все VIS остаются обязательными.

Итоговые gates этого прохода: app build terminal 0
(`/var/tmp/dpfm/root-band-final-build.log`); workspace suite audit terminal 0
(`/var/tmp/dpfm/root-band-suite-final4.log`: 704 libtest ok, 0 ignored, 7.9 s test
phase, 15.0 s prebuild; observed SKIPPED=3 включает helper self-test, точный счётчик
условных пропусков недоступен); строгий Clippy workspace/all-targets/all-features
`-D warnings` terminal 0 (`/var/tmp/dpfm/root-band-clippy-accepted.log`); fmt,
requirements, translations (1014 messages), Motion, symbols, contrast и 7 parser
fixtures PASS. У C++ остаются старые warnings unused probe locals; это не утверждение
о полностью warning-free C++ build. CLICKOPEN FAIL 835 указан выше и не скрывается
этими зелёными gates. Никаких установок/перезапуска оболочки/push не выполнялось.
Бинарник GUI: SHA256 `8487141b67fdff8699c0aba64fdae66e69d64252cc82644f90f8717ee1dec44f`.

## 2026-11-29 — identity-bound delayed opening, native background input, retained Trash

Этот раздел supersedes предыдущий FAIL 835 и диагноз «pending хранит только индекс».
Сохранены model + raw URI/identity snapshot, строка разрешается на timeout; sort,
refresh, navigation и смена проекции отменяют ожидание. HoverHandler.pointChanged
обновляется также от кнопок: обновление внутри captured delegate больше не отменяет
нормальный delayed click. Уход за реальные границы отменяет его.

Native trace показал не потерю события, а DECLINES после exclusive grab ListView.
Общий BackgroundTap теперь имеет экземпляр в каждом фактическом viewport List/Grid,
где handlers обрабатываются до mousePressEvent списка. Loader не равен viewport.
Временные counters удалены; build tracking включает новые .inc автоматически.

Приёмка на бинарнике SHA256
`760c9bc32e5589330f11d64d0be2d63246e26f711b18c6997d8e85b400228857`:
- `/var/tmp/dpfm/wave-final-clickopen.log`: полный CLICKOPEN PASS, включая default
  select-only, cancellations, одно delayed opening и ровно одно double-click opening.
- `wave-final-pending_open.log`: actual row click, sort с изменением URI строки,
  replacement+refresh, mode, navigation не активируют устаревший объект; затем
  положительный контроль открывает нужный каталог ровно один раз.
- `wave-final-band.log`: существующая строгая рамочная проба PASS без ослабления oracle.
- `nb8/result.json` и `nb9/result.json`: terminal passed/app exit0, реальные wl_pointer
  от контролируемого custom Weston15 модуля к actual root, selection 0→1→0 и PNG.
  Кадр nb9 просмотрен: читаемый интерфейс, focus outline отличается от selection,
  Selected 0 of 3. Это не host Hyprland/физическое устройство, native Grid/drag или GPU.
  В nb9 движение со строки уже отменяет pending: причинность именно BackgroundTap
  этим сценарием не изолирована. Native positive opening/double-click не проверены.

Субагенты дали независимый review кода и реестра. Новых met нет: 55 met, 242 partial,
1581 unassessed. Settings UI, все проекции, замена объекта до model refresh и прежняя
расширенная матрица рамки остаются открытыми. Исторические свидетельства не удалены.

Cross-FS Trash больше не удаляет источник по изменяемому pathname после копирования.
Fallback сохраняет source + созданную copy/info, возвращает Published, не success;
Qt объясняет сохранённый источник, потенциально неполную копию, URI и причину на ru/en.
Creation ownership начинается только после успешного создания, initial EEXIST не
присваивает чужой объект. Для directory fsync используется читаемый directory FD,
не O_PATH. Детали и нерешённые namespace/metadata/crash/claim/retirement/relative-Path
контракты описаны в `docs/implementation/TRASH.md`; полного trash-spec PASS нет.
13 unit tests PASS (`trash-retained-unit2.log`). В изолированном checkout намеренная
мутация опасного удаления после copy заставила обе retention проверки упасть на
source/replacement assertions (`trash-retirement-mutant.log`); это класс-мутация,
не естественное воспроизведение исходного HEAD. Мутация снята, checkout восстановлен.

lrelease обоих каталогов без предупреждений; устранены duplicate Owner и неверные
английские plural forms (en2, ru3); QM обновлены. Translations PASS 1014 messages.
Fmt, requirements, Motion, contrast, symbols, 7 suite-helper и 10 runtime unit tests
PASS. Строгий workspace/all-targets/all-features Clippy terminal0
(`/var/tmp/dpfm/wave-identity-clippy.log`); старые C++ unused probe warnings остаются.
Первая полная suite (`wave-identity-suite.log`) FAIL: старый cross-FS тест ожидал
только refusal вместо Published. При разборе найден опасный cleanup целого mount
trash root; его изоляция исправляется отдельно до повторного запуска. Этот FAIL
не маскируется локальными PASS. Итог повторного прогона фиксируется ниже.

### Итог приёмки на окончательных исходниках

Опасный cleanup mount trash удалён. Sandbox — уникальный TempDir с восстановлением
XDG_DATA_HOME и mutex до завершения cleanup. Cross-FS integration использует дисковые
workspace/var-tmp каталоги, проверяет недоступность ambient mount trash без мутации;
неизвестное окружение пропускается через общий test_support counter. Предполагается
отсутствие concurrent admin mutation mount root. В текущем окружении file и directory
fallback реально выполнены, Published/source/copy/info oracle PASS; explicit external
tree fixture пропущена, потому что HICS_FM_TEST_TRASHLESS_MOUNT не задан.
`trash-isolated-final.log`: 26 libtest ok, из них один условный skip; один прежний
дублирующий file test удалён. Это не 26 доказанных пользовательских сценариев.

Второй suite выявил falsepositive source audit: suffix от trash() до EOF включал
fs::rename из identity-swap unit fixture. Gate ограничен rustfmt top-level body,
fail-closed при отсутствующей границе; отдельная lexical negative fixture проверяет,
что production rename после вложенного блока по-прежнему обнаруживается. Это не
полный Rust parser и не runtime race proof; behavioral no-clobber tests сохранены.

Финальный `wave-identity-suite-accepted.log`: terminal0, 708 libtest ok, ignored0,
7.9s test phase, 1.0s prebuild; observed SKIPPED messages4 включают helper self-test,
точный aggregate conditional skip count пока недоступен. Итоговый строгий Clippy
`wave-identity-clippy-accepted.log`: terminal0. Fmt/diff-check PASS. Message-route
`trash-partial-message.log`: 1 PASS с source-kept + URI + diagnostic assertions.
Визуальные runtime исходники после уже принятых CLICKOPEN/PENDING/BAND/native
запусков не менялись; их бинарник и SHA приведены выше. Новые изменения затронули
только backend test isolation/source gate и документацию. Установка и shell не менялись.

## 2026-11-29 — persisted view policy, relative Trash Path, catalog gates

Три независимых среза реализованы в отдельных worktree; оркестратор собирал,
интегрировал и проверял результат. Дополнительный read-only review нашёл граничный
рост сериализованного конфига; root также нашёл блокирующее открытие FIFO. Оба
исправлены с негативными тестами. `config.toml` version1 хранит boolean
view.single_click_open, default false; один async PreferencesModel управляет обеими
панелями. Сохраняются unknown keys/comments, invalid/version bytes сохраняются в
no-clobber backup перед явным repair. Автоматическая startup migration, другие
семейства настроек и interprocess writer lock пока не реализованы.

Функциональная приёмка на SHA256
`3dd1c24fc1e1453a911033515015c8963e5848d338d2cd0e0ba235473a9ff62d`:
- `/var/tmp/dpfm/pref4/result.json` (en normal), pref6/result.json и pref7/result.json
  (ru 640x480): фактический клик меню, Down/Space с наблюдением activeFocus,
  separate-process readback, обе split-панели, explicit version repair с byte-exact
  backup oracle, failed-save banner и сохранение прежней effective policy.
- pref5 read-process превысил 18s timeout во время concurrent suite. Лог до probe
  пуст; причина не установлена. Два отдельных serial прогона pref6/pref7 прошли;
  это не основание объявлять причину найденной или обещать отсутствие startup flake.
- Первый клавиатурный trial pref3 FAIL: root ошибочно предположил End navigation.
  По исходнику Qt6.12 меню реализует Up/Down; проба исправлена без изменения product
  behavior. Этот trial не считается acceptance evidence.
- `preferences-unit-final.log`: 5 PASS, включая точный лимит1MiB, growth refusal без
  замены source, FIFO без writer/nonregular refusal, unknown/comments, backup/reload.
- `trash-relative-path.log` и suite: 3 contextual Path tests PASS. Home raw-name
  list→reread→restore проверяет реальные bytes; unknownbase не угадывается. Actual
  per-mount restore не проверен. Детали в TRASH.md.
- `pref-final-clickopen.log`, `pref-final-pending.log`, `pref-final-band.log`: PASS
  на финальном бинарнике. Native Icons ng3/ng4 result.json terminal passed в обоих
  режимах single-click; реальный wl_pointer, контролируемый custom Weston, не host.
  Отмена после перемещения на фон не изолирует BackgroundTap от hover exit.

Full suite `preferences-suite-final.log` terminal0: 716 libtest ok, ignored0,
8.1s test phase/18.5s prebuild, observed SKIPPED4 включает helper self-test, точный
aggregate conditional skip count пока недоступен. Строгий Clippy
`preferences-clippy-final.log` terminal0; старые C++ unused probe warnings остаются.
Fmt, diff-check, требования, motion, contrast, symbols, 8 catalog regression fixtures,
7 suite-helper и 10 runtime tests PASS. lrelease без warnings: 517 messages per
language, общий translation gate1034. Gate учитывает Qt identity/disambiguation/ID,
en2/ru3 и полные placeholders; не заменяет lrelease.

Реестр: 55 met, 248 partial, 1575 unassessed из1878. CFG001/002/003/005/006/007
оценены как partial, новых met нет. Кадры меню и ошибки просмотрены: функционально
доступны в normal/narrow, но **визуальная приёмка переключателя режимов не пройдена**.
Пользователь прямо отверг стандартные checkbox-пункты режимов как несоответствующие
Material3 Expressive. Это обязательный следующий визуальный срез; текущие PASS
не означают полного VIS или визуальной завершённости settings/menu. Требование
усилено в AGENTS.md. Никаких установок, shell changes или push не выполнялось.


## 2026-11-29 — Expressive View menu и системная приёмка

AGENTS.md §7 закрепляет Material 3 Expressive / HICS как обязательный критерий.
Пять стандартных checkbox-индикаторов заменены единым HicsMenuItem с Material
Symbols, checked tertiary surface, отдельным focus ring и состояниями press/hover.
Клавиатурный путь остаётся нативным MenuItem. Подробности и границы —
`implementation/EXPRESSIVE_VIEW_MENU.md`. Это не полный PASS VIS всего приложения.
M03 исправлен: opacity получает FastEffects, scale — FastSpatial; прежде opacity
использовала spatial overshoot. Шрифт меню использует HICS point-size, не px.

На бинарнике SHA256 `72f7ec97d32c2a0f210ed64451eb6035c00984e18ad5dab29a6419506315ea5f`:
`/var/tmp/dpfm/expressive-final-{en,ru,dpr,large}.log` — PASS реального root,
пять pointer choices, exclusive radio state, toolbar glyph, Down/Space и press motion.
Варианты: en normal; ru 640x480 reduced motion; DPR1.5; ru640 controlled200% font.
Кадры normal/narrow просмотрены; это компонентный stress, не глобальная настройка
крупного текста и не аппаратный замер плавности на пользовательском композиторе.

`viewmodes-header-fixed.log` PASS на предшествующей сборке: фактический optional
preview/footer и QuickView, дочерний каталог Columns→List, cursor/selection, сортировка
и геометрия ручки. Восстановлены реальные API и достижимость старой VIEWMODES-пробы;
наличие прежней пробы само по себе не доказывало выполнение всех её стадий.
Новая HEADER_GEOMETRY выявила потерю grab после первого движения; текущий FAIL
не засчитан как успех. Точные значения — `header-trace-proof.log`.

Независимый read-only review выявил отдельный долг Columns→Tree: позднее восстановление
FolderModel selection не импортируется в собственное выделение FolderTree, которое
читает модель лишь при создании. Нужен пользовательский oracle tree selection,
а не только FolderModel.selectedCount. REQ-SEL-028 остаётся partial.
View store debounce также не доказывает запись при немедленном выходе: getter JSON
и Back/Forward не заменяют отдельный процесс и файловый oracle.

`expressive-system-suite.log`: terminal0, 720 libtest ok, ignored0, test phase8.3s;
observed SKIPPED4 включает self-test helper, точное число conditional skips неизвестно.
Первый strict Clippy выявил два u64→usize cast в новых bounds tests; исправлены
checked conversion, повторная проверка требуется. Static motion/contrast14pairs,
translations1034, requirements1878, symbols, fmt, 8catalog и7suite-helper PASS.
До сверки этой волны реестр: 55met/248partial/1575unassessed.


Продолжение приёмки: трасса HEADER_GEOMETRY локализовала grab loss: фоновой
DragHandler охватывал заголовок, а bandMayStartAt выполнялся лишь после takeover.
Ввод фона теперь ограничен областью ниже заголовка, ручка держит свой press.
`header-grab-proof.log` проходит два движения +20/+40, stationary held event и
resize окна во время press, без изменения selection/создания band. Пока FAIL на
следующей стадии double-click: отдельно проверяется корректность event sequence
фикстуры; не объявляется ни успешным auto-fit, ни новым продуктовым дефектом.
`header-regression-band.log` PASS полного существующего band scenario;
`expressive-preferences-final.log` и pref12/result.json PASS ru640: реальная
прокрутка к пункту, сохранение, restart readback и failed-save state.

Strict Clippy `expressive-system-clippy-final.log` terminal0 после checked conversions;
прежние C++ unused-variable warnings в smoke остаются. Второй double-click press
отсутствовал в новой фикстуре: последовательность исправлена по фактическому Qt6.12
input delivery (press/release/second press/dblclick/release), не вызовом autoFit напрямую.

Сверка реестра: REQ-VIEW-050 met только за доступность Columns по умолчанию;
REQ-SEL-028 partial за доказанный узкий переход и оставшийся Tree/sort/filter scope.
Итог: 56met/249partial/1573unassessed. Это не процент готовности продукта.


Финальная HEADER_GEOMETRY: `/var/tmp/dpfm/header-acceptance.log` terminal0,
два движения, stationary event, controlled held window resize, неизменность
selection и отсутствие band, double-click estimate auto-fit 90→130→128,
child152 и реальные Back/Forward с выравниванием строк. Это in-process model
restoration; сохранение view_store на диск отдельным процессом не доказано.
Финальный бинарник SHA256
`117974e55aacecdbf9d3495a4c5d8495d7e41ea18c17235f792e93ab1110ec36`.
`expressive-pending-final.log` PASS: sort/refresh/mode/navigation cancel,
обычное открытие ровно один раз. Matrix меню выше выполнен до финальных
header-only изменений; меню и Motion после него не менялись.
`expressive-accepted-en.log` terminal0 на этом финальном SHA: повторная приёмка
пяти menu choices, radio semantics, клавиатуры, glyph и press motion.

## 2026-11-29 — selection owner handoff и normal-exit view persistence

Три независимых задания: QML handoff, Rust shutdown persistence и read-only контракт
приёмки; пишущие агенты работали в отдельных worktree. Root интегрировал, писал
реальные GUI-пробы и единолично запускал все сборки/Cargo/GUI последовательно.

- FileView переносит location-bound identity snapshot в готовый FolderTree после
  проверки источников моделью; промежуточное model selection очищается. Прямой
  press/новый выбор отменяет pending, в том числе без изменения selectedCount.
  Lifecycle busy/refresh cancellation delayed-open не отменяет handoff сама.
- Дебаунс настроек вида дополнен flush после остановки QML и drain операций, в
  остатке существующего общего2s бюджета. Blocking writer сохраняет lock даже
  после timeout async waiter. Atomic tempfile больше не использует предсказуемый
  путь, по которому File::create мог следовать чужому symlink.

Runtime binary SHA256
`51466eaa9c0e3ec622bd02a8ec049189c5becccff4723c6f37e279201de03570`.
`selection-handoff-before.log`: фактический FAIL первого Columns child→Tree,
правильный child location, actual view selectedCount0 и snapshot[]. После fix
`selection-handoff-after.log` и `selection-handoff-ru.log`: PASS полного chain
Columns child→Tree→List(Down/Space)→Icons→Tree, URI+physical identity, actualview
selection и cursor, after-frame barrier. en normal, ru640/reduced; кадры просмотрены.
Более поздняя keyboard стадия усилена после baseline; первый failing oracle не
менялся. Это не весь негативный matrix смены inode/выбора до async callback.

`view-flush2/result.json` terminal passed: реальный header drag90→137, normal quit
requested0ms после input, независимый Python disk read и новый app process actual
header137. Corrupt source остаётся byte-identical после edit/exit; восстановление
fixture вручную не выдаётся за продуктовую функцию repair. Проверена именно ширина
колонок, не все persistent fields и не SIGKILL/power-loss/blocked filesystem.
Writer symlink regression входит в unit suite, differential old-writer run отдельно
не выполнялся. Подробности в VIEW_STATE_LRU.md и VIEWS_AND_PREVIEW.md.

`handoff-regression-{pending_open,clickopen,band,header_geometry,viewmodes}.log`:
пять отдельных GUI PASS. `handoff-suite.log` terminal0:721 libtest ok, ignored0,
7.8s test phase/13.7s prebuild. Observed SKIPPED4 включает self-test helper; точный
conditional aggregate по-прежнему неизвестен. Fmt, diff-check, requirements1878,
translations1034, motion31QML и contrast14pairs PASS.

REQ-SEL-028/031 остаются partial: Tree→Columns не импортирует selection; nested/mixed
Tree→flat пока теряет непредставленные источники. Это незакрытые дефекты требований,
не разрешённое ослабление спецификации. Реестр56met/250partial/1572unassessed;
новых met в этом проходе нет. Полная спецификация и VIS не объявляются завершёнными.
`handoff-clippy.log` terminal0: workspace/all-targets/all-features strict -D warnings,
offline/locked. Прежние C++ unused smoke-variable warnings остаются; новых Rust
lint failures нет. Никаких установок, изменений shell или push не выполнялось.

## 2026-11-29 — обратный handoff в Columns и следующий системный приоритет

Fresh агент реализовал Columns import в отдельном worktree; два read-only агента
проверили архитектуру nested selection и сохранение конфигурации. Root прочитал
контракты, интегрировал44bb4f0 и один запускал все сборки/GUI/Cargo.

`FileView` ставит pending canonical location/snapshot ДО замены Loader; ready Columns
передаёт их собственному active FolderModel с identity admission, затем находит
cursor по URI и обновляет cache. User intent отменяет перенос. Root probe дополнен
обратным Tree→Columns и отдельной проверкой существования flat viewports.

`columns-import-before.log`: ожидаемый FAIL на projection4 Tree→Columns,
actual selection[]=0 при правильном каталоге. `columns-import-after.log`: PASS.
`columns-far-before.log` и `columns-import-ru-far.log`: PASS chain
Columns child→Tree→List(Down/Space)→Icons→Tree→Columns с102-child fixture, End
выбирает дальний файл, final delegate centre находится в actual Columns viewport.
En normal и ru640/reduced; кадры просмотрены. Подозрение по исходникам на отсутствие
прокрутки к далёкому курсору не подтвердилось — extra positioning fix не добавлен.
Final runtime SHA256
`187ecb619ba4002432969dfe04f26b536eeea4ffa4489d51b3a65cb5c73f45a5`.
`columns-regression-{pending_open,clickopen,band,header_geometry,viewmodes}.log`:
пять отдельных GUI PASS. `columns-import-suite.log` terminal0:721 libtest ok,
ignored0,7.8s test phase/9.6s prebuild; observed SKIPPED4 включает helper self-test,
точный aggregate conditional count неизвестен. Fmt/diff-check, translations1034,
requirements1878, motion31QML, symbols PASS. Новых met нет:56/250/1572.

Nested/mixed selection ещё не соответствует полному SEL028/031; документация прямо
требует общий Rust owner и retained items при фильтре. Не заменять это исключением
«невозможно представить» или скрытым расширением destructive operation targets.
Подробные контракты и нерешённая UI/operation policy — SYSTEM_GAPS_2026_11_29.md.

Следующий приоритет — реальная потеря views.json при неверной схеме. Root отдельно
воспроизвёл ordinary header edit+normal exit с `{"global":[],"views":[]}`: source
перезаписан вместо отказа; это воспроизведённый **дефект**, не успешная проверка.
Evidence `/var/tmp/dpfm/view-schema-loss/result.json`. Также review нашёл потерю
unknown fields/version и поиск вложенного поля по substring. Следующий срез обязан
проверить/исправить этот importer/writer контракт; normal-exit PASS предыдущего
прохода не доказывал schema/forward compatibility. Установок/shell changes/push нет.
`columns-import-clippy.log` terminal0: workspace/all-targets/all-features,
offline/locked, -D warnings. Старые C++ unused smoke-variable warnings остаются.

## 2026-11-29 — views.json integrity и сохранение filter selection

Два пишущих среза в отдельных worktree: view_store schema/writer и model/refresh
selection retention; третий агент проверил acceptance/backwards-compatibility.
Root прочитал diff, убрал lint-invalid expects через follow-up автора, интегрировал,
форматировал model.rs, написал/проверил GUI-пробы; все Cargo/build/GUI шли последовательно.

View document: строгие прямые serde_json поля заменили substring parser. Все записи,
типы и version проверяются до разрешения записи. Missing-version legacy читается;
успешный writer публикует version1. Неподдерживаемая версия/тип, ambiguous alias extras
или oversized output не разрешают перезапись. Unknown JSON root/global/per-folder
values сохраняются; данные LRU-удалённых записей не держатся в shadow map. Writer
повторно читает source перед merge. Разрешённые core ranges сохранены; FIFO открывается
nonblocking и отказывается как nonregular. Нет interprocess lock/CAS и полного repair UX.

`view-integrity-before.log` FAIL wrong-schema на старом коде. Финальный independent
multi-process driver `view-integrity-final2/result.json` terminal passed: реальный
header input90→137/137→184, normal quit, внешнее чтение файла, UI нового процесса;
syntax/schema/mixed-record/version999/wrong-field refusal с byte-identical source;
nested known names не затеняют direct fields, unknown values переживают edit+restart.

Filter selection: скрытые живые IDs сохраняются; visible count/command targets не
расширяются. Rebuilt C++ SelectedRole восстанавливается; refresh повторно применяет
filter и reconcile по всем entries. Rename/Move/trash/permanent delete используют
видимое подмножество. Общий Rust owner между Tree/Columns/панелями и полный retained
handoff остаются открытыми; эти частные fixes не закрывают SEL028.

`filter-retention-before.log` FAIL роли оставшейся видимой строки на старом коде.
`filter-retention-final.log` en и `filter-retention-live-ru.log` ru640/reduced PASS:
actual pointer A+B, Ctrl+K/typeB, count1/snapshotB, Rename/cancelB, clear→A+B actual
selected roles, owned hidden A deletion+F5, filter survives refresh, surviving snapshotB.
GUI видит counts/snapshots/delegates; private orphan-ID pruning проверен helper/code,
не прямым GUI introspection. Кадр ru просмотрен; новых визуальных композиций нет.

Trials: root сначала ожидал totalCount2 после удаленияA, забыв shared .private;
на самом деле refresh завершился, correct total4→3. Это исправление фикстуры, не
продукта. Первый ru aggregate assertion не разделял отсутствующий/pooled delegate
и его role. Новый oracle использует ListView.itemAtIndex + ожидание layout. Точный
единственный источник того aggregate failure не доказан; нового дефекта payload
cache не заявляем. Assertions identity/count/role не удалены. Подробности:
FILTER_SELECTION_RETENTION.md, VIEW_STATE_LRU.md.

Runtime final SHA256
`e9b5a776deb10617b6176375782be9b7318ab036cc4bf4fbe4270d6dddf13d32`.
`integrity-regression-{pending_open,clickopen,band,header_geometry,viewmodes,filter,
viewstate,globalview,selection_handoff}.log` — девять отдельных GUI PASS.
`integrity-retention-suite.log` terminal0:727 libtest ok, ignored0,9.6s testphase,
9.4s prebuild. Observed SKIPPED4 включает helper self-test; точное число conditional
skips не известно. `integrity-retention-clippy.log` terminal0 strict workspace,
all-targets/all-features, offline/locked, -D warnings. Старые C++ unused probe warnings
остаются. Fmt/diff-check, requirements1878, translation1034 +8fixtures, motion31QML,
contrast14pairs, symbols и7suite-helper tests PASS. Реестр56met/250partial/1572unassessed,
без новых met. Установок/shell changes/push нет. Полная спецификация/VIS не завершены.

### Финальное уточнение integrity: непрозрачные JSON values и совместимость codec

Дополнительный реальный edit/restart oracle обнаружил округление unknown2^100+1
в первоначальном Value-based merge: `view-integrity-precision-before.log` FAIL.
Финальный view document хранит unknown nodes как RawValue; известные прямые поля
декодируются типизированно. Standard serde map visitor отвергает повторяющиеся
прямые schema keys; opaque вложенные unknown-объекты сохраняются дословно. Alias
extras объединяются только disjoint/byte-identical; даже форматно различающиеся
unknown aliases консервативно несовместимы, а не сравниваются через float.

Включён существующий serde_json/raw_value feature и прямая зависимость serde;
новых пакетов/версий нет, lock diff — только serde dependency hics-fm-qt.
Metadata --offline --locked PASS. Проверен эффект feature на Value deserializers:
codec снимков источников переведён на raw typed fields, чтобы private-marker
обёртки не расширили прежнюю строгую схему. Limits/URI/identity admission сохранены;
добавлен negative regression record/identity/birth/whole-array wrapper и missing
nullable fields. Owner-private report renderer остаётся на прежнем Value+validator;
review не нашёл privilege bypass, не заявляет универсальную format equivalence.

`integrity-opaque-suite.log` terminal0:730 libtest ok, ignored0,8.3s testphase/
13.7s prebuild. Включает disk tests unknown huge integers/long decimal/1e9999/private
object keys, duplicate schema source preservation, codec markers. Observed SKIPPED4
содержит helper self-test, точное conditional aggregate неизвестно.
`integrity-opaque-clippy.log` terminal0 strict workspace/all-targets/all-features,
offline/locked,-D warnings (1m38s); старые C++ unused smoke warnings сохраняются.

Runtime source-specific evidence: на SHA2e0042b7f6eb805b591211b67f833f94c0701f1806d63d3719b3ebf9d0f7d880
`opaque-regression-{filter_retain,pending_open,band,header_geometry,viewmodes,filter,
viewstate,globalview,selection_handoff}.log` PASS девяти сценариев; CopyJob trial
остановился в старой фикстуре выбора destination, не в JSON/source decoder.

Fresh агент исправил только COPY_JOB block, патчи90c672a/c5806a7 интегрированы
без перезаписи остальных частей application.cpp. Вместо arbitrary currentItem:
rowUri→itemAtIndex и pointer hover/press/down/release, Popup.opened/frame readiness,
quiet destination model, общий monotonic input clock для mouse/wheel, observed
moving=false и ready grab. Навигация остаётся пользовательским onClicked; никаких
прямых openDirectory ради PASS. Исходный trial не доказывал product defect.

Final binary SHA256
`f19d46b1b5a450c3a10224d92030fd5e8f7b52018cb3ca231332b8e693f7454d`:
`view-integrity-signed-off/result.json` passed (включая huge unknown counter,
реальные width edits/disk/new process); `copy-delivery-signed-off.log` en и
`copy-delivery-final-ru.log` ru640/reduced PASS actual file copy, no-clobber retry,
source/conflict preservation, journal identities/terminals, report scrolling,
Escape/close focus. Кадр узкого отчёта просмотрен. Между matrix730 и final runtime
менялся только GUI probe delivery; production Rust/QML не менялись.

Статус требований не повышен:56met/250partial/1572unassessed. Общий Rust owner,
полный retained handoff между проекциями, config backup/migration/repair UI и
полное визуальное соответствие всех экранов остаются открытой целью.

## 2026-11-29 — общий pane-owned selection и защита от позднего переноса фокуса

Историческое ограничение выше про отсутствие общего Rust owner больше не описывает
текущий код. Подключён `SelectionContext<LocalIdentity>` для Tree/Columns/List/
Icons/Gallery с retained URI+identity, общими anchor/lead и parent observation
authority. Подробный контракт, подключённые проверки и ограничения:
`docs/implementation/SHARED_SELECTION_2026_11_29.md`.

Root подтвердил скрытое A + видимое B, mixed-parent Tree, collapse/возврат между
видами, immutable visible-only dialog, независимость панелей и физический Clear all
активной панели. Hidden-band сценарий проверяет Escape/late release, Ctrl/Shift и
controlled structural cancellation. FilterBar перенесён в layout над списком;
нативный mode selector использует HICS surfaces вместо чужого белого Qt style.

Для меню видов уточнены внешние углы choice-группы по HICS, парный цвет выбранной
кнопки, реальные hover/focus/pressed кадры с frame barriers. Controlled scheduling
проба воспроизвела потерю popup focus при reduced motion; автоматический mode/Loader
handoff теперь сохраняет нового владельца фокуса. Поведение стрелок native Menu
не переписано. Это не объявление полного M3 Expressive/VIS соответствия.

REQ-SEL-028/031 остаются partial с новым evidence, остальные статусы не повышены:
56 met / 250 partial / 1572 unassessed. Открыты полная scroll history, реальный
Miller LRU eviction, clipboard frozen identity, полная active-pane routing и
остальные требования спецификации. Итоговые логи/hash текущей приёмки зафиксированы
в отчёте среза: 741 тест, strict Clippy и два GPU runtime маршрута PASS.


## 2026-11-30 — frozen-source rename continuation

Tab/Shift+Tab фиксируют соседа до сортировки и продолжают rename только после
авторитетного commit и публикации проекции; boundary/no-op/errors/repeat-submit/
post-worker Escape проверены. F2 принимает следующий ввод без Timer(0).
Публикация rename/mkdir проверяет frozen identity, owner и актуальность selection
intent вместо выбора совпадения имени. 96 workflow GUI cases и 21 regression case
прошли с независимым disk/journal oracle; общий suite: 771 tests PASS.
Статусы требований остаются partial. Focus-loss commit и полная native IME/AT,
filter/remote/VIS матрица остаются открыты. Подробности, red-first и ошибки setup:
[RENAME_WORKFLOW_2026_11_30.md](implementation/RENAME_WORKFLOW_2026_11_30.md).
