# M06 и прерываемое меню M03

Область: смена представлений и меню «Вид». Ориентир — M06/FastEffects и
VIS-171…176 из `docs/DESIGN_REQUIREMENTS.md` в корне репозитория. Это узкая
приёмка, не доказательство всех анимаций/VIS или всей спецификации M3 Expressive.

## M06

В `FileView` сохранён единственный действующий Loader проекции. Стабильная область
содержимого включает заголовок списка; ShaderEffectSource показывает её текущую
текстуру. Перед заменой проекции старая текстура замораживается, вторая показывает
новую, старая исчезает поверх неё. Непрозрачный canvas использует тот же Theme.surface,
что окно: source-over не затемняет пересекающиеся глифы. Слой снимка отключён для
ввода и accessibility, старые модели ради эффекта не сохраняются.

Один live-buffer существует только при видимом потребителе и включённых эффектах;
во время перехода допускаются два. `recursive=false`, дополнительный вечный таймер
продукту не добавлен. Frozen-slot уничтожается после settle; скрытие/минимизация и
reduced отключают слои через consumer-gate. Это ограниченный буфер, а не обещание
измеренного расхода RAM/GPU. Runtime hide/minimize ещё отдельно не проверялись.

Повторные команды меняют текущую проекцию сразу, оставляют текущую прозрачность
исходного snapshot и не ставят старые режимы в очередь. Точная композиция смешанного
кадра при каждом запросе не снимается заново. Это непрерывность alpha, а не обещание
pixel-perfect flatten предыдущей смеси. До первого подтверждённого texture frame
используется немедленная смена: ещё не показанного старого кадра нет.

## M03 и Qt Menu

Fixed `from` убраны; начальное состояние задаётся только новому hidden→open циклу.
Opacity использует effects, scale — spatial. Кнопка открытия отражает visible меню.

Runtime выявил guard в конкретном `QQuickMenu::setVisible`, который теряет true во
время exit, прежде чем дойти до корректного guard базового Popup. Обычное открытие
работало; interruption-проба оставляла меню закрытым. Небольшой `MenuControl`
вызывает qualified Popup.setVisible только при `visible && isVisible && exit.running`.
Остальное остаётся штатным Menu. Для template-base явно заданы стандартные
ListView/contentModel/currentIndex/overflow mechanics в HicsMenu; мембрана и токены
сохранены. Это private SDK dependency, с version-matched headers для moc/cc,
описанная в README; private-поля и layout объектов не читаются.

Версия модуля сама не открывала inherited palette. Отдельный Qt-пример подтвердил:
plain registration, self-only meta revision и self-only types-and-revisions её не
открывают; явные qmlRegisterRevision обоих базовых Popup/Menu открывают. Настоящий
root после этого загружается. Артефакты исследования:
`/var/tmp/dpfm/menu-revision-fixture/`.

После выбора режима возврат фокуса привязан к реальному mode action и завершению
закрытия. Callback повторно проверяет reopen/modal/new-folder/rename и новый фокус
поля. Escape/outside dismissal не превращаются в безусловное focusContent.
Первый immediate focus assertion не доказывал устойчивый баг: финальная проба
ждёт post-action frame и затем проверяет фокус.

