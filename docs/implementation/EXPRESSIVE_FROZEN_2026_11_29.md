# Переключатель видов и зафиксированные источники операций

Цель проекта остаётся полной спецификацией Rust + QML и визуальным соответствием
HICS/M3 Expressive. Этот документ описывает один интеграционный проход, а не
завершение проекта. Исходная точка `ba2317b`.

## Контракты и владение

Три свежих субагента работали в отдельных worktree: композиция четырёх общих QML
контролов; Rust API снимков и два диалога; C++ приёмка переключателя. Root проверил
diff, интегрировал callbacks, переводы, драйверы и выполняет все сборки/GUI/gates.
Входы сборки не меняются до terminal result. Scratch только на `/var/tmp/dpfm`.

## Интерфейс

Кнопка показывает glyph и название текущего вида, chevron и полное доступное имя;
при узкой ширине скрывается только видимая подпись. Пять native menu choices
сохраняют RadioButton semantics и выбранное состояние. Дополнительные zoom/hidden/
single-click команды перенесены в настоящий native submenu «Параметры вида».
Длинная настройка не определяет размер основной группы. Крайние углы участвуют
в press morph; используется существующая Theme/Motion система HICS.

Это вертикальное Expressive menu, **не** connected button group. Первичные API:
https://doc.qt.io/qt-6/qml-qtquick-controls-menu.html и
https://m3.material.io/components/menus/overview . M3 сайт в текстовом браузере
отдаёт JS-заглушку; токены сверялись с исходниками рабочей оболочки. Само наличие
Theme/Motion и native submenu не означает полный визуальный PASS.

Первый настоящий OpenGL run дошёл до submenu, zoom/hidden и keyboard cascade.
Старая проба press требовала radiusMedium→radiusSmall, хотя теперь нажимала
**невыбранный** пункт (radiusXS→radiusSmall). Oracle исправлен: исходный радиус
замеряется до press, конечный сверяется с токеном, промежуточный обязателен при
normal motion. Второй run прошёл. Кадры основной кнопки и submenu просмотрены:
основная поверхность заметно компактнее, визуально связана с кнопкой.

Preferences regression выявил настоящий focus defect: queued focus после split
мог отнять фокус уже открытого меню. Trace показывал currentIndex=-1 и
active=typeAheadInput при каждой Down. Callback теперь проверяет неизменность
исходного фокуса и отсутствие новых menu/dialog/field interactions. Проверка
не заменяется sleep перед открытием меню. Повторный run подтвердил исправление:
Down теперь действительно меняет currentIndex и active item. Следующий отказ
при повторном открытии оказался ошибкой fixture counter: navigationMoves сохранял
счётчик прежнего submenu. Сброс перед новым обходом исправляет oracle, не продукт.
Финальный preferences driver прошёл все фазы, включая reload/keyboard/failure.

## Источники Move/Delete

Новые `moveSourcesTo(snapshot,destination)` / `deleteSourcesPermanently(snapshot)`
потребляют строгую identity-bearing форму существующего copy_sources transport.
Legacy selection методы сохраняются как wrappers. Диалоги фиксируют payload
до открытия; callbacks не перечитывают выделение. Имена подтверждения получаются
через `sourceNamesJson(snapshot)` без файлового I/O, из того же raw-byte снимка,
без прежнего Tree cap50. Empty/invalid/missing identity fail closed.

Root добавил `scripts/frozen-source-smoke.py`: private fixtures и настоящий root,
выбор строки/открытие/подтверждение через ввод. **Контролируемые** изменения модели
за modal surface проверяют смену selection и location; это не пользовательский
клик сквозь диалог и не естественное воспроизведение редкой гонки. Driver отдельно
сверяет полный namespace, байты, inode и journal после выхода приложения.
Первый run: 6/6 — Move/Delete normal, replacement refusal и не-UTF-8 имена.

Границы: identity precondition перед unlinkat не является атомарным conditional
unlink. Окно namespace replacement между проверкой и unlinkat остаётся. Directory
permanent delete по-прежнему отказан; полноценный journal/retirement/recovery
протокол для него этим срезом не реализован. Исторические Rust display strings
в других ошибках не считаются устранёнными. Model owner может быть уничтожен:
подтверждение тогда сообщает повторить выделение, а не имитирует успех.

## Итоговые доказательства

OpenGL normal/en, ru/narrow/reduced и ru/двойной menu text/DPR1.25 прошли.
Просмотрены закрытая кнопка, основная группа, submenu, selected/focus и held press.
Двойной текст — controlled component stress, не новая глобальная настройка шрифта;
submenu capture снимается до увеличения шрифта основной группы. Шрифт submenu
этот отдельный stress не удваивает. Native host Wayland input не проверен этим
offscreen OpenGL набором. Новая компоновка принята в этих границах, полная VIS
матрица остальных экранов этим не закрывается.

Финальная матрица шести snapshot scenarios прошла. Полный suite: 742 libtest ok,
8.5 s, ignored=0; условные SKIP сообщения учитывать отдельно. При просмотре refusal
кадра найден старый общий formatter, называвший SourceChanged «отказом корзины»
даже при permanent delete. Общий SourceChanged теперь имеет нейтральный
локализованный текст; fresh swap oracle требует именно эту причину, а не любой
непустой error. Clippy обнаружил два expect в новом коде; они заменены явным
fail-closed отказом, без подавления lint.

После окончательной сборки `expressive-frozen-build5.log` шесть файловых сценариев
повторно PASS (`frozen-sources-verified/`, независимый manifest/inventory/journal).
Также PASS: `expressive-active-pane.log` ru/narrow mouse copy,
`expressive-header.log` horizontal header/selection/prefs/corners,
`expressive-band.log` selection regression. Refusal кадр просмотрен: причина теперь
соответствует действию; длинные URI в существующем banner всё ещё могут разбивать
слова из-за WrapAnywhere — общий error presentation требует отдельной доводки.

Окончательный app SHA256:
`51c35c4efd6ac2fe36f9c826ed8e266031ef518338b1bb332f6c8aa5e24ba92f`.
UI-матрица `expressive-menu-final*` и `expressive-preferences-final` была снята на
предыдущем app SHA256 `fef525c47b36ed3b18b5897a89e5c94a35241a8c3e79b3da53f38cf698244382`;
после неё production QML не менялся, изменены formatter SourceChanged и defensive
Rust branches. Final suite снова 742 ok за 8.5 s; форматирование PASS. Итоговый
strict workspace/all-targets/all-features Clippy offline/locked с `-D warnings`
завершился exit 0 (`expressive-clippy-verified.log`). Это не обещание отсутствия
исторических C++ warnings в остальных smoke helpers.

Переводы: 533 сообщения на каталог, 1066 суммарно; оба QM собраны lrelease.
Motion/symbols/contrast/requirements и diff checks PASS. Реестр остаётся
56 met / 252 partial / 1570 unassessed, без подмены этих чисел процентом продукта.
После приёмки scratch PNG/fixtures и чистые завершённые worktree удаляются;
логи/JSON manifests сохраняются отдельно как evidence, скриншоты просмотрены в чате.

Не выполнялась дифференциальная сборка старого HEAD или mutation-red для нового
snapshot flow; controlled selection/location/replacement tests проверяют текущий
контракт, а не заявляют воспроизведение потери данных в старом HEAD. Tree mixed-parent
transport/names покрыты unit, но полный mixed-parent Move/Delete GUI этим driver
не доказан. Дальнейшие приоритеты: такой GUI путь, identity-safe retirement, очередь
операций/закрытие панелей и общий error presentation.
Статусы реестра этим документом не повышены.
