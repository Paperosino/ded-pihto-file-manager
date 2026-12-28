# Дерево, колонки и быстрый предпросмотр

Интеграционный срез от 28.11.2026. Это описание реализованных границ, а не полная
приёмка глав 04/10 или всех VIS. Работа разделена между тремя агентами; сборка,
интеграция и GUI-пробы выполняются оркестратором.

## Дерево

`Ctrl+4` создаёт `FolderTree`. Дочерний каталог читается асинхронно, на один уровень,
с ограничениями 100000 записей / 16 MiB. Точные байты имени сохраняются в URI;
тип дочерней записи поступает из backend, а не угадывается по корневому списку.
Поздний ответ предыдущего дерева отсеивается по epoch. Модель уведомляет QML
об изменении строк. Ошибка чтения отличается от пустого каталога и допускает retry.
Caret имеет самостоятельную цель 32 px. Есть локальные current/selection,
мышь, Ctrl/Shift и навигационные клавиши. При сворачивании потомка current и
скрытое выделение переходят к предку по явной политике компонента.

Ограничение: операции над вложенным выделением дерева ещё не подключены к общей
модели операций. Перенос между видами также не сохраняет всё локальное состояние
дерева. Поэтому наличие дерева не доказывает полный VIS-090.

## Колонки

`Ctrl+3` и меню создают `ColumnsView` на существующих `FolderModel`. Каждая модель
кэша закреплена за одним каноническим URI; Back/Forward/Backspace/адресная строка
маршрутизируются через контроллер, не меняя каталог под прежним ключом кэша.
Общие файловые действия используют модель активной колонки.

Есть общий горизонтальный viewport, отдельные вертикальные списки, выделение
активной колонки и изменение ширины мышью через кнопки/drag. Кэш ограничен 32
моделями, цепочка — 64 колонками. Активные/видимые модели и выполняемые мутации
не вытесняются. Если освободить слот невозможно, показывается ошибка.

Выделение при восстановлении модели проверяется по точному URI и свежему
local identity, а не по повторно использованному EntryId. Пока модель занята,
восстановление откладывается. После вытеснения generation-local cursor/scroll
сбрасываются: полное восстановление положения после eviction пока не заявлено.
При многовыделении правая ветвь не выбирается произвольно. Mouse Shift без якоря
не создаёт диапазон от случайного курсора; keyboard Shift использует прежний cursor.

## Предпросмотр

Space открывает реальный UTF-8 текст или растровое изображение. Старые данные
очищаются до смены имени. Поддержаны PNG/JPEG/WebP/GIF/BMP (первый кадр),
текст ограничен 64 KiB / 40 отображаемых строк (длинные строки переносятся по 200 символов). Есть отмена, поколение запроса, timeout,
ограничение двух helper-процессов и видимые ошибки/неподдерживаемый формат.

Helper получает открытый regular fd, а не путь. Декодирование выполняется вне UI,
с rlimits, Landlock и seccomp; при доступных namespaces используется также bwrap.
Фактический уровень доступен через `PreviewModel.isolation`. При недоступности
механизма он не обозначается включённым. Ошибка декодирования не вызывает
повторного запуска без sandbox. Подробнее: `crates/hics-fm-qt/PREVIEW_INTEGRATION.md`.

Не заявлены PDF/видео/аудио/архивы, полноразмерный zoom/pan, поиск и определение
кодировки, все требования thumbnail/security главы, аппаратная цветопередача.

## Проверки и пределы доказательств

GUI-пробы работают с настоящим QML root и приватными файлами. TREEREAL выполняет
реальные pointer clicks по caret, раскрывает два уровня с raw-byte именем, проверяет
точный URI и соответствие числа QML/backend строк. QUICKVIEW проверяет содержимое
текста, Image.Ready, смену без старого payload и возврат фокуса без запуска файла.
COLUMNS проверяет pointer-навигацию, активную модель общих действий, cache reuse
и выход в список с identity-checked выделением. Готовность данных и кадра проверяется
перед кликом; наличие делегата само по себе не означает готовую интерактивную строку.

Offscreen/software GUI не доказывает нативный Wayland ввод, hardware rendering,
все DPR/RTL/contrast режимы, работу кэша на предельной глубине или полную VIS-приёмку.
Исторические утверждения PASS в IMPLEMENTATION_STATUS не заменяют эти границы.

### Выполненный интеграционный прогон

- `cargo test --offline --locked --workspace`: 555 PASS, включая helper isolation test.
- `cargo clippy --offline --locked --workspace --all-targets -- -D warnings`: PASS.
- `cargo fmt --all -- --check`: PASS.
- Workspace build: PASS; остаются прежние C++ warnings о неполных aggregate initializers.
- QML parse: 27 файлов PASS; motion/token audit PASS; переводы: 710 сообщений PASS.
- COLUMNS: обычная ширина и 640×480, ru, reduced motion; pointer clicks, Copy/Cancel,
  клавиши после закрытия диалога без принудительного фокуса в пробе, cache reuse,
  Alt+Left/Right, Backspace, Back toolbar и выход в список — PASS.
- TREEREAL + QUICKVIEW: совместный прогон ru — PASS; screenshot текста снимается
  после `Popup.opened`, не посреди анимации появления.
- Отдельные регрессии selection, navigation, sort, hidden, typeahead, focus, split,
  real inotify и Trash/permanent delete — PASS. Grid VIEWS — PASS после устранения
  затенения числового свойства `columns` QML Component id с тем же именем.

Объединять произвольные smoke-флаги нельзя: они меняют общий fixture/выделение
в разном порядке. Регрессионные сценарии запускались раздельно. INPUT автоматически
включает необходимую selection-подготовку; pointer targets определяются по реальным
делегатам, а не по координатам до появления заголовка.

