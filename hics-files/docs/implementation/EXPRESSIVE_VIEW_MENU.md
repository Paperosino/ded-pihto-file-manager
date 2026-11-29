# Переключатель видов: HICS / Material 3 Expressive

Соответствие этому визуальному языку — обязательное условие приёмки, закреплённое
прямым требованием пользователя в AGENTS.md §7. Прохождение функционального теста
не заменяет визуальную проверку. Этот документ описывает конкретное семейство
контролов, а не полное соответствие всей программы Material или всем VIS.

Последующее изменение 29.11: композиция с названием текущего вида, chevron и native
options submenu реализована. Свежие границы визуальной и системной приёмки:
[EXPRESSIVE_FROZEN_2026_11_29.md](EXPRESSIVE_FROZEN_2026_11_29.md).
Ниже сохранено описание прежних этапов; раздел «ещё не реализован» относится
к состоянию до этой интеграции, а не к текущему исходнику.

## Компонент и семантика

`HicsMenuItem.qml` наследует настоящий Qt Quick Controls MenuItem. Сохраняются
native menu lifecycle, arrow-key traversal, Space, Escape и accessible actions.
Пять режимов используют autoExclusive и роль RadioButton с checked-state; независимые
настройки остаются отдельными checkable menu entries. Подписи не скрываются ради
горизонтального ряда из пяти кнопок. Это адаптация **меню HICS**, не выдуманный
официальный «vertical connected button group».

Белый системный indicator удалён. Строка содержит проверенный Material Symbol,
PlainText-подпись и галочку выбранного режима. Checked — tertiaryContainer /
onTertiaryContainer; обычные команды — onSurface и state layer. Это прямо следует
семантической таблице [DESIGN_REQUIREMENTS.md](../../../docs/DESIGN_REQUIREMENTS.md) §4.1 и локальному референсу
`/home/paperos/hyprstack-shell/shell/components/controls/Menu.qml`.

Форма: idle radiusXS, selected radiusMedium, pressed radiusSmall. Геометрия hit target
при morph не меняется. Focus — отдельный inset-контур; внутри selected используется
onTertiaryContainer, иначе primary. Прежний primary на selected fill давал только
1.86:1, поэтому его не оставили. Встроенная палитра: label/check и selected focus
6.61:1, unselected focus 8.39:1. Эти пары добавлены в check-contrast.py; произвольные
экспортированные палитры и high contrast требуют отдельной приёмки.

Минимальная высота строки — token space4XL; длинный текст переносится и увеличивает
строку. Высота View menu ограничена overlay viewport; native ListView сохраняет
clipping, wheel scrolling и автоматическое раскрытие keyboard target. Все пять
режимов имеют собственный toolbar glyph. Остальные меню ещё не переведены целиком
на этот компонент; новый UI должен использовать согласованный общий стиль.

## Шрифт и motion

HICS StyledText использует Tokens.font.body.small, а FontBuilder::size устанавливает
pointSizeF. Поэтому введён **point** token menuTextPointSize=12 с GoogleSansFlex и
opsz; это не перенос значения 12 в pixelSize. Остальные font adapters приложения
не объявляются завершёнными этим изменением.

Hover использует M01. Press radius использует M02: конкретный ButtonBase.qml HICS
задаёт Anim.DefaultEffects, то есть 200 ms и effectsCurve из tokens.hpp. Раньше
Motion.qml ошибочно отдавал M02 FastEffects (150 ms). Это исправлено для общего
паспорта. Формулировка M02 «DefaultEffects/standard» объединяет radius и ripple;
standard curve относится к отдельному ripple StateLayer, которого данный компонент
не добавляет. Общий VIS-173 требует spatial для формы: противоречие с конкретным
M02/HICS-референсом отмечено явно, глобальный PASS VIS-173 не заявляется.

Reduced motion обнуляет профиль и отключает декоративный Behavior. Проба наблюдает
реальный down, промежуточные значения normal radius и конечный pressed radius.
Статический кадр сам по себе не доказывает плавность на пользовательском GPU.

