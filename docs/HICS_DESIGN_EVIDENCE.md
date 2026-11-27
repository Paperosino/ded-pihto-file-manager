# Доказательная база дизайн-спецификации

Версия 0.2 · 27.11.2026. [Навигация](README.md) · [Требования](DESIGN_REQUIREMENTS.md) · [Приёмка](DESIGN_ACCEPTANCE.md).

## Статус доказательств

`E` — прочитанный исходник HICS: подтверждает определение/алгоритм, но не безошибочность поведения работающего интерфейса. `W` — первичный внешний документ. `D` — проектное решение для «Дед Пихто File Manager», которое ещё должно пройти проверку. Числа проектной геометрии не выдаются за измерения HICS. В требованиях E/W обозначают основание, а выбор конкретного поведения остаётся проектным, если не указан иной статус.

Срез commit: `b04210662ebb1820350c46a51507f93bfcda9f08`. Рабочее дерево HICS перед исследованием чистое. SHA-256 прочитанных файлов и точки входа находятся в [машиночитаемом манифесте](HICS_DESIGN_SOURCE_MANIFEST.json). Line указывает вход в нужное определение, а не весь объём доказательства. URL ведёт к этому commit; наличие его на публичном remote отдельно не проверялось. Авторитетен локальный срез и хеш.

## Локальные основания