- INPUT: реальные pointer targets, модификаторы выделения, контекстное меню,
  Menu/Shift+F10, Escape и PageUp/PageDown — PASS с включённой анимацией. Проба
  ограниченно ждёт `opened` и завершения `visible` при закрытии; анимация продукта
  ради прохождения проверки не отключалась.

### Selection handoff acceptance (2026-11-29)

`FileView` owns a location-bound pending snapshot, waits for listing admission and
the actual loaded tree, then transfers only identity-validated sources to that
owner. Tree selection is not inferred from FolderModel.selectedCount. Explicit
user input cancels pending restoration; lifecycle cancellation of delayed opening
is separate, so busy/refresh/mode signals do not cancel the handoff themselves.

`HICS_FM_SMOKE_SELECTION_HANDOFF` uses actual menu/row input and a frame barrier.
Its fixture has a child file named like a different root file, plus a directory
before it: URI/identity and cursor checks cannot pass by selecting the first row
or the same basename in the wrong directory. Columns child→Tree→List→Icons→Tree
compares semantic source JSON and active-view selection. Tree→List uses native
menu Down/Space. Before the fix the actual Tree selection was empty; after it the
same first transition passes, followed by the complete chain.

Evidence: `/var/tmp/dpfm/selection-handoff-before.log` (expected FAIL),
`selection-handoff-after.log` (PASS) and the rendered final Tree frame, inspected.
The baseline probe's later keyboard stage was subsequently strengthened; the
failing first Tree invariant and its URI/identity oracle were unchanged.

The follow-up below adds Tree→Columns import. Still partial: a nested/mixed Tree
selection is not retained by the current flat root model; it is not falsely matched
by basename, but requires a common owner rather than silent dropping. Replacement-inode and late-new-input scenarios need dedicated GUI
coverage; model identity admission and source review are not a claim of those
runtime passes. This wave does not complete REQ-SEL-028/031 or all view modes/VIS.
These remaining selection losses are unmet requirements, not a waiver permitting
silent dropping of selection in the final product.


### Follow-up: import into Columns (2026-11-29)

The pending snapshot is staged before replacing the Loader. The ready Columns
component imports it into its own active FolderModel, with identity admission and
URI cursor lookup; it also updates its cache snapshot. Navigation/selection intent
cancels the pending transaction. Automatic component setup does not cancel it.

`columns-import-before.log` reproduces actual loss at the final Tree→Columns step.
`columns-import-after.log` passes the full chain after the fix. The extended far
fixture has102 children; End selects the last file, and the final imported delegate
must have its centre inside the actual Columns ListView viewport. Both en normal
(`columns-far-before.log`, filename denotes exploratory test before a considered
visibility change) and ru640/reduced (`columns-import-ru-far.log`) pass. Thus a
suspected offscreen-cursor issue from source review was **not reproduced**, and no
extra positioning change was added solely on that suspicion. Frames inspected.

Nested/mixed and retained/projected selection remain open; see
SYSTEM_GAPS_2026_11_29.md. No full SEL028/031 or global VIS completion is claimed.

## 28.12.2026. Просмотр папки с клавиатуры

REQ-KBD-001, REQ-KBD-131, REQ-TEST-082 K-12. После e26ea940 добавлен
просмотр содержимого локального каталога. До этого Space открывал диалог
с общей подсказкой. Теперь QuickView.showFor создаёт отдельную модель
FolderModel для URI file://. Вызов loadProjection загружает список,
завершение загрузки инициирует выделение элементов в собственной модели.
Контекст выделения основной и дополнительной панели не передаётся.
Каждый делегат ListView публикует имя и факт выделения через Accessible.
Страницы прокручиваются PgUp и PgDown. При смене объекта и закрытии
диалога releaseFolder останавливает наблюдение и освобождает модель.
Ошибки и пустой каталог показываются отдельно. Для нелокальных каталогов
сохраняется прежняя подсказка. Вложенное содержимое рекурсивно не читается.

Для проверки исходника под блокировкой QA выполнить
`bash qa/keyboard/preview.sh APP OUT folder-source` из hics-files с новым
каталогом OUT на диске. Проба создаёт компонент из QuickView.qml в движке
готового приложения. Проверяются два выбранных элемента, переход на пустой
каталог и обратно, освобождение модели и возврат фокуса после Space.
Это не проверяет встраивание QML в бинарник. После пересборки нужен
`bash qa/keyboard/live.sh APP RUN` и наблюдение K-12 на реальной сборке.
При открытии folder должен появиться выбранный inside.txt, при Escape
фокус должен вернуться в исходный список. Общая подсказка не засчитывается.

Первый прогон исходника QuickView.qml на том же движке, что в live run1,
прошёл. При смене каталогов выделение в отдельной модели изменилось
с двух на ноль и обратно на два. После Space модель освобождена, фокус
вернулся, родительское выделение не изменилось. Встроенный в run1 вариант
показывал подсказку и не прошёл K-12. Хеш и результаты остальных маршрутов
приведены в [контроле качества тестов](TEST_QUALITY.md).

В повторном прогоне 11:11 МСК оба исходных компонента загружены на
готовом движке приложения SHA-256
`81e77dd4e82af9e59100dc7a0bf4a8d4ac3d64638308bdc092ad85c7af557079`.
Проверки просмотра, отдельного выделения и возврата фокуса прошли,
как и проверка подтверждения корзины из FileView.qml. После включения
правок в бинарник выполнить полную проверку K/M из 3c5d0117 в новом
каталоге. Идентификатор приложения отличается от первого запуска run1.
