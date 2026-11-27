# Дизайн: экраны, взаимодействия и протокол приёмки

Версия 0.2 · 27.11.2026 · исходный статус всех runtime-проверок: **NOT RUN**.

[Требования VIS](DESIGN_REQUIREMENTS.md) · [Основания](HICS_DESIGN_EVIDENCE.md) · [Оглавление](README.md)

## 1. Что является доказательством

Статический макет подтверждает композиционное решение, снимок работающего приложения — конкретный отображённый кадр, input trace — маршрутизацию события, accessibility inspection — семантическое дерево, frame trace — ритм рендера. Один вид доказательства не заменяет остальные. Дизайн не принимается по количеству картинок и строк требований.

Для каждой проверки сохранять: build/commit приложения и HICS, Qt/KF версии, compositor/session type, GPU/renderer, screen geometry/DPR, UI/text scale, тема, locale/input method, fixture dataset, последовательность действий и ожидаемый результат. Скриншоты без этих сведений — иллюстрация, не воспроизводимый acceptance run.

PASS — все указанные assertions проверены; FAIL — наблюдаемое нарушение; NOT RUN — не выполнялось; BLOCKED — отсутствует необходимый стенд/API. Пропущенный тест не зелёный. Изменение requirements/baseline требует review причины, а не автоматического согласия с новым снимком.

## 2. Перечень обязательных экранов

| Screen ID | Экран | Варианты | Ключевой результат |
|---|---|---|---|
| S01 | Home/обычная папка | Мало, много, длинные имена | Понятная hierarchy и доступные команды |
| S02 | Grid | Иконки, thumbnail, mixed types | Устойчивые ячейки и selection |
| S03 | Details | Много колонок, horizontal scroll | Совпадение header/rows, поля доступны |
| S04 | Compact | Длинные имена, узкое окно | Направление навигации понятно |
| S05 | Tree | Глубокая вложенность, error child | Expander и open различимы |
| S06 | Columns | Несколько уровней, multi-select | Active column и следующий уровень корректны |
| S07 | Gallery | Portrait/landscape/transparent/document | Preview identity и contain |
| S08 | Split | Local/local, local/remote, offline | Область каждой команды очевидна |
| S09 | Sidebar drawer | Узкий режим и обычный | Закладки/устройства доступны |
| S10 | Search/filter | Loading, partial, empty, invalid | Scope и результат не двусмысленны |
| S11 | Inline rename | Extension, long text, conflict | Ввод сохранён, target закреплён |
| S12 | Batch rename | 1k entries, циклы, invalid names | Old→new и список ошибок |
| S13 | Quick preview | Ready/loading/failed/unsupported | Не пустая карточка и не чужое содержимое |
| S14 | Properties | Один, группа, mixed permissions | Значения копируются, права не искажены |
| S15 | Conflict | File/file, dir/dir, file/dir | Source/destination и последствия ясны |
| S16 | Jobs | Queued/running/waiting/partial/error | Прогресс соответствует фазе |
| S17 | Permanent delete | Разные counts/long names | Точное действие и безопасный initial focus |
| S18 | Network connection | URI form, credentials, host-key error | Нет секрета в label/log, доступна отмена |
| S19 | Device | Mounting/unlock/busy/removal | Pending и failure относятся к устройству |
| S20 | Settings | Narrow, search reveal, reset, error | Контролы и scroll не теряются |
| S21 | Menu/tooltip | Каждая граница viewport, submenu | Clamp, input и keyboard корректны |
| S22 | Restore session | Offline tabs, crash report | Нет автоматической опасной операции |
| S23 | Drag/drop | Over files/empty/sidebar/tab/edge | Действие и назначение видимы |
| S24 | Empty/error | Empty folder/filter/offline/denied | Конкретная причина и следующий шаг |

Это не список реализованных экранов. Для функций P2 соответствующий экран добавляется при их реализации, не исключая общие требования доступности и визуального state.

## 3. Fixtures визуальной проверки

### 3.1. Имена и записи

Использовать наборы с одинаковым именем в разных папках, скрытыми `.env`/`.config`, многоточечным расширением `archive.tar.zst`, файлами без расширения, длинными непрерывными именами, кириллицей, Arabic/CJK/emoji, combining marks, bidi, control characters и не-UTF-8 байтами. Данные создаются во временной области и никогда в пользовательских каталогах.

