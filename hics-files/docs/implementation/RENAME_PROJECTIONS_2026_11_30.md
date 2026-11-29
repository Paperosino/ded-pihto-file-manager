# Переименование в Icons, Columns и Gallery — незавершённая приёмка

Продолжение постоянного редактора области имени из
[предыдущего среза](INLINE_RENAME_2026_11_29.md). Нормативный контракт:
`docs/spec/13-interaction.md` §4.2, §9; REQ-SEL-022/028/931/932/934/935/939/940.
Этот отчёт не повышает статусы требований и не объявляет виды принятыми.

## Подтверждённые исправления геометрии

Реальный Ctrl-minus до минимального размера Icons обнаружил поле шириной100
при слоте имени78. Gallery после прокрутки внешнего viewport также имел поле100
при caption88. Минимальная ширина кнопок больше не расширяет поле имени:
в узкой области кнопки и заголовок находятся на отдельной поверхности вне
исходной карточки. Иконка и тип исходного объекта сохраняются.

Подсказка/ошибка использует свободное место сбоку от группы редактирования,
если его достаточно; иначе ограниченную область сверху/снизу. Проверяется
реальная высота viewport supporting text относительно высоты строки шрифта,
границы pane/clip ancestors и отсутствие пересечения с исходной карточкой
и полной поверхностью действий. Само наличие ScrollView не доказывает чтение
конца переполненного текста.

Columns предоставляет фактический nullable viewport активного столбца.
Появление его делегата учитывается реактивно. Явный null больше не подменяется
логическим контейнером, у которого нет itemAtIndex.

## Проверки и незакрытые дефекты

Драйвер `scripts/rename-projections-smoke.py` создаёт приватные дисковые HOME/XDG,
проверяет весь namespace, payload, inode и journal независимым процессом.
Первый источник имеет невалидный UTF-8. Проба использует реальные shortcut/menu,
F2, колесо, Enter/кнопку и Escape. Refresh и намеренная передача фокуса Gallery
являются контролируемыми seams, не естественным воспроизведением watcher race.

Gallery Right во время редактирования не должен менять файловый cursor/selection,
owner и draft. Намеренная передача фокуса нативно снимает текстовое выделение;
после возврата фокуса новая baseline устанавливается настоящими End/Shift-Left.
Последующие проверки прокрутки сохраняют строгий cursor/selection oracle.

Последняя матрица ru+narrow+reduced: Icons commit и cancel прошли. Conflict не
принят: после реального op.abort AlreadyExists не прошла совмещённая проверка
сохранности поля/выделения/ошибки. Добавлена точная диагностика без ослабления
assertions. Лог: `/var/tmp/dpfm/rename-projections-matrix-ru.log`.
Диагностический повтор подтвердил: error, draft, owner, URI, QObject и cursor
сохранились, но selection8..11 превратился в8..8 после временного disabled поля.
Это реальная потеря текстового выделения, не отсутствие сообщения об ошибке.
Лог: `/var/tmp/dpfm/rename-projections-conflict-diagnostic/icons-conflict/app.log`.

Columns commit выполнил rename на диске, но UI потерял cursor (-1). Старые
cursor/anchor snapshots относятся к прежнему URI, а FileView completion меняет
только flat currentIndex. Исправление должно обновлять состояние владельца
проекции, не снимать identity guards. Лог:
`/var/tmp/dpfm/rename-projections-columns-current.log`.
Такой же final UI oracle выявил cursor=-1 после успешного Gallery commit;
лог `/var/tmp/dpfm/rename-projections-gallery-current.log`. Таким образом,
disk success недостаточно для приёмки обеих проекций.

Дополнительное замечание пользователя: кнопки Gallery смещены вправо. Измерение
RU narrow: field x20/w88/center64, action surface x20/w100/center70. Причина —
левое выравнивание более широкой панели. Исправление центрирует above/below
панель по полю с pane clamp; боковое размещение сохраняется. Финальная проверка
центрирования прошла для Gallery ru+narrow+reduced commit/cancel/conflict и
en normal commit. Root просмотрел editor/error кадры; фактические field center64
и action center64 совпадают, independent frame oracle допускает1px.
Артефакты `/var/tmp/dpfm/rename-projections-centered-gallery-ru/` и
`/var/tmp/dpfm/rename-projections-centered-gallery-en/`.

EN normal cancel остаётся непринятым: ранний menu click действительно запускает
rename (editingAfter=true), editor сохраняет правильный draft и selection на
stage20, но после controlled Gallery focus seam следующий stage3 теряет stable
состояние ещё до wheel. Поздний lifecycle focus меню исследуется отдельно;
не подменять это ожиданием конца анимации ради зелёной пробы.

