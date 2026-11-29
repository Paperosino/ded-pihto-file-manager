# Постоянный редактор имени во всех проекциях — 30.11.2026

Продолжение [редактора List/Tree](INLINE_RENAME_2026_11_29.md).
Нормативный контракт: `docs/spec/13-interaction.md` §4.2 и §9,
REQ-SEL-022/034/931/932/934/935/939/940, визуальные требования VIS-111…119.
Полный §9 и полная спецификация не объявляются выполненными; статусы остаются partial.

## Итоговое поведение

Один pane-owned TextField существует вне recycled delegates и привязан к live
name slot по frozen URI. Прокрутка и controlled refresh сохраняют поле, draft,
cursor/selection и владельца. Вне viewport используется компактный fallback.
Поле не заменяет всю строку: иконка, тип и metadata исходного объекта сохраняются.

Минимальная ширина кнопок больше не расширяет поле узкой подписи Icons/Gallery.
В узкой области заголовок и действия размещаются отдельно вне исходной карточки;
above/below блок центрируется по фактическому полю с pane clamp. Пользовательский
дефект Gallery center 64 против center 70 устранён: теперь оба center 64.
Supporting/error panel использует читаемую свободную боковую область либо
bounded область сверху/снизу. Реальная высота text viewport не меньше строки
шрифта; проверяются pane/clip bounds и отсутствие перекрытия исходного объекта.
Это использует существующие Theme/Motion и native TextField, без смены motion.

Columns предоставляет фактический nullable viewport активного столбца, реактивный
к появлению его делегата. Явный null не подменяется логическим wrapper.
После rename Columns обновляет подтверждённый cursor snapshot и отсутствующий
anchor, показывает результат и сохраняет позицию; pending (-1) отличается от
missing/replaced (-2). Owner/URI/column и новые действия ограничивают восстановление.
Gallery использует существующий publication lifecycle с новым cursor snapshot.
Успех на диске отдельно проверяется против видимого selected delegate, cursor,
current URI и возвращённого focus владельца проекции.

## Native focus, ошибка и ввод