Задать объекты с link/dangling link/hardlink, readonly, executable, cut state, inaccessible metadata, changed externally и stale remote status. Цель — проверить различимость, а не сразу исполнить каждый опасный вариант.

### 3.2. Изображения и документы

Portrait/landscape/square, полностью прозрачный PNG, изображение с EXIF rotation, ICC profile, очень маленькое и очень большое разрешение, многополосный цветовой тест, PDF с длинной страницей, текст с длинной строкой, media без доступного codec, malformed fixture. Различать unsupported/failed/limit exceeded. Нельзя подменять все preview одним красивым demo-фото.

### 3.3. Размеры и языки

Окна 1440×900, 1200×800, 900×650, 640×480; стресс 480×360 logical. Проверить DPR 1/1.25/1.5/1.75/2 отдельно от UI scale 0.75/1/1.5/2 и text 1/1.5/2. Не нужен полный декартов набор: pairwise coverage плюс обязательные крайние сочетания.

Обязательные крайние: 640×480 с text=2; split 900×650 с русским; русский с длинными backend errors; RTL с путями mixed script; перенос между двумя мониторами с разными DPR/UI профилями при открытом меню и preview. Верхние размеры не обещают fit всего одновременно.

## 4. Матрица групп требований и процедур

Все ID VIS-001…VIS-220 должны попадать хотя бы в одну процедуру. Групповая связь ниже не заменяет отдельную assertion при практическом запуске: отчёт внутри процедуры перечисляет результаты по каждому ID.

| Процедура | Требования | Прогон | Исходный статус |
|---|---|---|---|
| QA-01 | VIS-001…010 | Scale, text metrics, resize, profiles | NOT RUN |
| QA-02 | VIS-011…020 | Top-level, chrome, CSD/SSD, work area | NOT RUN |
| QA-03 | VIS-021…030 | Palettes, contrast, transparency, effects off | NOT RUN |
| QA-04 | VIS-031…040 | Font fallback, names, glyphs, size units | NOT RUN |
| QA-05 | VIS-041…050 | State matrix controls and semantics | NOT RUN |
| QA-06 | VIS-051…060 | Breadcrumb/address/tabs/history | NOT RUN |
| QA-07 | VIS-061…070 | Sidebar/devices/split | NOT RUN |
| QA-08 | VIS-071…080 | Grid/compact, recycling and mouse selection | NOT RUN |
| QA-09 | VIS-081…090 | Details/tree/columns/gallery | NOT RUN |
| QA-10 | VIS-091…100 | Input arbitration, focus, held gesture | NOT RUN |
| QA-11 | VIS-101…110 | Menus, tooltip, popup lifecycle | NOT RUN |
| QA-12 | VIS-111…120 | Forms, rename, IME and errors | NOT RUN |
| QA-13 | VIS-121…130 | Search and content states | NOT RUN |
| QA-14 | VIS-131…140 | Inspector/preview identity/lifecycle | NOT RUN |
| QA-15 | VIS-141…150 | Jobs/conflicts/destructive dialogs | NOT RUN |
| QA-16 | VIS-151…160 | Settings geometry/scroll/state | NOT RUN |
| QA-17 | VIS-161…170 | Drag feedback and pointer-only alternatives | NOT RUN |
| QA-18 | VIS-171…180 | Motion interruptions/time/state | NOT RUN |
| QA-19 | VIS-181…190 | Reduced motion/effects/resources | NOT RUN |
| QA-20 | VIS-191…200 | Scroll synchronization and update stability | NOT RUN |
| QA-21 | VIS-201…210 | Locale, mixed DPI, Orca, input modes | NOT RUN |
| QA-22 | VIS-211…220 | Доказательства, baselines, release gates | NOT RUN |

## 5. Детальные adversarial-сценарии

### C01. Нажатие во время перестройки каталога

Открыть 10k записей с сортировкой. Навести на файл B, press, внешним процессом добавить A перед ним, изменить metadata B, удалить соседний C, затем release. Повторить в grid/details/columns, при delayed list transition и reduced motion.

Ожидание: release не открывает A/C/новый объект, команда относится к B либо безопасно отменена при исчезновении B. Видимая press-индикация не прыгает к соседу. Результат backend не выводится под чужим именем. Записать entry IDs, pointer coords и текущие layout bounds, а не только видео.

