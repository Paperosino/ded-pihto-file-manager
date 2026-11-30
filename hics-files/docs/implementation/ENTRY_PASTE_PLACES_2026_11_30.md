# Entry completion, вставка имени и Places — 30.11.2026

Цель всего проекта — полная спецификация Rust + QML и оформление/анимации HICS —
остаётся незавершённой. Этот протокол описывает проверенный локальный проход.
Нормативные источники: spec 12 (панели/адаптация), spec 13 §9 (rename/paste),
spec 14 (фокус/клавиатура), spec 15 §4–5 (места/закладки), spec 21 (доступность).
Реестр не повышает ни одного требования до met по этому проходу.

## Результат

- Enter completion возвращает фокус к файлам только если редактор ещё владеет
  фокусом и после admission не было нового ввода. Реальный клик в фильтр или
  открытие его ComboBox остаются владельцами нового фокуса. Обычный mkdir/rename
  сохраняют возврат к содержимому; Tab continuation использует прежний контракт.
- FilenamePastePolicy применяется к существующему TextField создания/переименования:
  CRLF/CR/LF/NEL/U+2028/U+2029 превращаются в пробелы; вставка ограничена 255
  декодированными байтами с учётом оставшегося расширения и обеих частей выделения.
  ICU определяет графемные границы в полном retained-prefix/payload/suffix контексте.
  Явные byte escapes сохраняются, неполная/невалидная итоговая грамматика не меняет
  поле и даёт локализованную inline-ошибку. Обычный набор не обрезается молча.
  Undo/Redo остаются нативными; поддержаны Ctrl+V, Shift+Insert и текстовое меню.
- Lazy clipboard callback не может применить старую вставку после уничтожения,
  повторного использования редактора, изменения текста/selection/режима/readOnly,
  pending state или нового input intent; ABA отслеживается отдельными revisions.
- PlacesSidebar: стандартная панель 224 px, модальный Drawer при ширине <700;
  навигация Home/Root/XDG, поиск, Ctrl+D/кнопка добавления, редактор названия,
  F2, удаление только закладки, Alt+Up/Down и контекстные действия порядка.
  Обе формы используют один PlacesModel и стабильную reconciliation по id.
  F9 внутри Drawer имеет собственный key route; другой modal запрещает toggle.
  Motion M04 использует BezierSpline и штатный массив кривой, reduced motion —
  штатную нулевую длительность. Поля используют семантические роли Theme.
- `bookmarks.toml` версионирован, ограничен по размеру/числу записей, сохраняет
  неизвестные поля/комментарии, использует cooperating nonblocking flock и
  существующий atomic writer. IO/parsing/availability выполняются на worker.
  Watch-before-read и повторная регистрация замечают atomic replacement.
  Неизвестные/недоступные пути сохраняются. Переполнение order=i64::MAX теперь
  перенумеровывает ограниченный список в прежнем порядке перед append.
- Общий AccessibilityHost больше не теряет связь cursor/contentY с viewport
  после imperative assignment: обе стороны синхронизируются сигналами.
- Checked rename/mkdir publication сначала вызывает публичный forceLayout:
  отложенные remove/insert завершаются до установки проверенного cursor.
  Guards URI/identity/owner/revision не ослаблены; engine/journal не подменены.

Gallery actions следуют центру редактируемого имени, с clamp по доступной области.
Промежуточное центрирование всей полосы (44689a0) было ошибкой root: functional
oracle подтверждал численный центр, но блок визуально относился к соседним файлам.
Финальный независимый review отклонил этот кадр. Правило и геометрический oracle
возвращены к семантической связи field→actions; ширина общей полосы — лишь bounds.
Ранний gallery-alignment-red проверял неправильный контракт и не доказывает баг;
новый gallery-semantic-anchor-red показывает отрыв actions от поля на старом бинарнике.

## Дефекты и доказательства причины

1. Старый Enter забирал более новый focus у фильтра. Controlled real input при
   creating=true воспроизводит RED; исправленная версия проходит все пять видов.
2. Native TextInput хранит переводы строк и принимает >255 ASCII bytes: отдельный
   native-only executable Qt 6.12.0 подтверждает необходимость политики.
3. Legal pre-lifetime baseline a644454 собирается и падает на lazy readOnly
   callback; c558238 проходит тот же harmless oracle и полную SDK-пробу.
4. Старый host после первой записи держит stale cursor/scroll. Одинаковая Qt
   ListView-проба с frozen old/new host даёт baseline exit1 и green exit0.