Qt 6.12 `setReadOnly` перемещает cursor в конец при обоих переходах.
Перед submit сохраняется направленное выделение; после ошибки оно восстанавливается
синхронно через post-native readOnlyChanged(false), с owner/URI/text/attempt,
IME, visibility и актуальным focus owner guards. Повторная операция заблокирована.
Rename не использует Timer(0) для обязательного состояния первого error frame.
[Первичный исходник Qt](https://github.com/qt/qtdeclarative/blob/v6.12.0/src/quick/items/qquicktextinput.cpp#L672-L687).

Qt Popup запоминает необходимость handback до exit transition и возвращает focus
перед closed. MenuControl имеет явный opt-in exitFocusTarget: пока menu ещё владеет
focus, он передаётся действующему внешнему target того же окна до native prepareExit.
Так поздний handback не вооружается. QPointer защищает target и повторно проверяет
само меню после синхронных focus callbacks. Entry/tree/background context menu
настроены постоянно; поздние onClosed refocus удалены. Reopen override сохранён,
другие меню и анимации не изменены.
[Порядок Qt Popup](https://github.com/qt/qtdeclarative/blob/v6.12.0/src/quicktemplates/qquickpopup.cpp#L818-L856).

Отложенный initial entry focus принадлежит локальному Timer и проверяет admission
generation, owner/URI/mode/tree, видимость/доступность pane и неизменность текущего
focus owner. Cancel/new admission или новый пользовательский focus отклоняют его.
Это отдельно доказано настоящим кликом по enabled filterNeedle до deferred callback.

Фоновые drag/tap и flat row pointer handlers выключаются на всём visible lifecycle
контекстных меню, включая enter/exit. Отдельная opened-семантика focus не меняется.
Это предотвращает отмену уже полученного MenuItem press нижележащим обработчиком;
ожидание окончания анимации и post-grab отказ не применяются.

## Проверки продукта и независимые oracles

`scripts/rename-projections-smoke.py`: Icons/Columns/Gallery × commit/cancel/conflict,
en normal и ru narrow/reduced — 18 сценариев. Настоящие Ctrl1/3/5, F2/меню,
подтверждение мышью/Enter, Escape и wheel с уходом исходного delegate; read refresh
явно controlled. Первый source имеет невалидный UTF-8. Другой процесс сверяет весь
no-follow namespace, payload/inode и журнал. После ошибки настоящий ввод заменяет
суффикс txt на log, затем Escape отменяет draft. Conflict требует ровно begin→abort
с одним op и точными URI; errno17 проверяется по текстовому suffix, поскольку журнал
не содержит структурированного error kind.

Дополнительно прошли menu-only Gallery без controlled focus seam, Gallery seam
с реальным End/Shift-Left rebaseline, filter focus supersession и 8 повторов
минимального Icons conflict. Seam не выдаётся за естественное воспроизведение.
FilterBar открывается контролируемым setup до меню; сам новый focus получается
настоящим кликом. Disabled addressField не является допустимой целью этого теста.

Shared-editor регрессия: 2 Details/Tree wheel/recycle случая и 10 Tree сценариев
на каждом языке, включая raw names, retained descendants, source replacement,
conflict/error tail и Escape. Background Create folder дополнительно вводит draft
и выделение во время ещё видимого exit, сохраняет их через closed и следующий кадр,
затем отменяет. После него проходят прежние shortcut/button/IME/validation/creation
проверки на en/ru. Parent проверяет отсутствие background-draft через lexists,
маркеры и ровно 5 ожидаемых journal records; это записи, а не пять commits.
Default-name oracle использует точный перевод FileView/New folder вместо русского
литерала в английском интерфейсе.

Root просмотрел реальные editor/error кадры всех трёх видов на en normal и
ru narrow/reduced, а также mkdir на обоих языках. Проверена геометрия рамок через
width/height, не TextInput.boundingRect (у него text ink bounds). Layout снимается
после crossfade, input menu намеренно сохраняет ранний путь во время enter.
Финальная GUI-перепроверка после общих gates прошла: signed-off en/ru матрицы,
filter supersession и background mkdir. Root повторно просмотрел финальные кадры
Gallery, Columns, Icons и Tree error; mkdir en/ru также просмотрены.

## Red-first доказательства

- Поле100 при Icons name slot 78 и Gallery caption 88: minimum-icons-red и
  gallery-toolbar-red; первый функциональный green визуально отклонён из-за
  перекрытия собственной иконки/типа, исправлена композиция.
- Columns/Gallery commit на диске при UI cursor=-1: columns-current/gallery-current.
- Error snapshot 8/8/11, но Timer(0) ещё running на первом error frame:
  repeat-3/icons-conflict/app.log. Это устраняется точным native signal, не sleep.
- Late FocusOut OtherFocusReason 7 после menu exit снимает selection; focus-gallery и
  pointer-gallery (последний без controlled focus seam).
- Filter click сначала получает focus, затем старый callback его отбирает:
  filter-supersession/gallery-cancel/app.log.
- Native MenuItem press достигает local100/16.5 и pressed=true, затем canceled
  при underlying pointer arbitration: button-spy/icons-cancel/app.log, строки4975…5005.
  Flickable и Overlay child filters в этом press возвращали false.
- Background mkdir baseline 13/13/16 во время visible menu exit теряется на старом
  коде phase3; background-red.log. С handoff en/ru проходят тот же строгий oracle.

Полные имена этих групп имеют prefix `rename-projections-` в `/var/tmp/dpfm/`.
Логи и JSON/JSONL перенесены в
`/var/tmp/dpfm/evidence-rename-projections-20261130/` с сохранением имён/структуры.
Manifest каждой rename группы содержит SHA256 бинарника и независимые inventories.
359 файлов evidence проверены по SHA256 manifest; 64 private fixture группы,
PNG и оба чистых agent worktree удалены согласно AGENTS.md. Shared target сохранён.
`acceptance.json` фиксирует source HEAD, SHA256 бинарника, версии и exit codes gates.

## Границы и gates

На замороженном текущем коде: app build, 768 libtest ok, ignored 0; наблюдаются 5
условных SKIPPED сообщений, включая self-test helper (точное число пропусков
из сообщений не выводится). Дисковая вторая ФС задана явно; RAM fixtures нет.
Строгий workspace/all-targets/all-features Clippy offline/locked, cargo fmt и
статические gates translations/motion/contrast/symbols прошли; также 7 suite-parser,
9 translation-checker и 10 qt-wayland-runtime Python проверок, Qt6 parsing шести
QML-файлов и --help обоих GUI-драйверов. Логи final-suite/final-clippy/final-static
с тем же prefix находятся в evidence archive.
Native C++ имеет унаследованные warnings; Clippy PASS не означает zero C++ warnings.

Открыты slow second click, Tab/Shift-Tab commit-next, focus-loss commit, basename
preference, полная filter/remote watcher и native IME/AT матрица, крупный текст и
полная high-contrast проверка. Слишком подробный timestamp Gallery не считается
визуально принятым этим rename-срезом. Наличие кода и зелёные локальные тесты
не доказывают полноту этих требований; реестр не повышается до met.