Первичные источники:
[Menu override](https://raw.githubusercontent.com/qt/qtdeclarative/6.12/src/quicktemplates/qquickmenu.cpp),
[Popup lifecycle](https://raw.githubusercontent.com/qt/qtdeclarative/6.12/src/quicktemplates/qquickpopup.cpp),
[qmlRegisterRevision](https://doc.qt.io/qt-6/qqml-h.html#qmlRegisterRevision).

## Доказательства

Исторический checkpoint: SDK Qt 6.12.0, QPA offscreen / Qt Quick software renderer. App SHA-256:
`86f467eaac9b54bc108c57aaa4cb309344ca4bc902819658b3ca6b1fe58d8797`.

- `scripts/view-motion-smoke.py` создаёт private fixture на диске, очищает inherited
  scenario flags и проверяет app exit, PASS, QML warnings и PNG. Для повторения нужны
  `--binary /var/tmp/dpfm/target-base/debug/hics-fm-app --output /var/tmp/dpfm/FRESH`.
- `/var/tmp/dpfm/m06-final-en/result.json`: controlled `--capture-frames`;
  frozen QImage равен original QImage, incoming QImage отличается. Outgoing,
  incoming и blend кадры просмотрены. Пауза нужна только для пиксельного oracle,
  естественное время анимации этим прогоном не доказывается.
- `/var/tmp/dpfm/m06-final-ru/result.json`: естественный ru/640×480. Есть реальный
  промежуточный alpha; Home/End и Ctrl1/Ctrl2 применяются синхронно внутри перехода,
  burst сохраняет alpha/snapshot, конечные выбор/cursor/focus и очистка проверены.
- `/var/tmp/dpfm/m06-final-reduced/result.json`: ru/640×480, без M06 capture-slots
  и running animation; popup открывается в конечных opacity/scale.
- `/var/tmp/dpfm/m06-signed-en/result.json`: повтор естественного M03/M06 прогона
  после общих тестов/Clippy, без diagnostic pause.
- Menu interruption: нулевая фаза — native lifecycle close/open в одном стеке,
  остальные — физический Escape, затем native open во время наблюдаемого exit.
  Проба проверяет continuity и monotonicity, действия доступны настоящим кликом.
  25/50/75 — пороги наблюдаемой alpha, не точные проценты elapsed timeline;
  фактические alpha/scale записаны в menu.log. Reopen через invoke не выдаётся за
  мышиный сценарий.
- `/var/tmp/dpfm/m06-reg-menu{,-ru}.log`: пять режимов, exclusivity, glyphs,
  pointer/key и press motion. Ru/narrow/reduced кадр открытого меню просмотрен.
- `/var/tmp/dpfm/m06-reg-menu-large.log`: controlled 200% menu text,
  ru/640×480/reduced; открытый кадр просмотрен, режимы достижимы. Это не глобальная
  настройка масштаба текста продукта.
- `/var/tmp/dpfm/m06-reg-prefs-ru/result.json`: overflow, keyboard и реальные
  config writes/reload/failure через меню после замены template base.
- `m06-reg-band.log`, `m06-reg-header.log`, `m06-reg-selection.log`: рамка,
  реальный resize/auto-fit/Back/Forward и вложенный Columns→Tree→List→Icons→Tree→Columns.
  Эти три прошли до последней focus/pixel-test интеграции; layout M06 затем не менялся.
- `/var/tmp/dpfm/m06-suite.log`: 732 libtest OK, ignored=0, 8.2s тестовой части;
  observed SKIPPED=4 включает self-test helper, точное число условных пропусков неизвестно.
- Статика: requirements без повышения met/VIS, 1048 переводов, 31 QML motion check,
  16 contrast pairs, glyphs и diff check; 7 verifier tests и 10 runtime-tool tests.
- `/var/tmp/dpfm/m06-clippy.log`: workspace/all-targets/all-features,
  offline/locked, `-D warnings`, terminal 0; `cargo fmt --all -- --check` PASS.
  Старые C++ warnings (`scrollTo`, `finishes`) остаются; они не являются Rust Clippy.

## Дополнительная проверка на OpenGL и новая focus regression

Текущий app SHA-256:
`6c008521652e1407dfcf73da3ff455b5ed74eb5eb24c615d18c85bc6f6a47b8c`.
`/var/tmp/dpfm/shared-selection-gpu-accepted/result.json` — PASS en normal,
controlled pixel captures M06, M03 interruption и открытые состояния меню видов.
`/var/tmp/dpfm/shared-selection-gpu-ru-accepted/result.json` — PASS ru/narrow/
reduced, те же три сценария. Это QPA offscreen с реальным OpenGL QRhi, не
native Wayland/compositor acceptance. Harness требует Creating QRhi OpenGL и
Created OpenGL context; одного успешного PNG недостаточно.

Для OpenGL используется `QT_QUICK_BACKEND=rhi`, `QSG_RHI_BACKEND=opengl` и
surfaceless EGL. Строка `QT_QUICK_BACKEND=opengl` не является именем установленной
Qt Quick adaptation; её fallback не выдаётся за правильно настроенный renderer.
Драйвер проверяет backend и каждого renderer-потребителя отдельно.

Новая фаза `--scenario view-menu` сохраняет восемь открытых state PNG/hash
(пять выбранных режимов, hover, focus, press). Hover native Menu может одновременно
давать focus/highlight, поэтому эти изображения не обязаны попиксельно отличаться.
Frame barrier ставится после opened/закрытия/settle, а не раньше перехода.
Reduced motion не получает искусственную задержку в продукте: кадр ждёт лишь oracle.

Controlled scheduling выявил настоящий late-focus дефект при reduced motion:
старый mode callback забирал фокус у нового popup. Red/green evidence и границы
находятся в `SHARED_SELECTION_2026_11_29.md`. Автоматический Loader/mode handoff
теперь ограничен текущим владельцем фокуса. Возврат из меню остаётся у guarded
onClosed; явная навигация по-прежнему вызывает focusContent.

## Границы

Native Wayland renderer/input для M06 отдельно не принят. Resize во время crossfade,
hide/minimize cleanup и live reduced toggle
меню остаются отдельными проверками. Переключение reduced во время уже запущенного
Transition не доказано одним duration binding. TopLeft origin у края и все остальные
экраны/анимации проекта остаются в общем визуальном долге. Реестр не повышается по
одному этому срезу.