| ID | Файл и строка | Подтверждаемый механизм |
|---|---|---|
| E01 | [shell/plugin/src/Hyprstack/Config/tokens.hpp:30](https://github.com/Paperosino/horse-in-coat-shell/blob/b04210662ebb1820350c46a51507f93bfcda9f08/shell/plugin/src/Hyprstack/Config/tokens.hpp#L30) | Базовые размеры и motion-кривые |
| E02 | [shell/plugin/src/Hyprstack/Config/appearanceconfig.hpp:184](https://github.com/Paperosino/horse-in-coat-shell/blob/b04210662ebb1820350c46a51507f93bfcda9f08/shell/plugin/src/Hyprstack/Config/appearanceconfig.hpp#L184) | Типографика, профиль доступности и прозрачности |
| E03 | [shell/services/Colours.qml:22](https://github.com/Paperosino/horse-in-coat-shell/blob/b04210662ebb1820350c46a51507f93bfcda9f08/shell/services/Colours.qml#L22) | Палитра, high contrast и слои |
| E04 | [shell/components/StyledText.qml:14](https://github.com/Paperosino/horse-in-coat-shell/blob/b04210662ebb1820350c46a51507f93bfcda9f08/shell/components/StyledText.qml#L14) | Текст и рендеринг |
| E05 | [shell/components/MaterialIcon.qml:8](https://github.com/Paperosino/horse-in-coat-shell/blob/b04210662ebb1820350c46a51507f93bfcda9f08/shell/components/MaterialIcon.qml#L8) | Рендеринг глифов |
| E06 | [shell/components/StateLayer.qml:17](https://github.com/Paperosino/horse-in-coat-shell/blob/b04210662ebb1820350c46a51507f93bfcda9f08/shell/components/StateLayer.qml#L17) | Hover, ripple, focus и keyboard hooks |
| E07 | [shell/components/controls/ButtonBase.qml:47](https://github.com/Paperosino/horse-in-coat-shell/blob/b04210662ebb1820350c46a51507f93bfcda9f08/shell/components/controls/ButtonBase.qml#L47) | Морфология кнопок и disabled colours |
| E08 | [shell/components/controls/IconButton.qml:31](https://github.com/Paperosino/horse-in-coat-shell/blob/b04210662ebb1820350c46a51507f93bfcda9f08/shell/components/controls/IconButton.qml#L31) | Геометрия и семантика icon button |
| E09 | [shell/components/controls/IconTextButton.qml:79](https://github.com/Paperosino/horse-in-coat-shell/blob/b04210662ebb1820350c46a51507f93bfcda9f08/shell/components/controls/IconTextButton.qml#L79) | Кнопка с текстом и иконкой |
| E10 | [shell/components/controls/StyledTextField.qml:25](https://github.com/Paperosino/horse-in-coat-shell/blob/b04210662ebb1820350c46a51507f93bfcda9f08/shell/components/controls/StyledTextField.qml#L25) | Outlined/filled, validation и supporting text |
| E11 | [shell/components/controls/TextFieldBase.qml:15](https://github.com/Paperosino/horse-in-coat-shell/blob/b04210662ebb1820350c46a51507f93bfcda9f08/shell/components/controls/TextFieldBase.qml#L15) | Выделение текста и анимированная каретка |
| E12 | [shell/components/controls/SearchBar.qml:28](https://github.com/Paperosino/horse-in-coat-shell/blob/b04210662ebb1820350c46a51507f93bfcda9f08/shell/components/controls/SearchBar.qml#L28) | Поиск и clear button |
| E13 | [shell/components/controls/SplitButton.qml:39](https://github.com/Paperosino/horse-in-coat-shell/blob/b04210662ebb1820350c46a51507f93bfcda9f08/shell/components/controls/SplitButton.qml#L39) | Раздельные кнопки и соединённые края |
| E14 | [shell/components/controls/Menu.qml:47](https://github.com/Paperosino/horse-in-coat-shell/blob/b04210662ebb1820350c46a51507f93bfcda9f08/shell/components/controls/Menu.qml#L47) | Overlay, clamp, scroll и active item |
| E15 | [shell/components/effects/Elevation.qml:24](https://github.com/Paperosino/horse-in-coat-shell/blob/b04210662ebb1820350c46a51507f93bfcda9f08/shell/components/effects/Elevation.qml#L24) | Тень отдельно от интерактивного контейнера |
| E16 | [shell/modules/nexus/common/ConnectedRect.qml:13](https://github.com/Paperosino/horse-in-coat-shell/blob/b04210662ebb1820350c46a51507f93bfcda9f08/shell/modules/nexus/common/ConnectedRect.qml#L13) | Радиусы объединённых строк |
| E17 | [shell/modules/nexus/common/SettingsCard.qml:148](https://github.com/Paperosino/horse-in-coat-shell/blob/b04210662ebb1820350c46a51507f93bfcda9f08/shell/modules/nexus/common/SettingsCard.qml#L148) | Раскрытие карточки и уведомление layout |
| E18 | [shell/modules/nexus/common/PageBase.qml:38](https://github.com/Paperosino/horse-in-coat-shell/blob/b04210662ebb1820350c46a51507f93bfcda9f08/shell/modules/nexus/common/PageBase.qml#L38) | Прокрутка и переизмерение содержимого |
| E19 | [shell/modules/nexus/common/SelectRow.qml:32](https://github.com/Paperosino/horse-in-coat-shell/blob/b04210662ebb1820350c46a51507f93bfcda9f08/shell/modules/nexus/common/SelectRow.qml#L32) | Адаптивная строка настройки |
| E20 | [shell/modules/nexus/common/InfoRow.qml:76](https://github.com/Paperosino/horse-in-coat-shell/blob/b04210662ebb1820350c46a51507f93bfcda9f08/shell/modules/nexus/common/InfoRow.qml#L76) | Длинные значения и подписи |
| E21 | [shell/modules/nexus/common/FeatureError.qml:13](https://github.com/Paperosino/horse-in-coat-shell/blob/b04210662ebb1820350c46a51507f93bfcda9f08/shell/modules/nexus/common/FeatureError.qml#L13) | Ошибка с сохранением текста при закрытии |
| E22 | [shell/modules/nexus/common/DialogRowButton.qml:33](https://github.com/Paperosino/horse-in-coat-shell/blob/b04210662ebb1820350c46a51507f93bfcda9f08/shell/modules/nexus/common/DialogRowButton.qml#L33) | Морфинг кнопки в диалог |
| E23 | [shell/modules/nexus/common/BlobPopup.qml:30](https://github.com/Paperosino/horse-in-coat-shell/blob/b04210662ebb1820350c46a51507f93bfcda9f08/shell/modules/nexus/common/BlobPopup.qml#L30) | Связанный popup |
| E24 | [shell/plugin/src/Hyprstack/Blobs/shaders/blob.frag:45](https://github.com/Paperosino/horse-in-coat-shell/blob/b04210662ebb1820350c46a51507f93bfcda9f08/shell/plugin/src/Hyprstack/Blobs/shaders/blob.frag#L45) | SDF объединение и ограничения геометрии |
| E25 | [shell/plugin/src/Hyprstack/Blobs/blobrect.cpp:48](https://github.com/Paperosino/horse-in-coat-shell/blob/b04210662ebb1820350c46a51507f93bfcda9f08/shell/plugin/src/Hyprstack/Blobs/blobrect.cpp#L48) | Физика деформации |
| E26 | [shell/components/MotionSpring.qml:11](https://github.com/Paperosino/horse-in-coat-shell/blob/b04210662ebb1820350c46a51507f93bfcda9f08/shell/components/MotionSpring.qml#L11) | Пружина и остановка |
| E27 | [shell/components/Anim.qml:25](https://github.com/Paperosino/horse-in-coat-shell/blob/b04210662ebb1820350c46a51507f93bfcda9f08/shell/components/Anim.qml#L25) | Motion dispatch и reduced motion |
| E28 | [shell/components/AnchorAnim.qml:21](https://github.com/Paperosino/horse-in-coat-shell/blob/b04210662ebb1820350c46a51507f93bfcda9f08/shell/components/AnchorAnim.qml#L21) | Anchor transition без локального reduced-motion guard |
| E29 | [shell/components/controls/StyledScrollBar.qml:48](https://github.com/Paperosino/horse-in-coat-shell/blob/b04210662ebb1820350c46a51507f93bfcda9f08/shell/components/controls/StyledScrollBar.qml#L48) | Полоса прокрутки и нормализация позиции |
| E30 | [shell/components/containers/VerticalFadeFlickable.qml:27](https://github.com/Paperosino/horse-in-coat-shell/blob/b04210662ebb1820350c46a51507f93bfcda9f08/shell/components/containers/VerticalFadeFlickable.qml#L27) | Затухание края через mask layer |
| E31 | [shell/components/containers/StyledFlickable.qml:7](https://github.com/Paperosino/horse-in-coat-shell/blob/b04210662ebb1820350c46a51507f93bfcda9f08/shell/components/containers/StyledFlickable.qml#L7) | Rebound workaround |
| E32 | [shell/components/images/FadeImage.qml:30](https://github.com/Paperosino/horse-in-coat-shell/blob/b04210662ebb1820350c46a51507f93bfcda9f08/shell/components/images/FadeImage.qml#L30) | Lifecycle картинки при смене source |
| E33 | [shell/components/images/CachingImage.qml:14](https://github.com/Paperosino/horse-in-coat-shell/blob/b04210662ebb1820350c46a51507f93bfcda9f08/shell/components/images/CachingImage.qml#L14) | Размер decode с учётом DPR |
| E34 | [shell/components/filedialog/FileDialog.qml:32](https://github.com/Paperosino/horse-in-coat-shell/blob/b04210662ebb1820350c46a51507f93bfcda9f08/shell/components/filedialog/FileDialog.qml#L32) | Существующий chooser, не полноценный файловый менеджер |
| E35 | [shell/components/filedialog/Sidebar.qml:46](https://github.com/Paperosino/horse-in-coat-shell/blob/b04210662ebb1820350c46a51507f93bfcda9f08/shell/components/filedialog/Sidebar.qml#L46) | Существующая навигация chooser |
| E36 | [shell/components/filedialog/FolderContents.qml:21](https://github.com/Paperosino/horse-in-coat-shell/blob/b04210662ebb1820350c46a51507f93bfcda9f08/shell/components/filedialog/FolderContents.qml#L21) | Grid chooser и current item |
| E37 | [shell/components/containers/StyledWindow.qml:7](https://github.com/Paperosino/horse-in-coat-shell/blob/b04210662ebb1820350c46a51507f93bfcda9f08/shell/components/containers/StyledWindow.qml#L7) | Layer-shell wrapper и scope экрана |
| E38 | [shell/plugin/src/Hyprstack/Config/tokensattached.cpp:37](https://github.com/Paperosino/horse-in-coat-shell/blob/b04210662ebb1820350c46a51507f93bfcda9f08/shell/plugin/src/Hyprstack/Config/tokensattached.cpp#L37) | Наследование экранного профиля |
| E39 | [shell/services/FontRendering.qml:16](https://github.com/Paperosino/horse-in-coat-shell/blob/b04210662ebb1820350c46a51507f93bfcda9f08/shell/services/FontRendering.qml#L16) | Пользовательская политика текста |
| E40 | [shell/Widgets/NText.qml:5](https://github.com/Paperosino/horse-in-coat-shell/blob/b04210662ebb1820350c46a51507f93bfcda9f08/shell/Widgets/NText.qml#L5) | Старые wrappers с иным контрактом размера |
| E41 | [shell/modules/dock/DockContent.qml:38](https://github.com/Paperosino/horse-in-coat-shell/blob/b04210662ebb1820350c46a51507f93bfcda9f08/shell/modules/dock/DockContent.qml#L38) | Док: geometry/input и motion gates |
| E42 | [shell/components/SettingsContextMenu.qml:15](https://github.com/Paperosino/horse-in-coat-shell/blob/b04210662ebb1820350c46a51507f93bfcda9f08/shell/components/SettingsContextMenu.qml#L15) | Другой тип popup и entrance |
| E43 | [tests/integration_settings_design.py:14](https://github.com/Paperosino/horse-in-coat-shell/blob/b04210662ebb1820350c46a51507f93bfcda9f08/tests/integration_settings_design.py#L14) | Существующий дизайн-тест; в этом исследовании не запускался |
| E44 | [tests/integration_window_tokens.py:6](https://github.com/Paperosino/horse-in-coat-shell/blob/b04210662ebb1820350c46a51507f93bfcda9f08/tests/integration_window_tokens.py#L6) | Существующий screen scope тест; не запускался |
| E45 | [shell/plugin/src/Hyprstack/Config/anim.cpp:65](https://github.com/Paperosino/horse-in-coat-shell/blob/b04210662ebb1820350c46a51507f93bfcda9f08/shell/plugin/src/Hyprstack/Config/anim.cpp#L65) | Построение BezierSpline |

## Внешние основания

| ID | Источник | Что из него используется |
|---|---|---|
| W01 | [WCAG 2.2](https://www.w3.org/TR/WCAG22/) | Проверяемые ориентиры контраста, управления и доступности |
| W02 | [WCAG2ICT](https://www.w3.org/TR/wcag2ict-22/) | Метод переноса ориентиров на desktop software, не сертификат соответствия |
| W03 | [Non-text contrast](https://www.w3.org/WAI/WCAG22/Understanding/non-text-contrast.html) | Различимость значимых контуров и состояний |
| W04 | [Focus not obscured](https://www.w3.org/WAI/WCAG22/Understanding/focus-not-obscured-minimum.html) | Видимость фокуса; продукт выбирает более строгую полную видимость по возможности |
| W05 | [Target size](https://www.w3.org/WAI/WCAG22/Understanding/target-size-minimum.html) | Отличие минимального размера цели от удобного desktop профиля |
| W06 | [Dragging movements](https://www.w3.org/WAI/WCAG22/Understanding/dragging-movements.html) | Альтернатива drag одним указателем отдельно от keyboard accessibility |
| W07 | [Animation from interactions](https://www.w3.org/WAI/WCAG22/Understanding/animation-from-interactions.html) | Отключаемость необязательного движения |
| W08 | [Qt High DPI](https://doc.qt.io/qt-6/highdpi.html) | Разделение logical geometry и device pixels |
| W09 | [Qt Quick performance](https://doc.qt.io/qt-6/qtquick-performance.html) | Профилирование, async и ограничение работы на UI |
| W10 | [Qt Popup](https://doc.qt.io/qt-6/qml-qtquick-controls-popup.html) | Close policy, focus и различие видов popup |
| W11 | [Qt GridView](https://doc.qt.io/qt-6/qml-qtquick-gridview.html) | Current item и lifecycle представления, не готовая модель файлового selection |
| W12 | [Qt Image](https://doc.qt.io/qt-6/qml-qtquick-image.html) | Source size, status и retainWhileLoading |
| W13 | [Qt TextInput](https://doc.qt.io/qt-6/qml-qtquick-textinput.html) | Caret, selection, input method и font contracts |

Веб-документация Qt живая и может относиться к версии выше минимальной 6.9. Проверка `since` и доступности каждого API обязательна. Размеры WCAG в CSS px не приравниваются автоматически к физическим пикселям монитора; продукт задаёт собственные размеры в Qt logical units и отдельно проверяет физическую удобность.

## Границы текущего прохода

Реальные экраны/видеозаписи HICS и нового приложения в этом проходе не снимались. Существование integration tests не означает их успешный прогон. Нет результатов аппаратного профилирования, замеров контраста всех палитр или пользовательского usability study. Все такие проверки перечислены в acceptance-документе с исходным статусом NOT RUN.

Не проводились глобальные исправления HICS, перенос компонентов или установка библиотек. Задача этого прохода — конкретные требования, доказательные основания и протокол будущей проверки, достаточные для сопоставления с большим техническим заданием.
