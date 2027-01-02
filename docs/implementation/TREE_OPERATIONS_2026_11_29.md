# Достижимость операций дерева и поверхности ошибок

Продолжение полной реализации спецификации, не завершение проекта. База `c7c3ac2`.
Нормы: REQ-OPS-040/041 (move), REQ-OPS-062 (явное подтверждение permanent delete),
общий mouse/keyboard scope, HICS/M3 Expressive и VIS. Статусы пока не повышены.

Три свежих субагента: read-only контракт split close; достижимость/приёмка Tree;
error surfaces. Изоляция worktree, root владеет общими Cargo/GUI gates и driver.

## Подтверждённые дефекты

- FolderTree поглощал Shift+Delete старой заглушкой; FileView дополнительно проверял
  selectedCount базовой модели вместо отдельного Tree selectionCount.
- Move/Delete отсутствовали в настоящем treeContextMenu. Пункты плоского contextMenu
  не являются Tree UI; менять только их enabled означало бы чинить другой путь.
- Ошибки операции/технические детали использовали WrapAnywhere, ломая обычные слова.
  Кнопки общего error banner брали onSurface вместо onErrorContainer.

## Изменения и приёмочный контракт

Tree Shift+Delete проходит в existing frozen-source confirmation; обычный Delete
и F2 сохраняют явный отказ, пока соответствующие nested trash/rename не реализованы.
Mouse Move/Delete появились в собственном меню дерева. Подтверждение использует
identity-bearing snapshot, не перечитывает базовое выделение. Все новые пункты
должны использовать общий HicsMenuItem, не новый стандартный Qt стиль.

`scripts/tree-destructive-smoke.py`: настоящий Ctrl+4, физические twisty двух ветвей,
click A + Ctrl-click B, context action / Shift+Delete, настоящий destination input
и confirm. Три случая: Move mouse, Delete keyboard, Delete mouse. Driver независимо
проверяет весь namespace, raw bytes, device/inode, payload и отдельные journal op
для каждого перемещённого файла. Unselected keep и symlink/dangling link сохраняются.

Общий `fixture_inventory.py` не следует symbolic links: bytes scandir, lstat-like
наблюдение, собственный inode link и readlink payload. Рекурсия только в реальные
directories. Прежний frozen-source driver переведён на тот же oracle, его шесть
сценариев прошли на прежнем binary до новых QML правок.

## Открытые границы

Пока требуется runtime/визуальная приёмка интеграции. Duplicate basename Move,
parent+child Move, directory permanent Delete, raw mixed-parent GUI и выбранные
symlinks — отдельные сценарии; присутствие **невыбранных** links не доказывает
правильность операции над выбранной ссылкой. Directory deletion по-прежнему
отказан. Check→unlinkat race и lifetime при смене проекции остаются открытыми.

Split close контракт: [SPLIT_CLOSE_CONTRACT_2026_11_29.md](SPLIT_CLOSE_CONTRACT_2026_11_29.md).
Он описывает необходимое сохранение QObject-графа; сам фикс split не выполнен.

## Найденный при визуальной приёмке общий дефект popup

Первые три Tree сценария прошли на normal/ru и narrow/en, но просмотр кадров
показал выход большой поверхности меню за нижний край. Добавлен независимый oracle
scene bounds настоящего background против window bounds. Он **упал** на binary
`b9e2db0ff31f7de49c64adb0161adef80b879ad0874fe3f3ec129d7dd2f4640b`:
scene y=26.6, height=464 при окне height=480 (`tree-destructive-bounds/result.json`).
Простая привязка parent к FileView устранила неоднозначность координат, но сама
по себе не исправила этот отказ; проверка не была ослаблена.

