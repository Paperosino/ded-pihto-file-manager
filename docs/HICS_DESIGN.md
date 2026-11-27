# Внешний вид, компоненты и движение HICS

> Редакция исследования 0.2. Этот файл описывает механизмы HICS. Нормативное дополнение: [220 требований к интерфейсу](DESIGN_REQUIREMENTS.md), [доказательная база](HICS_DESIGN_EVIDENCE.md), [протокол приёмки](DESIGN_ACCEPTANCE.md). Проектные требования не считаются выполненными по факту наличия похожего shell-компонента.

Срез исходников: 27.11.2026, commit `b042106`. Это анализ кода; визуальная проверка работающей оболочки и измерение плавности в этой задаче не выполнялись. Значения ниже — defaults, пользовательские и экранные настройки могут их изменять.

[Навигация](README.md) · [Основное ТЗ](SPECIFICATION.md)

## 1. Характер оформления

HICS использует семантическую Material-палитру, variable fonts, округлённые поверхности, состояния hover/press, выразительные spatial/effects transitions и соединяемые SDF-поверхности. Это собственная комбинация механизмов, а не основание объявлять приложение точной реализацией какой-либо версии Material Design.

Для файлового менеджера выразительность относится прежде всего к оболочке окна: поиску, инспектору, popup и индикатору заданий. Имена и позиции файлов должны быть стабильны. «Живой» рабочий стол не требует подпрыгивания каждой строки и перестройки сетки при hover.

## 2. Первичные локальные источники

Все пути относительно корня репозитория HICS; это реальные файлы, прочитанные при исследовании.

| Файл | Что подтверждает |
|---|---|
| `shell/plugin/src/Hyprstack/Config/tokens.hpp` | Исходные шкалы radius, spacing, padding, durations, кривые |
| `shell/plugin/src/Hyprstack/Config/appearanceconfig.hpp` | Типографика, font family, transparency, scale, reduced motion, high contrast |
| `shell/plugin/src/Hyprstack/Config/anim.cpp` | Построение QEasingCurve::BezierSpline сегментами |
| `shell/plugin/src/Hyprstack/Config/tokensattached.cpp` | Наследование Tokens.screen и перепривязка scale/font |
| `shell/services/Colours.qml` | M3 palette, high contrast, прозрачность и luminance adjustment |
| `shell/services/FontRendering.qml` | Политика растеризации текста |
| `shell/components/StyledText.qml` | Цвет/роль текста, PlainText, реакция на font rendering |
| `shell/components/MaterialIcon.qml` | Material Symbols, оси fill/grade, отдельная растеризация |
| `shell/components/StateLayer.qml` | Hover opacity, ripple, focus border, keyboard hooks |
| `shell/components/Anim.qml`, `CAnim.qml`, `AnchorAnim.qml` | Диспетчеризация motion tokens и различия wrappers |
| `shell/components/MotionSpring.qml` | Пружина по frame time, substeps и остановка |
| `shell/components/controls/StyledTextField.qml` | Поля ввода и эффекты состояния |
| `shell/components/controls/StyledProgressBar.qml` | Общая инфраструктура progress и wave |
| `shell/components/controls/LoadingIndicator.qml` | Загрузка, morph и reduced-motion guard |
| `shell/components/containers/StyledWindow.qml` | PanelWindow, layer-shell и scope экрана |
| `shell/modules/nexus/common/BlobPopup.qml` | Связь кнопки и раскрытого содержимого одной BlobGroup |
| `shell/plugin/src/Hyprstack/Blobs/blobgroup.hpp` | Smoothing, color, shadow и список форм |
| `shell/plugin/src/Hyprstack/Blobs/blobrect.cpp` | Инерционная деформация и затухание |
| `shell/plugin/src/Hyprstack/Blobs/shaders/blob.frag` | SDF, circular smooth min/max, fixed array |
| `shell/modules/dock/DockContent.qml` | Волна, membrane geometry, input routing и импульс поглощения |

Наличие компонента не означает, что его можно скопировать без зависимостей: многие QML imports относятся к `qs.services`, `Hyprstack.*` и Quickshell.

## 3. Цветовые роли

Каноническое состояние в `Colours.qml`: current, preview, contrast, tPalette; `palette` выбирает high contrast либо preview/current. Не хардкодить выбранную тёмную палитру приложения как идентичность HICS.