### C02. Inline rename и watcher burst

Ввести новое имя, не подтверждая; параллельно создать/удалить пачку соседних записей, поменять sort metadata, resize окно. Применить сначала успешный rename, затем backend collision, затем удалить target снаружи.

Ожидание: введённый текст и focus сохраняются, cursor не отстаёт; ошибка относится к исходному объекту. Поле не возникает на новом row index. Escape отменяет edit, не job и не session. В конце нет скрытого editor с keyboard grab.

### C03. Превью A→B→C с поздними ответами

Открыть тяжёлый preview A, быстро выбрать B и C. Искусственно задержать ответы так, чтобы C завершился раньше A/B. Повторить с worker crash и rename текущего файла.

Ожидание: показан только C в актуальном контексте; A/B не назначаются label C. Старый кадр допускается лишь в отдельно обозначенном состоянии перехода, исключающем ошибочное восприятие принадлежности. При crash виден fallback, а список и keyboard продолжают работать.

### C04. Popup у края и уезжающий anchor

Открыть меню в четырёх углах, увеличить text scale, открыть подменю, прокрутить родителя, переместить окно на другой монитор. Во время enter/exit нажать внутри и снаружи.

Ожидание: popup в доступной области, текст и последние пункты доступны, выбор исполняется один раз. Открывающий press не активирует пункт. После close нет invisible interception. Если anchor уничтожен, popup закрывается, focus возвращается существующему owner context.

### C05. Раскрытие настроек внизу страницы

Прокрутить до карточки около нижней границы. Открыть её, затем вложенную, обновить model одного поля, начать ручной scroll во время раскрытия и быстро свернуть.

Ожидание: контент не скачет к началу/концу от промежуточного implicitHeight; двойной compensation вложенных карточек отсутствует. User scroll имеет приоритет. Focus в скрываемой секции переносится на её заголовок до отключения descendants.

### C06. Связанный blob и reparent

Открыть morphing popup из кнопки, на 25% resize parent, на 50% закрыть, немедленно открыть вновь. Повторить с отключением shadows/blur и сменой темы.

Ожидание: визуальная связь не отделяется от содержимого; reparent не прыгает по координатам; shadow off не скрывает меню; весь input соответствует текущему положению. Вне HICS без effects остаётся обычная рабочая поверхность.

### C07. Reduced motion на каждом этапе

Для M01…M12 включить настройку при 0/25/50/75/100% elapsed. Затем выключить и повторить последовательность. Проверить spring/anchor/cursor/shader/list transitions и индикаторы загрузки.

Ожидание: конечная geometry и semantic state согласованы; нет невидимого pending ScriptAction, вечного running, focus в закрытой области и ошибочного выполнения deferred command. Idle после перехода не содержит декоративных frame requests.

### C08. Полностью мышиный сценарий

Без Ctrl/Shift и без ввода текста клавиатурой выбрать несмежные файлы, скопировать в другую папку, выбрать конфликтную политику, отменить задание, изменить вид/колонки, переставить закладку и вкладку, открыть скрытые места, восстановить элемент корзины. Имена новых объектов можно задавать через доступную экранную клавиатуру; наличие текстового ввода само по себе не отменяет задачу доступности команд.

Ожидание: ни одна команда не требует обязательного modifier/drag; есть click targets и диалоги назначения. Для reorder/resize проверяются команды альтернативы. Не считать наличие keyboard shortcut выполнением этого прогона.

### C09. Полностью клавиатурный сценарий

С тем же набором данных пройти toolbar→sidebar→pane→inspector, выбрать диапазон/несмежные объекты, открыть контекстное меню, preview, свойства, batch rename, конфликт и jobs. Повторить с Orca и IME.

Ожидание: focus виден, порядок предсказуем, Escape возвращает на один контекст вверх, Enter не запускает опасную default команду в неожиданном диалоге. Text editor перехватывает собственные undo/clipboard.

### C10. Поиск и неполные результаты

Открыть папку с запретом доступа в подпапку, начать content search, сменить scope, очистить chip, разорвать сеть. Подать поздний ответ первого поколения.

Ожидание: актуальный query/scope видны, partial/offline не превращаются в «0 совпадений». Clear и retry имеют понятную область. Scroll результатов и открытое меню не переадресованы к другой generation.

### C11. Конфликт и маленькая work area