M03 разделён на FastSpatial для scale и FastEffects для opacity: ограниченная
прозрачность не использует spatial overshoot. Ранее оба alias ссылались на spatial.

## Проверяемость и смежные исправления

`HICS_FM_SMOKE_VIEW_MENU` проходит по фактическим MenuItems мышью, повторно открывает
меню, проверяет ровно один checked из пяти, RadioButton accessibility state и glyph
кнопки. Последний переход выполняет Down/Space без forced focus/direct trigger.
Есть controlled 200% font stress; это проверка адаптации компонента, **не** готовая
глобальная пользовательская настройка text scale. Есть отдельный fractional-DPR run.

`preferences-smoke.py` доходит до нижнего пункта мышиным колесом, проверяет реальный
down перед release, ждёт наблюдаемой остановки kinetic scrolling и только затем
нажимает. Physical wheel — NoScrollPhase + angle delta + монотонный timestamp.
Немедленный ScrollEnd в том же стеке отменял timeline Flickable: это была ошибка
фикстуры, а не основание менять продуктовую прокрутку.

Переход Gallery → Tree выявил настоящий lifecycle дефект: accessibility host дерева
получал старый Loader.item другого типа. Он теперь привязан к readyTreeItem.
Переключение из Columns сохраняет activeLocation и identity-bound selection
(REQ-SEL-028), а не переносит снимок дочернего файла в другой, корневой каталог.
Capturing Columns context защищён проверкой готовности и типа компонента.

Историческая VIEWMODES-проба содержала недостижимые переходы и вызовы несуществующих
API (selectedSourcesJson на ColumnsView, shownColumnCount, previewColumnsShown),
и неверный Type-header id. Геометрическая проверка resize handle уже использовала
общие scene coordinates и выявила настоящий устаревший binding позиции handle;
подмена этой проверки более удобными границами недопустима. Её контракт восстановлен
по реальным моделям/visual tree/footer/QuickView; assertions сохранности данных не
заменяются проверкой удобного статуса. Свежие результаты и оставшиеся ограничения
фиксируются в IMPLEMENTATION_STATUS.md, старые PASS не считаются доказательством.

## Повторная оценка 2026-11-29: внешний вид не принят

Прямое повторное требование пользователя: соответствие M3 Expressive обязательно;
нынешний переключатель нуждается в переработке. Свежий OpenGL runtime прошёл
поведенческие проверки (`/var/tmp/dpfm/pane-gpu-pre-responsive/` и вариант `-ru`),
но это не визуальный PASS. Просмотр открытого меню выявил оторванное от кнопки
позиционирование; bare `popup()` является контекстным API, toolbar требует явного
anchor и `open()`. Этот системный фикс принимается отдельно от дизайна.

Контракт следующей композиции (ещё не реализован):

- Одна кнопка: текущий glyph, локализованное имя вида и chevron; при узкой ширине
  glyph+chevron, полное Accessible.name и tooltip. Без двух конкурирующих целей.
- Пять взаимоисключающих подписанных native MenuItem в цельной Expressive группе.
  Длинная настройка одиночного клика не определяет ширину этой группы: дополнительные
  команды доступны через короткий пункт с настоящим native submenu «Параметры вида».
  Сохраняются zoom, hidden и настройка одиночного клика, включая ошибки сохранения.
- Native submenu требует стилизованного delegate и видимой submenu arrow; нынешнее
  безусловное `arrow: null` нельзя переносить на такой пункт. Не имитировать cascade
  независимыми popup, теряющими общие клавиатуру, dismissal и focus semantics.
- Проверить форму крайних углов группы при press, anchor/clamp и origin перехода.
  Не называть вертикальное меню connected button group: это другой M3 компонент.

Нужны отдельные реальные кадры закрытой кнопки, всех активных видов, selected и
unselected hover/focus/pressed; обычное восстановление фокуса после выбора;
ru/en, narrow, крупный текст, fractional DPR, reduced motion и быстрые прерывания.
Хеш PNG доказывает идентичность артефакта, но не его визуальное качество.
Первичные API: https://doc.qt.io/qt-6/qml-qtquick-controls-menu.html ;
M3: https://m3.material.io/components/menus/overview .