| Назначение в файловом менеджере | Семантическая роль |
|---|---|
| Основное полотно | m3surface либо surfaceContainerLowest по контексту |
| Боковая область / chrome | surfaceContainerLow / surfaceContainer |
| Приподнятый инспектор и popup | surfaceContainerHigh / Highest |
| Основной текст | onSurface |
| Вторичная информация | onSurfaceVariant |
| Активная команда / focus | primary / onPrimary |
| Выделение | primaryContainer / onPrimaryContainer с проверкой контраста |
| Граница / разделитель | outline / outlineVariant |
| Ошибка | error / errorContainer с соответствующим on-color |

Это проектное сопоставление, не обязательные текущие цвета каждого виджета оболочки. Итог подтверждается скриншотами и контрастом.

### 3.1. Прозрачность

Defaults `AppearanceTransparency`: enabled=false, base=0.85, layers=0.4. `Colours.layer()` возвращает исходный цвет при отключении. При включении цвет корректируется с учётом light mode, luminance обоев и слоя.

Не считать 0.85 обязательной opacity всего окна. Окно с обычным текстом должно оставаться читаемым на любых обоях. Файловые списки по умолчанию непрозрачны; прозрачность chrome допустима только с проверкой контраста. Blur задаётся compositor policy, а не притворной копией фона экрана. При отсутствии compositor support — непрозрачный fallback.

### 3.2. Высокий контраст

Фактическая contrast palette: тёмные поверхности, белые foreground/outline, жёлтый primary, cyan secondary, розовый error. В приложении следует использовать роли и внешний профиль; не создавать независимую конкурирующую настройку HICS high contrast. Вне HICS допускается системный fallback и собственный явный выбор.

## 4. Размеры и формы

В tokens.hpp у rounding, spacing и padding общая численная шкала, но разная семантика.

| Token | Базовое значение |
|---|---:|
| extraSmall | 4 |
| small | 8 |
| medium | 12 |
| large | 16 |
| largeIncreased | 20 |
| extraLarge | 28 |
| extraLargeIncreased | 32 |
| extraExtraLarge | 48 |
| rounding.full | Максимальный int, интерпретировать компонентом как pill |

Значения масштабируются через appearance и экранные токены. Не записывать масштабированный radius обратно в исходный профиль и не умножать UI scale второй раз поверх уже масштабированных значений.

Предлагаемые роли приложения: мелкие маркеры — extraSmall/small; поля и кнопки — medium/large; popup/инспектор — large/extraLarge; крупные launch surfaces — extraLarge. Строка таблицы не обязана иметь radius 28. Если прямоугольник узкий, radius ограничивается половиной меньшей стороны.

Минимальная цель hit target — 32 логических px для плотного desktop UI, более крупные 40–44 для основных кнопок/режима повышенной доступности. Это новые проектные цели, не извлечённые токены. Визуальная и кликабельная геометрии должны совпадать.

## 5. Типографика

В appearanceconfig.hpp заданы:

| Роль | Family default | Large / Medium / Small | Weight |
|---|---|---|---|
| Headline | GoogleSansFlex | 32 / 28 / 24 | Medium |
| Title | GoogleSansFlex | 22 / 16 / 14 | Medium |
| Body | GoogleSansFlex | 16 / 14 / 12 | Normal |
| Label | GoogleSansFlex | 14 / 12 / 11 | Medium / Medium / Normal |
| Mono | monospace | 16 / 14 / 12 | Normal |

Это размеры конфигурации шрифта, не таблица гарантированных физических px. Фактический Qt font build и effective scale определяют итог; point/pixel size нельзя смешивать при переносе.

Имена файлов — body role, toolbar — label, диалоги — title; точные пути/permissions/checksum могут использовать mono. Не делать весь список моноширинным. Имена — PlainText: файл с `<b>` в имени не становится rich text. Ellipsis не уничтожает расширение и допускает просмотр полного имени.

`StyledText.qml` использует FontRendering для native/curve и antialias; текстовые предпочтения пользователя сохраняются. Для иконок отдельная политика. В документах AGENTS есть исторические требования к QtRendering, тогда как прочитанный MaterialIcon явно задаёт CurveRendering: этот срез фиксирует расхождение, а не скрывает его. Перед выделением общей библиотеки требуется визуальная проверка на целевой Qt и согласование актуальной политики; глобальная замена рендерера не входит в это ТЗ.

## 6. Иконки