File/file и file/directory с длинными именами, датами другой locale, mixed types и большим preview. Resize до 640×480, text=2, RTL. Проверить список оставшихся конфликтов.

Ожидание: источник/назначение не перепутаны; destructive choice не попал под начальный pointer после появления; cancel доступен, последствия «для остальных» прочитываются. Обе колонки могут стать вертикальными, но смысл сохранён.

### C12. Фазы прогресса и частичный успех

Отдельно stalled prepare, transfer unknown size, byte total=100% до завершения metadata, ожидание пользователя, cancel in flight и частичный failure.

Ожидание: формулировка соответствует фазе; завершение не рисуется раньше backend; cancel показывает «Отменяется», а не фиктивный rollback. Отчёт доступен после toast и закрытия popup.

### C13. Несколько мониторов

Перенести окно/tooltip/dialog между экранами с DPR 1 и 1.5/2, разными UI профилями и разными work areas. Изменить scale монитора во время открытого preview и press в toolbar.

Ожидание: одна адаптация geometry, новые raster sizes без постоянного re-decode, правильный screen owner popup. Ни focus, ни release не перескакивают на другое действие. Font size не растёт при каждом round trip.

### C14. Палитра и прозрачность

Light/dark/high contrast, светлые/тёмные/пёстрые обои, transparent chrome on/off, shadows off, grayscale screenshot и различные accents. Сравнить все meaningful text/control pairs в rest/hover/selected/focused/error.

Ожидание: контраст удовлетворяет целям; текст остаётся читаемым в промежуточных theme frames либо transition отключён. Disabled не исчезает полностью, cut не сливается с inaccessible. Декоративный shadow не единственный разделитель поверхности.

### C15. Фракционная геометрия и raster

Мелкие glyphs, строка с baseline, 1-unit borders, checked marks, длинное имя; resize на 1 logical unit, scale 125/150/175%. Сравнить settled и moving frames.

Ожидание: после settle нет систематического blur/сдвига icon center и исчезнувших hairlines. Допустимые отличия rasterizer фиксируются; auto baseline approval не скрывает обрезку букв.

### C16. Scrollbar и nested scrolling

Колесо над content/scrollbar/popup, thumb drag, PageDown/Home/End, touchpad momentum, overflow count, model reset/reconciliation, top/bottom margins и content меньше viewport.

Ожидание: bar и content согласованы без скачка при смене способа ввода. Popup не прокручивает задний список. Некорректная нормализация не приводит к недостижимому последнему файлу. Нет бесконечного rebound/fake-flick цикла.

### C17. DnD и исчезновение назначения

Drag нескольких объектов через tab/sidebar в папку, hover-open, edge scroll, смена Ctrl/Shift, исчезновение устройства/закрытие окна target. Выполнить cancel на каждом этапе.

Ожидание: состав source сохранён, target/action показаны, invalid target объяснён. Cancel очищает ghost/highlight/autoscroll. Принятый drop не объявляется завершённым transfer до backend result.

### C18. Виртуализация и recycling

Прокрутить 100k entries, отметить несколько, открыть popup, быстро выйти и вернуться, обновить metadata невидимой записи. Переключить grid/details/columns.

Ожидание: reused delegates не наследуют чужие состояния; число живых thumbnail requests и GPU textures ограничено; selection стабилен по ID. Не требовать рисования всех строк ради теста.

### C19. Клавиатурная доступность вне счастливого пути

Вызвать credential error, timeout preview, частичный доступ поиска, mixed permissions, disabled операция и reset shortcuts conflict.

Ожидание: есть semantic error announcement и достижимые repair/retry/cancel controls. Техническая причина читается/копируется без секрета. Screen reader не застревает на loading indicator.

### C20. Закрытие и восстановление UI

С открытым диалогом и jobs закрыть окно, выбрать вернуться; повторить с background continue и восстановлением. Закрыть owner popup и уничтожить model while waiting.

Ожидание: modal/focus grabs сняты, jobs сохранены по политике, восстановление не открывает десятки password prompts и не повторяет удаление. Нет stale overlay/preview worker callback к разрушенному окну.

## 6. Протокол замеров и результаты

### 6.1. Пространственная корректность

Снимать layout/hit rectangles в логических координатах, фактический DPR и pointer events. Проверять четыре угла/центр каждого критического target, gap соседних контролов, border и transformed state. Assertion на наличие QML object не доказывает, что он виден и кликабелен.