5. Actual app с hardlink и переименованием row0→row0 показал порядок:
   admission=true → directoryCreated(0) → native currentIndex=1 → пропущенный
   по generation старый refresh callback. Trace-only код удалён.
   Qt 6.12 `applyModelChanges` откладывает updateCurrent до layout; публичный
   [forceLayout](https://doc.qt.io/qt-6/qml-qtquick-listview.html#forceLayout-method)
   завершает pending model changes. Native negative control без раннего layout
   падает на неизменённом assertion; исправление проходит actual app.
6. Runtime/PNG выявили чёрный placeholder, лишний section text, height binding
   loop, неверный easing.type и недостижимый F9-close в modal Drawer. Все исправлены
   до визуальной приёмки, а не скрыты фильтром предупреждений.

Тестовые ошибки также различены с продуктом: у Qt Basic ComboBox клавиши получает
сам control, не обязательно popup.activeFocus; Ctrl+F здесь не был реализован;
внутренний Details mode называется list. Повторный selectAll после Undo требует
существующего deselect→selectAll helper. Требование восстановить конкретный
backward selection edge заменено точной parity с untouched Qt, где getters сами
несогласованы. Повторный клик по одной строке убран из setup: он вызывал случайную
активацию файла; новые пробы явно запрещают activation/error/chooser side effects.

## Проверки

Исполняемый файл: `/var/tmp/dpfm/target-base/debug/hics-fm-app`.
Финальный SHA256: `9ded6f95674be3764c6e6a9a3da7a5514dfac0248072606036d8651e6b685cab`.
Предыдущий behavioral checkpoint: `ea8066865475633ceb1036204602001dd8643a440c7180d7c5300a75d52bef43`;
его матрицы отделены от последующей Gallery-only placement коррекции по SHA в manifests.
Qt SDK/runtime 6.12.0; Qt6 lrelease 6.12.1; ICU 78.3. System/private Qt не заменялись.

- Полная suite: 777 libtest ok, ignored=0, 8.4 s на этой машине. Audit сообщает
  пять SKIPPED markers (включая helper self-test): это не доказательство отсутствия
  conditional skips. Второе дисковое st_dev проверялось через HICS_FM_TEST_SECOND_FS;
  tmpfs не служил cross-filesystem подменой.
- Строгий workspace/all-targets/all-features Clippy, fmt и diff check — PASS.
  После lint-only правки assertions отдельно повторены все пять bookmarks tests.
  Старые C++ warnings в legacy smoke code остаются: Clippy PASS не означает
  нулевых предупреждений всех языков.
- Шесть actual-app filename paste cases в Details/Icons: независимый byte inventory
  и пустой journal до Enter, точный namespace/identity/single transaction после;
  Ctrl+V/Shift+Insert/menu, malformed raw escape, highlight, Undo/Redo, current URI
  и равенство pane/native cursor. Все PASS, PNG просмотрены после исправлений.
- Final rename matrix: 30 en cases, 10 ru/narrow/reduced cases, два filter-clear
  cases и narrow Gallery scroll; дополнительный wide Gallery geometry check.
  После последней Gallery-only visual коррекции отдельно повторены five Gallery
  cases (inside/cancel/menu actions/newer menu/ru narrow scroll) и hidden-band.
  Обычный/новый pointer mkdir, Places en/ru write+restart/watch, три split retention
  cases и hidden-band rollback/late release — PASS. Это controlled offscreen input.
- Semantic QM freshness, 1172 сообщений двух основных каталогов, motion references,
  contrast/glyph checks, семь suite-helper и десять private-runtime-helper tests.

Данные доказательств архивируются в
`/var/tmp/dpfm/evidence-entry-paste-places-20261130/`: manifest, SHA256SUMS,
логи/JSON/JSONL/TOML, frozen SDK/component sources и выбранные кадры в frames.tar.gz.
Промежуточные попытки с неправильным oracle/launcher не считаются PASS.
Один helper invocation ошибочно использовал default /tmp; TemporaryDirectory
очистил данные, оба helper набора повторены с проверенным disk TMPDIR.

## Что остаётся открытым

Это не полная приёмка spec 12/13/14/15/21 и не заявление о полном M3 соответствии.

- QClipboard::text acquisition пока синхронный и неограниченный; bounded decoder
  не делает foreign clipboard чтение асинхронным. Следующий transport должен
  использовать существующий Qt-owned async FD/worker механизм, cancellation,
  лимиты размера/времени и те же stale-intent guards, без второго data device.
- PRIMARY/middle-button branch не доказана на Wayland/X11: offscreen её явно SKIP.
  Полный platform IME, AT, touch и native pointer/compositor matrix остаются.
  Public cursor excursion для undo separator даёт transient direct IME/AT events
  даже под QSignalBlocker: финальная parity проверена, невидимость уведомлений нет.
- Paste integration в Tree/Columns/Gallery и иных локалях требует отдельной матрицы.
- Реальный pointer DnD закладок, несколько экземпляров/окон и внешний конкурентный
  редактор, symlink-canonicalize VFS, target-availability watchers, сохранение/изменение
  ширины и групп панели ещё не приняты. Cooperating flock не сериализует чужой editor.
  Worker stat на недоступном сетевом mount не даёт гарантии bounded shutdown.
- UDisks/mounts, Trash/Recent destinations, network, tags/smart folders, GTK/KDE
  import, modifier new-tab/window и folder-source DnD не входят в этот локальный
  срез и остаются частью полной исходной цели. Наличие handler не считается met.