Font family — Material Symbols Rounded, оси fill и grade, grade в компоненте 0 для light и -25 для dark. Размерные профили ориентированы на 20/24/32/48 до внутреннего пересчёта `1.33` в конфигурации.

Использовать реально поставляемые glyph names. Статический список иконок проверяется по assets, отсутствие глифа даёт fallback. Иконки файлов и приложений берутся из MIME/icon theme; Material Symbols не заменяет все пользовательские значки одинаковым листком.

Не кодировать только цветом link, executable, sync failure и cut state. Нужны подпись/overlay/accessible description; overlay count ограничен, чтобы не скрывать thumbnail.

## 7. Общие интерактивные компоненты

StateLayer содержит hover opacity 0.08; ripple стартует с opacity 0.1 и координаты press; focus border имеет ширину 2 и primary color. Ripple не является доказательством завершения команды.

Для нового приложения сохраняются семантика и ощущения, но не обязательная реализация MouseArea. Таблица файлов требует единых selection/input handlers, а не вложенной MouseArea на каждую декоративную область. Checkbox, имя, пустое место строки, rename и drag должны иметь согласованную arbitration.

Фактические controls: StyledTextField, StyledSwitch, StyledSlider, StyledSpinBox, StyledRadioButton, StyledScrollBar, StyledProgressBar, IconButton, IconTextButton, TextButton, SplitButton. Перед выделением общей UI-библиотеки перечислить transitive imports и отделить shell-specific services.

Focus и selection — разные состояния. Нефокусное выделение остаётся различимым. Cut state не использует настолько низкую opacity, что имя нечитаемо. Busy блокирует только конфликтующие действия и не останавливает навигацию.

## 8. Длительности анимаций

Фактические defaults из AnimDurationTokens:

| Категория | Миллисекунды |
|---|---:|
| small / normal / large / extraLarge | 200 / 400 / 600 / 1000 |
| expressiveFastSpatial | 350 |
| expressiveDefaultSpatial | 500 |
| expressiveSlowSpatial | 650 |
| expressiveFastEffects | 150 |
| expressiveDefaultEffects | 200 |
| expressiveSlowEffects | 300 |

Это nominal timing профиля, а не измеренная задержка реакции. Пользовательская scale durations может менять результат. Для часто повторяемой навигации нельзя добавлять ожидание 500 мс до начала I/O.

## 9. Кривые движения

`AnimTokens::buildCurve` берёт по шесть чисел на cubic segment: c1x,c1y,c2x,c2y,endX,endY. Поэтому список из 12 чисел — два сегмента, а не одна CSS cubic-bezier.

| Кривая | Фактические контрольные значения |
|---|---|
| standard | [0.2,0, 0,1, 1,1] |
| standardAccel | [0.3,0, 1,1, 1,1] |
| standardDecel | [0,0, 0,1, 1,1] |
| emphasized | [0.05,0, 2/15,0.06, 1/6,0.4, 5/24,0.82, 0.25,1, 1,1] |
| emphasizedAccel | [0.3,0, 0.8,0.15, 1,1] |
| emphasizedDecel | [0.05,0.7, 0.1,1, 1,1] |
| expressiveFastSpatial | [0.42,1.67, 0.21,0.9, 1,1] |
| expressiveDefaultSpatial | [0.38,1.21, 0.22,1, 1,1] |
| expressiveSlowSpatial | [0.39,1.29, 0.35,0.98, 1,1] |
| expressiveFastEffects | [0.31,0.94, 0.34,1, 1,1] |
| expressiveDefaultEffects | [0.34,0.8, 0.34,1, 1,1] |
| expressiveSlowEffects | [0.34,0.88, 0.34,1, 1,1] |

Spatial curves имеют overshoot; opacity и bounded numeric values не должны выходить за диапазон из-за применения не той кривой. Смена цели во время transition должна быть непрерывной и приводить к последнему состоянию.

## 10. Пружины

MotionSpring.qml: stiffness=280, damping=0.8, target/value/velocity, enabled. Интеграция по frameTime с dt≤0.032 и substeps до 240/с. Затухание останавливает FrameAnimation при разнице <0.0005 и скорости <0.005; disabled немедленно приводит value к target и обнуляет velocity.

Док использует stiffness=360 и конфигурируемый damping. Эти числа относятся к этой модели, не переносятся безразмерно в другую spring API. В приложении пружина допустима для открытия chrome и feedback, но не для размеров строк при появлении каждого файла. При reduced motion enabled=false и нет незавершающегося frame driver.

