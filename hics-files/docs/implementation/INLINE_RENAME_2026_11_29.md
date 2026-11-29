# Постоянный редактор у имени объекта

Рабочий срез REQ-SEL-931/932/934/935/940 и VIS-111…119; весь §9 этим документом
не объявляется выполненным. Цель — убрать постоянную верхнюю форму rename,
сохранив один owner-bound TextField вне lifetime recycled delegates.

## Источники и контракт

Нормативные источники: `docs/spec/13-interaction.md` §9 и
`../docs/DESIGN_REQUIREMENTS.md` §13. Визуальные первичные источники:
[Material text fields](https://m3.material.io/components/text-fields/guidelines),
[Material Web text field](https://github.com/material-components/material-web/blob/main/docs/components/text-field.md),
и read-only HICS `shell/components/controls/StyledTextField.qml`.
Фокус и ошибки используют семантические роли палитры, штатную каретку/IME,
читаемое выделение, accessible name и supporting/error description.

Начальный URI и backend identity фиксируются до закрытия меню. Геометрия — лишь
проекция этого объекта; временное отсутствие строки не даёт редактору новую цель.
Когда name slot виден, поле располагается у имени; вне viewport/проекции требуется
доступный fallback без уничтожения поля, текста или preedit. Файловые команды
остаются запрещены во время редактирования; прокрутка должна работать.

## Сопутствующий подтверждённый дефект

Flat refresh проверял исходный rename target по `present/by_id`, построенным только
из visible entries. Таким образом, скрытый исходный файл ошибочно терял draft.
Теперь проверяется полный snapshot по исходному stable id и имени. Backend
identity не обновляется из новой записи. Tree exception, serial/generation barriers
сохранены. Unit `hidden_rename_draft_uses_complete_snapshot_but_rejects_replacement_or_external_rename`
прошёл; включает raw-byte hidden name, сохранение, replacement, external rename и
отсутствующий объект. Лог `/var/tmp/dpfm/inline-rename-hidden-draft.log`.
Это unit evidence, не runtime-доказательство скрытия через GUI.

## Незавершённый объём

Медленный повторный клик, commit при потере фокуса, Tab/Shift+Tab commit-next,
настройка basename preference и полная native IME/accessibility матрица требуют
отдельной реализации/приёмки. Не смешивать их с размещением постоянного редактора.

## Выявленные геометрические дефекты

Пользователь указал на смещение имени и редактора вниз и замену всей строки.
Root воспроизвёл List на старом layout независимым реальным input probe:
name center=183, row center=176, size center=176.5. Причина — nameColumn высотой
8px при вложенном тексте22px. `.before/.selected` кадры просмотрены.
Лог `/var/tmp/dpfm/inline-rename-list-red.log`, stage12 точного geometry oracle.
Это дефект и обычного layout, а не только смены selected flag.

Исправление использует реальную implicitHeight nameLayout и вертикальное
центрирование. Поле центрируется по live name slot, ширина ограничена этим слотом
и измеренным текстом, внешний editor прозрачен. Исходное имя скрывается только
у редактируемого URI и только при anchored placement; icon/metadata/selection
plate не меняются. Кнопки компактны, в узкой области переходят ниже без
пересоздания поля. Подсказки/ошибки имеют собственную читаемую поверхность в
пределах области имени.

Первые 10 Tree geometry/operation сценариев прошли до последнего сужения ширины;
это предварительное доказательство, не финальная приёмка текущего layout.
Ранние кадры содержали активный crossfade: пробы теперь ждут реальный running=false,
без отключения production анимаций. Wheel диагностика доказала доставку и движение,
но отправка повторных жестов до завершения flick давала регресс положения;
исправленный probe ждёт moving=false и следующий кадр, результат ещё проверяется.

## Исправление ложного parsing evidence

Ранний отчёт субагента о qmlformat PASS отозван: использовался Qt5 binary,
ошибка была перекрыта последующим git commit в multi-command exec. Реальный root
runtime отверг три `;` после background object. Root удалил их; настоящий Qt6
`/usr/lib/qt6/bin/qmlformat` проверен отдельно через subprocess check=True с
непустым выводом для всех шести QML-файлов. Повторная загрузка root и GUI выполнены.
Правило собственных exit codes/fail-fast и точного Qt6 tool закреплено в AGENTS.md.

## Разделение рамки поля и текстового bounds

Усиленный probe сначала ошибочно сравнивал `QQuickTextInput::boundingRect()` с
полным name slot. Native Qt6 override возвращает contentSize/scroll/cursor bounds,
без padding. Диагностика показала frame160x29 и text bounds88x21; поле находилось
ровно по центру176, тогда как центр text bounds был172. QML offset не добавлялся.
Oracle исправлен на `QRectF(0,0,width,height)`, допуск1px сохранён. Правило внесено
в AGENTS; этот ложный сигнал не объявляется дефектом production.
Первичный источник: [Qt6.12 QQuickTextInput](https://github.com/qt/qtdeclarative/blob/6.12/src/quick/items/qquicktextinput.cpp).

После исправления oracle проявился отдельный настоящий top-edge дефект Tree:
контрольная рамка/базовая линия первой строки были на4px ниже имени из-за clamp
внешнего40px action row к y=0. Это не тот ложный content-bounds сигнал Details.
Нижняя допустимая y редактора теперь вычисляется из fieldTop, а не внешнего plate;
само поле остаётся в viewport и следует name slot без числовой компенсации.
В проверенной оболочке кнопки выходят на4px в существующий12px зазор сверху;
FileView и его layout parents не clip. Кнопка подтверждения проверяется настоящим
кликом с контролем центра в окне и областях отсечения.

## Положение при длинной ошибке и offscreen fallback

Визуальная приёмка отвергла старое состояние, несмотря на функциональный PASS:
при ru source-swap поле прыгало с row center220.5 на192 из-за высоты218 внешней
формы. Фокусированный red `--case swap-F2 --language ru --narrow --reduced`
падает на stage25 именно по этому геометрическому дефекту, до проверки новых API.
Лог `/var/tmp/dpfm/inline-rename-support-red.log`.

Field-frame clamp теперь независим от supporting height. Прежние label объекты
помещены в отдельный постоянный bounded ScrollView, выше/ниже по доступному месту,
с правым резервом scrollbar без visibility/wrap feedback. Error заменяет hint,
полный текст должен быть доступен мышью. Above support не покрывает Listheader.
Fallback ограничен preferred width, имеет отдельную surface и расположен ниже
header. Исходный TextField остаётся тем же объектом; создание папки сохраняет
полную форму. Это контракт текущей реализации; финальные runtime результаты ниже
добавляются после повторного прогона.

## Финальная приёмка 30.11.2026

- Details/Tree: F2 → реальный wheel больше трёх экранов → отсутствие исходного
  delegate в viewport → controlled refresh → возврат → Enter/кнопка мышью.
  Сохраняются тот же QObject поля, URI, текст, cursor/selection. Frame center
  совпадает с live name slot в пределах1px; selected filename List совпадает с
  центром строки/метаданных. Синтетическая IME-композиция не вызывает submit.
- Все10 Tree cases PASS normal en и ru+narrow+reduced. Проверены conflict/swap
  без смещения поля, правильные bytes/inode/полный namespace и точный journal.
  Длинная ru ошибка прокручена настоящим wheel до tail: viewport125.5,
  content154, contentY29; поле/черновик сохраняются. Это не direct setContentY.
- Просмотрены актуальные кадры List before/selected/editor/hidden, Tree editor,
  ru byte-hint/error/error-tail. Fallback компактный, ниже header; поддержка
  внутри pane и не перекрывает поле. GUI работает offscreen/software, не native
  compositor. Приёмка не доказывает полную native IME/AT-SPI матрицу.
- Общий компонент проверен также существующим MKDIR GUI probe: новая папка,
  Escape/IME/validation/conflict, overlap refresh и независимый journal PASS;
  ru narrow/reduced creation-form кадр просмотрен.
- Финальный suite:768 libtest ok, ignored0;5 сообщений conditional SKIPPED,
  включая self-test helper (не точный счётчик отдельных skipped tests).
  `/var/tmp/dpfm/inline-rename-harness-final-suite.log`: audit PASS,8.5s testtime.
  Строгий workspace/all-targets/all-features Clippy с -D warnings PASS:
  `/var/tmp/dpfm/inline-rename-final-clippy.log`. Унаследованные C++ compiler
  warnings остаются, zero-warning C++ build не заявляется.
- Qt6 parsing шести QML-файлов, Rust fmt, Python AST, translations1096,
  requirements, motion, contrast, symbols и diff checks PASS. Parser self-tests7
  и translation gate tests9 PASS. Статусы требований не повышены.

Логи/manifests GUI находятся в `/var/tmp/dpfm/evidence-inline-rename-20261130/`:
`inline-rename-final-runtime/result.json`, `inline-rename-final-runtime-ru/result.json`,
`inline-rename-support-all-en/result.json`. Последний runtime прогон использует
отдельный disk-backed XDG_RUNTIME_DIR каждого case. MKDIR лог:
`/var/tmp/dpfm/inline-rename-mkdir-regression.log`. После просмотра собственные
PNG/фикстуры удалены; clean завершённые worktrees удалены, shared target сохранён.

## Изоляция вывода watchdog теста

Один запуск аудитора вернул unfinished harness при Cargo rc0; исходный stdout
тогда не сохранялся. Отдельный сырой прогон прошёл768/0/0. В нём наблюдалось
перемешивание inherited child libtest stdout с parent progress. Независимый
read-only review и pure-Python control показывают, что возможное префиксирование
child summary ломает строгую структуру; точная причина утраченного вывода не доказана.

FIFO MIME watchdog теперь захватывает child stdout/stderr через wait_with_output,
сохраняя status assertion, deadline3s, pidfd kill и reap. Ошибки выводят child
диагностику, успех не смешивает harness streams. Сам parser не ослаблялся;
при его ошибке audit теперь печатает весь сырой stdout/stderr в disk log вызывающего.
Точечный watchdog test и новый полный suite PASS. Контроль parser:
`/var/tmp/dpfm/inline-rename-harness-parser-repro.log`.