### 6.2. Motion и задержка

Разделять input timestamp, изменение модели, frame submission и present на экране. Не называть время до binding evaluation полной input-to-photon latency. Для nominal transition записать траекторию property, реакцию на retarget и время settle; для spring контролировать velocity/overshoot и прекращение frame requests.

Frame budgets зависят от refresh: 60 Гц ≈16.67 ms, 120 ≈8.33, 165 ≈6.06, 240 ≈4.17 — это расчёт интервала, **не результат приложения**. Работу на 165/240 Гц нельзя объявить проверенной тестом на виртуальном 60 Hz output.

Измерять idle, скроллирование, загрузку thumbnail, большую файловую операцию и одновременный search отдельно. Qt Quick profiler и compositor traces показывают разные части pipeline. Не создавать постоянный frame loop ради стабильного графика.

### 6.3. Контраст

Измерять resolved semantic colours и реальную композицию прозрачных слоёв. Для текста не судить только по одному антиалиасному краевому пикселю, но дополнительно смотреть реальную читаемость thin glyph. Для состояния документировать, какая граница/значок передаёт смысл и с чем сравнивается. Цветовые пары проверяются в каждом relevant state, а не по одному primary цвету.

### 6.4. Ресурсы

Снять память, fd, threads, child processes, GPU textures/allocations если инструменты доступны, frame requests и wakeups. Прогон 1000 open/close preview и 1000 popup cycles проверяет тренд, не только мгновенный peak. Media и jobs учитываются отдельно от idle chrome.

### 6.5. Формат записи проверки

```text
Run ID / date:
Requirement IDs:
Build / dependency versions:
Environment / theme / scales / locale:
Fixture / operation steps:
Expected assertions:
Observed result per assertion:
Status: PASS | FAIL | NOT RUN | BLOCKED
Artifacts: screenshot / video / input trace / a11y dump / profiler
Known scope limits:
```

Ни один runtime-run этим документом не заявляется: этот блок — шаблон будущего отчёта.

## 7. Release blockers и классы дефектов

P0 визуально-интерактивный блокер: команда на другом объекте, скрытый overlay перехватывает ввод, source/destination перепутаны, destructive confirm недостижим/случайно активируется, чужой preview под текущим именем, потеря введённого имени, неснимаемый focus trap, некорректная видимость критической ошибки.

P1: недоступный путь мышью/клавиатурой, сломанный scale/RTL, потеря scroll/selection на обычном обновлении, нечитаемый текст важной команды, uncontrolled motion при reduced motion, неостанавливающийся декоративный renderer.

P2: локальная косметическая неоднородность без потери смысла/управления. Cosmetic priority не означает автоматическое разрешение пропустить требование; исключение документируется с причиной и областью.

До релиза нет открытых P0/P1 в заявленной матрице; непроверенные mandatory cases остаются gate. Наличие эстетически удачного screenshot не компенсирует ни одного blocker.

## 8. Существующие тесты HICS и границы переиспользования

Прочитаны точки входа `integration_settings_design.py` и `integration_window_tokens.py`; найдены `integration_font_rendering.py`, `integration_gtk_palette.py`, `integration_window_decorations.py`. Первые два подтверждают существование проверок узких settings layouts, сохранения контекста и per-screen tokens, но в этом проходе они не запускались.

Эти тесты завязаны на Quickshell/HICS и не являются готовыми тестами отдельного Qt Quick executable. Переиспользуются fixtures/идеи и отдельные публичные helpers после аудита, а не весь shell runtime. Новые runtime-тесты запускаются в изолированном nested compositor/private XDG/DBus, без ввода в рабочий сеанс пользователя.

## 9. Пакет для слияния с основным ТЗ

Перед передачей сохранять: DESIGN_REQUIREMENTS как нормативную часть; HICS_DESIGN как описание существующей системы; HICS_DESIGN_EVIDENCE и JSON manifest как provenance; DESIGN_ACCEPTANCE как gate plan. Не смешивать NOT RUN с готовыми результатами.

В итоговом большом документе источник каждой design decision должен оставаться доступен. Если новая архитектура меняет toolkit, сохраняются наблюдаемые requirements, а implementation examples HICS пересматриваются. Если меняется продуктовая задача, явно решается судьба связанных VIS ID и проверок.