## 11. Блобы и мембраны

BlobGroup объединяет формы с общим цветом, smoothing и shadow. Shader рассчитывает signed distance rounded boxes и circular smooth min/max; это реальное объединение поверхностей, не размытие двух прямоугольников.

BlobRect моделирует деформацию от скорости, ограничивает растяжение до 0.35, использует damped spring и останавливается при малых delta/velocity. Отдельно учитываются scene coordinates и обратная матрица деформации.

В прочитанном shader фиксированный `dArr[16]`: механизм не рассчитан на бесконечное число SDF-прямоугольников в одном draw. Нельзя группировать 1000 файлов в одну мембрану. Бюджет uniforms/material и фактический maximum rectCount проверяются перед переиспользованием.

BlobPopup связывает кнопку и открытую поверхность одной группой, анимирует положение/размер и opacity содержимого. Для менеджера хороший кандидат — раскрытие поиска, выбор вида и список заданий. Для обычного контекстного меню достаточно согласованной поверхности; видимый мостик не оправдывает ухудшение позиционирования у края экрана.

## 12. Док HICS как референс движения

В DockContent wave вычисляет подъём и масштаб иконок; membrane follows фактическим геометриям. Существуют единый raisedInput и фиксация press target. Motion отключается reducedMotion и GameMode.reduceDockMotion.

В коде есть короткие absorption impulses: membrane 70→240 мс; icon scale 0.86 за 65 мс →1.12 за 95→1 за 180. Это параметры конкретного эффекта поглощения окна, **не универсальный рецепт файлового копирования**.

В файловом менеджере допустим один краткий feedback переноса после подтверждения результата. Не изображать файл уже перемещённым, когда network job лишь поставлен в очередь. Drag ghost и destination highlight должны соответствовать реальному действию.

## 13. Каталог анимаций нового приложения

| Событие | Предлагаемая анимация | Контракт поведения |
|---|---|---|
| Hover кнопки | FastEffects state layer | Нулевая задержка логического hover |
| Press | Ripple/умеренный state change | Команда на корректном release без ожидания ripple |
| Focus | Чёткая рамка, без пространственного движения | Видна сразу |
| Выделение файла | FastEffects fill/outline | Модель selection меняется немедленно |
| Открытие меню | FastEffects opacity, короткий spatial только chrome | Hit testing соответствует видимому |
| Инспектор | Fast/DefaultSpatial resize | Не прыгает scroll anchor списка |
| Split | Управляемое раскрытие второго viewport | Input привязан к фактической геометрии |
| Смена вида | Краткий crossfade видимых элементов | Нет 10k параллельных transitions |
| Вход в папку | Минимальный content transition | Перечисление начинается сразу; нет очереди слайдов |
| Новый файл | Краткая подсветка целевого entry | Watch burst не анимирует весь список |
| Удаление | Стабильное обновление после backend result | Ghost не считается подтверждением |
| Ошибка | Постоянное понятное сообщение | Без встряски всего окна и бесконечного pulse |
| Прогресс | Умеренная интерполяция подтверждённого значения | Не опережает реальную запись |
| Загрузка | Indeterminate при unknown total | Остановка, когда нет потребителя |
| Drag | Ghost, счётчик, подсветка назначения | Зафиксированный состав до конца drag |

Duration выбирается из общей semantic scale; новые значения допускаются только с документированным основанием. Не заставлять каждую файловую команду проигрывать полный брендовый сюжет.

## 14. Reduced motion: найденная граница

`Anim.qml` явно возвращает duration=0 при reducedMotion. `CAnim.qml` также проверяет эту настройку. Прочитанный `AnchorAnim.qml` не содержит такого же локального guard: корректность зависит от вызывающего контекста. `MotionSpring` сам не импортирует GlobalConfig и требует enabled=false от владельца.

Следовательно, нельзя объявить reduced motion глобально решённым фактом наличия одного флага. Новое приложение обязано покрыть все пути: number/color/anchor, spring, ripple, shader deformation, looping indicators, media и list transitions. Этот документ фиксирует риск переиспользования; исходники оболочки в рамках исследования не исправляются.

Контракт нового приложения: при включении во время анимации сразу конечное состояние, нет зависшего промежуточного layout; spinner может быть заменён статическим busy label, подтверждённый прогресс остаётся. Недекоративное видео управляется отдельно пользователем.

## 15. Окно и декорации