Причина подтверждена исходниками закреплённой Qt 6.12:
[prepareEnterTransition](https://raw.githubusercontent.com/qt/qtdeclarative/v6.12.0/src/quicktemplates/qquickpopup.cpp)
вызывает aboutToShow до установки parent у positioner, а
[QQuickPopupPositioner](https://raw.githubusercontent.com/qt/qtdeclarative/v6.12.0/src/quicktemplates/qquickpopuppositioner.cpp)
запоминает scale для размещения на весь цикл перехода. Старый onAboutToShow ставил
0.96, поэтому clamp рассчитывал уменьшенную высоту. Наблюдаемые 26.6 соответствуют
этому запасу, который исчезал после роста до 1.0.

Общий HicsMenu теперь предоставляет positioner resting scale=1, а старт 0.96
применяется ScriptAction внутри enter Transition после расчёта геометрии. Native
positioning сохраняется; новые private hooks/ручной clamp не добавлены. При reopen
во время exit текущие opacity/scale не сбрасываются. Actual narrow Tree bounds
прошли; OpenGL M03 continuity run наблюдал scale 0.960→0.967→0.975→0.983→1.000,
с проверкой прерываний. Это исправление общего lifecycle, не отключение spatial
motion ради прохождения геометрии.

При просмотре ru меню исправлена историческая ошибка перевода Cut в контексте
FileView: действие теперь «Вырезать». Бейдж «Вырезано» в остальных контекстах сохранён.
Первая scripted замена не совпала по отступам и не изменила файл; повторная правка
ограничена точным message блока FileView и проверена lrelease. TS/QM синхронны.

Окончательные gates/кадры после этой интеграции ещё требуются; старые PASS выше
привязаны к своим binary и не заменяют финальную проверку.

## Окончательный результат прохода

App SHA256 `0a1272ed0c92c3d3eea9f61812b21304ffb34d1e354f5d2687626182bec8c568`.
На неподвижных inputs прошли build, fmt, workspace suite (742 ok, 8.6 s, ignored=0;
четыре SKIPPED сообщения включают helper self-test и не дают точного количества
условно пропущенных сценариев), строгий workspace/all-targets/all-features Clippy
offline/locked `-D warnings`. Исторические C++ warnings этим не объявлены исправленными.
Motion/contrast/symbols/translations/requirements/diff gates PASS; 533 сообщения на
каталог, оба QM актуальны.

- `tree-verified-gpu`: три Tree случая ru/OpenGL, QRhi backend и OpenGL context
  подтверждены логом; background bounds, exact receipts, visible two-name confirmation,
  полный link-safe namespace/bytes/device/inode и отдельные journal op — PASS.
- `tree-verified-narrow`: те же три случая en/640px/reduced — PASS.
- `tree-verified-frozen`: прежние шесть mutation/replacement/raw сценариев с новым
  link-safe oracle — PASS.
- `tree-verified-motion` / `tree-verified-motion-ru`: OpenGL M03 interruption и M06
  frozen/live frames, view choices/options, normal/en и ru/narrow/reduced — PASS.
- `tree-verified-preferences`: ru/narrow реальное сохранение, keyboard, restart,
  backup и видимая ошибка сохранения — PASS.

Первый GPU driver не получил Qt informational logs: без QT_FORCE_STDERR_LOGGING
они шли не в захваченный stderr. Он завершился failure, а не был объявлен GPU PASS.
После явной маршрутизации логов новый run доказал backend/context. Продуктовые
inputs между этими driver runs не менялись.

Просмотрены окончательные ru/OpenGL context, en/narrow confirmation и error banner.
Меню целиком внутри окна; нижние строки длинного menu остаются в native scrolling
viewport. Текст ошибки больше не рвёт обычные слова. Это scoped визуальная приёмка,
не полная VIS-матрица, host Wayland/AT/крупный шрифт нового Tree menu ещё не доказаны.

Новый подтверждённый долг **REQ-SEL-033**: после удаления обоих nested файлов UI
показывает selection=0 и cursor на первой destination строке, а не выбирает следующий
surviving элемент. Реестр отмечен partial с этой отрицательной evidence; это не
«готовность» требования. REQ-OPS-062 получил свежие узкие evidence без изменения
статуса. Остальные ограничения выше сохраняются. После приёмки scratch PNG/fixtures
убираются; логи и JSON manifest архивируются отдельно.