Интегрированы исправления (runtime ещё проверяется):

- Pending rename использует readOnly вместо disabled; submit защищён от повторной
  операции и активной IME composition. Create-folder сохраняет прежний disabled.
  Повторный runtime показал, что этого недостаточно: Qt6.12 setReadOnly сам
  перемещает cursor в конец при обоих переходах. Прежний selection oracle упал
  снова. Последующее исправление фиксирует pre-submit cursor/selection и
  восстанавливает направление выделения после ошибки, проверяя same-attempt,
  owner/URI/text, отсутствие IME и сохранение фокуса внутри редактора.
  Новый admission/hide/text edit отменяет сохранённую попытку.
  [Исходник Qt6.12 setReadOnly](https://github.com/qt/qtdeclarative/blob/v6.12.0/src/quick/items/qquicktextinput.cpp#L672-L687).
  Финальная сборка и runtime этого исправления ещё проверяются.
  Диагностический бинарник прошёл все9 ru/narrow/reduced сценариев, но повтор3
  из8 запланированных Icons-conflict снова упал: сохранённый snapshot8/8/11
  корректен, поле уже readOnly=false, а QQmlTimer.running=true. Первый кадр ошибки
  предшествовал Timer0, поэтому один PASS матрицы недостаточен. Точная причина:
  `/var/tmp/dpfm/rename-projections-repeat-3/icons-conflict/app.log`.
  Строгий oracle не изменён. Финальное исправление использует синхронный
  post-native readOnlyChanged(false), без rename Timer; callback ошибки также
  вызывает тот же guarded restore на случай обратного порядка bindings.
  Первый успешный вызов потребляет snapshot. Timer остаётся только у mkdir.
- Columns completion фиксирует новый snapshot до окончания refresh, разрешает
  его после публикации, обновляет cursor/cache и отсутствующий anchor, показывает
  результат. Pending (-1) отличается от missing/replaced (-2). Новое действие,
  смена модели/расположения отменяет ожидающее восстановление.
- Gallery заменяет старый pending cursor snapshot подтверждённым результатом
  внутри существующего publication lifecycle; дополнительных фоновых таймеров нет.

Оба исправления completion прошли отдельные реальные commit-сценарии
ru+narrow+reduced с независимым disk/journal и final UI oracle:
`/var/tmp/dpfm/rename-projections-columns-fixed.log`,
`/var/tmp/dpfm/rename-projections-gallery-fixed.log`. Кадр Columns editor просмотрен.

Conflict probe дополнительно действительно редактирует suffix через End/Shift-Left
и ввод `log`, затем отменяет draft Escape. Журнал должен быть ровно begin→abort,
с одним op и правильными URI; errno17 проверяется по suffix текстового reason,
поскольку отдельного структурированного error kind в текущем журнале нет.

Свежая регрессия Details/Tree на текущем бинарнике прошла: real F2/wheel/refresh,
сохранение draft и независимый disk/journal oracle. Кадр Details editor просмотрен:
поле только у имени, metadata и иконка сохранены. Артефакты:
`/var/tmp/dpfm/list-user-regression-20261130/`.

Полная приёмка всех девяти сценариев en и ru/narrow/reduced на окончательном
layout и shared-editor mkdir regression ещё впереди. Общие gates текущего
checkpoint приведены ниже; отдельные просмотренные кадры перечислены выше.
Tab/Shift-Tab, focus-loss commit, native IME/AT и filter persistence остаются
отдельными незавершёнными частями исходной спецификации.

## Общие gates текущего checkpoint

На e384031: app build, cargo fmt, 768 libtest ok, строгий workspace/all-targets/
all-features Clippy offline/locked прошли. Audit наблюдает5 сообщений SKIPPED,
включая self-test helper; точное число условно пропущенных тестов не выводится.
Вторая ФС задана явным дисковым путём; RAM fixtures не применяются.
Логи `/var/tmp/dpfm/rename-projections-current-suite.log` и
`/var/tmp/dpfm/rename-projections-current-clippy.log`.
Native C++ сборка сохраняет унаследованные warnings; Clippy PASS не означает
нулевых C++ warnings. Qt6 parsing изменённых QML и diff check прошли.
Статические requirements/translations/motion/contrast/symbols, 7 suite-parser,
9 translation-checker и10 qt-wayland-runtime Python проверок прошли;
`/var/tmp/dpfm/rename-projections-static-gates.log`.

Срез остаётся открытым из-за normal-motion menu/focus и полной shared-editor
регрессии. Worktrees и приватные GUI fixtures пока сохраняются для диагностики;
после приёмки волны их нужно архивировать/убрать по AGENTS.md.