StyledWindow сейчас наследует Quickshell PanelWindow с WlrLayershell namespace. Для менеджера это неверный тип top-level: нужен Qt Quick ApplicationWindow/QQuickWindow с обычной ролью xdg_toplevel, resize, maximize, minimize, task switching и системной work area.

CSD/SSD согласуется штатным протоколом и политикой HICS; приложение не рисует вторую рамку поверх SSD. Сохранение внешнего вида HICS не даёт права обходить compositor negotiations и перехватывать всё содержимое как titlebar.

Per-screen theme/scale source привязывается к окну и content root. При переносе между мониторами меняются DPR, icon source size и font metrics без накопления scale. Имена старых QML URI не переименовываются вслепую ради нового бренда.

## 16. Как выделить переносимый дизайн

Предлагается versioned theme contract с цветами, typography roles, spacing/radius, motion, reducedMotion/highContrast и возможностью fallback. Первый вариант — загрузка экспортируемого профиля/небольшой shared library; выбор после проверки зависимостей.

Не импортировать всю shell config/services в файловый менеджер. Не создавать второй независимый «центр тем». Вне HICS приложение использует системную тему и комплект defaults; отсутствие wallpaper analyser не мешает запуску. Font assets и лицензии включаются только после проверки права распространения.

## 17. Визуальная приёмка

Нужны реальные snapshots следующих экранов: Home, плотный список, сетка с длинными именами, split local/remote, колонки, галерея, поиск с фильтрами, batch rename, конфликт, jobs, permissions, credentials, settings. Для каждого — light/dark/high contrast, narrow, 200% text и reduced motion.

Motion QA записывает input, модель и rendered frames отдельно: проверяется interrupt/reverse, быстрые повторные клики, смена темы в transition, скрытие окна, уход preview и перенос между экранами. Idle trace должен подтверждать остановку frame requests.

Нужен отдельный review кликабельных областей, в том числе press во время закрытия popup и изменения split. Скриншот не доказывает правильность ввода, screen reader и плавность. В этом исследовании такие проверки не выполнены и не объявляются выполненными.


## 18. Уточнения углублённого прохода

Повторное чтение выявило дополнительные механизмы и границы:

- ConnectedRect задаёт outer radius 28 для первого/последнего края группы и inner radius 4 между строками; при фильтрации first/last должны обновляться по видимому набору.
- SettingsCard анимирует фактическую animatedHeight, передаёт состояние PageBase и отделяет тело с enabled=false при collapse. PageBase учитывает вложенные раскрытия, чтобы не компенсировать их дважды.
- SelectRow использует переход в одну колонку при ширине <440×Tokens.scale. Это локальная адаптивная реализация, а не доказательство готовности всех экранов.
- ButtonBase разделяет checked/internalChecked, press-radius и disabled colours. Async settings требуют отдельной модели confirmed/pending вместо слепого optimistic toggle.
- Menu — overlay MouseArea с собственным clamp/scroll и enabled=expanded; SettingsContextMenu — другой PopupWindow с grabFocus и entrance scale. Визуальное сходство не означает одинаковый lifecycle.
- Elevation отключает именно RectangularShadow, оставляя контейнер интерактивным. Перенос visible на весь контейнер ломал бы команды.
- TextFieldBase анимирует x каретки и имеет собственные blink timers. Для точного rename/path input обязательна проверка визуального соответствия реальной insertion point.
- FadeImage использует retainWhileLoading; для preview разных файлов необходимо отдельно защищать identity, чтобы старое изображение не отображалось под новым именем.
- StyledScrollBar содержит разные пути синхронизации position/nonAnimPosition/contentY; корректность диапазонов требует реального input test, а не копирования формулы без margins.
- StyledFlickable содержит fake-flick rebound workaround; VerticalFadeFlickable включает mask layer. Ни workaround, ни fade не являются обязательными чертами бренда и не переносятся без проверки.
- Существующий FileDialog — ограниченный chooser: его selected place сравнивается по имени последнего сегмента, grid опирается на currentIndex. Это не достаточная модель location identity и множественного выделения для полноценного менеджера.
- NText — legacy wrapper с font.pixelSize, несмотря на имя pointSize. Смешение его контракта со StyledText создаёт риск неверного масштаба.

Каждое наблюдение имеет точку входа в [манифесте исходников](HICS_DESIGN_SOURCE_MANIFEST.json). Это статические наблюдения и риски переноса, не отчёт о воспроизведённых ошибках времени выполнения.
