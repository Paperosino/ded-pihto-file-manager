# F06 · Каскад меню не накрывает команды

Коммит `44c1789907b8bbfbebb0698e41230dfaa0a2ca60`.
Сборка dev `c92afbbdb934ec8a9c31c6eb502f6b59cdf3bb0835c5b0fd497db23ab81ca408`
из изолированного снимка с базой HEAD `6ac7d7ecb441455951115fbc9db7b7c937735119`.
Одиннадцать изменённых F06 файлов в снимке совпадают с коммитом; несвязанные
рабочие правки `application.cpp` и `CopyDialog.qml` в снимке равны HEAD и в сборку
не вошли. Rust 1.99.0, Qt 6.12.1. Основная матрица — offscreen software; отдельные
прогоны — Wayland QPA на headless `labwc 0.20.3` / wlroots 0.20.3. Физический
дисплей, GPU и физическая мышь не использовались.

## Изменение

`HicsMenu` после открытия вложенного меню оценивает свободное место слева и справа
от плиты родителя. Если подменю не помещается ни с одной стороны, оно становится
страницей: `cascade=false`, родитель остаётся открытым, но его окно скрывается
(`opacity=0`, `contentItem.visible=false`), а страница центрируется по родителю.
`enabled` родителя больше не присваивается, поэтому binding-и вида
`enabled: hicsPreferences.ready && !hicsPreferences.busy` не разрываются.

Страница получает явную строку «Назад» / "Back": роль и имя наследуются от
`MenuOption`, активация работает с клавиатуры (`Return`/Space) и мышью. После Back
родитель снова виден, открыт и получает фокус на исходном пункте. `Escape` и `Left`
закрывают один уровень; `Left` обрабатывается только в page-режиме, чтобы не
подменять штатное поведение каскада. Для собственных подменю страницы
`armChildCascades()` сохраняет их каскадными, поэтому вложенный путь из трёх
уровней не закрывает страницу. В каскаде действует защита диагонального коридора:
hover соседних пунктов временно выключается и возвращается после ухода указателя
из коридора/страницы. Возврат hover после Back ждёт фактического движения
указателя, пока фокус и текущий пункт остаются на источнике.

## Запуск

Из `hics-files`; OUT — новый каталог на диске. Девятый аргумент — `offscreen`
или `wayland`; для Wayland путь к композитору задаётся `HICS_F06_LABWC`.

~~~sh
bash qa/experience/menu-cascade.sh APP OUT/en1100 en_US.UTF-8 100 1100 760 0 1
bash qa/experience/menu-cascade.sh APP OUT/en640 en_US.UTF-8 100 640 480 0 1
bash qa/experience/menu-cascade.sh APP OUT/ru640 ru_RU.UTF-8 100 640 480 0 1
bash qa/experience/menu-cascade.sh APP OUT/ru125 ru_RU.UTF-8 125 640 480 1 0
bash qa/experience/menu-cascade.sh APP OUT/ru150 ru_RU.UTF-8 150 640 480 1 0
bash qa/experience/menu-cascade.sh APP OUT/en150 en_US.UTF-8 150 640 480 1 0
bash qa/experience/menu-cascade.sh APP OUT/qps150 qps-ploc 150 640 480 1 0

HICS_F06_LABWC=/var/tmp/dpfm/dsh-eng/labwc-build/labwc \
  bash qa/experience/menu-cascade.sh APP OUT/wl-en100 en_US.UTF-8 100 640 480 0 1 wayland
HICS_F06_LABWC=/var/tmp/dpfm/dsh-eng/labwc-build/labwc \
  bash qa/experience/menu-cascade.sh APP OUT/wl-ru150 ru_RU.UTF-8 150 640 480 1 0 wayland
~~~

`qps-ploc` подключает `i18n/hics-files_qps-ploc.qm` через
`HICS_FM_PSEUDOLOCALE` и проверяет длинные строки; ожидаемая строка Back берётся из
каталога. `TEST_UI_SCALE` проверяет фактическое значение `hicsPreferences.uiScale`,
а не только запись в профиле.

## Матрица

| Прогон | Окно | Режим | Результат |
|---|---:|---|---|
| en 100%, 1100×760, диагональ | 1100×760 | каскад | PASS |
| en 100%, 640×480, диагональ | 640×480 | каскад | PASS |
| ru 100%, 640×480, диагональ | 640×480 | каскад | PASS |
| ru 125%, 640×480 | 640×480 | страница | PASS |
| ru 150%, 640×480 | 640×480 | страница | PASS |
| en 150%, 640×480 | 640×480 | страница | PASS |
| qps-ploc 150%, 640×480 | 640×480 | страница | PASS |
| Wayland en 100%, 640×480, диагональ | 640×480 | каскад | PASS |
| Wayland ru 150%, 640×480 | 640×480 | страница | PASS |

Проба открывает контекстное меню фона правой кнопкой в четырёх углах файловой
области и центре, затем открывает «Paste as» мышью. Для каждого места она
независимо вычисляет режим из свободного места и требует совпадения с фактическим;
проверяет непустые, не пересекающиеся области команд, нахождение внутри окна,
открытость родителя в каскаде и его скрытость в странице, центр страницы, строку
Back с ожидаемой локализацией, фокус, Escape на всех пяти местах, Back с Return и
мышью, Left на свежем меню, возврат hover после движения указателя и диагональный
коридор с переключением на соседний пункт. QML-предупреждения считаются отказом.

## Регрессии

~~~sh
bash qa/keyboard/menu-options.sh APP OUT/menu-options
bash run/menu-options-150.sh APP OUT/menu-options-150
bash qa/keyboard/preview.sh APP OUT/menu-motion menu-motion
bash qa/file-actions/run.sh APP OUT/file-actions enable disable verify
bash qa/keyboard/preview.sh APP OUT/history history
bash qa/keyboard/preview.sh APP OUT/dialog-motion dialog-motion
~~~

Все прошли на финальной сборке. `menu-options` проверяет четыре вложенных пути,
включая настройки и UI scale; его вариант с `ui_scale = 150` открывает путь
`View options → Accessibility → Color scheme` в page-режиме и завершает его.
`dialog-motion` и `history` подтверждают, что при 100% существующие индексы команд
и фокус не сдвинуты.

## Статические проверки

`git diff --check`; `delegate_budget.py`; `check-motion` (69 QML-файлов);
`check-symbols`; `check-test-suite --early` (0 голых утверждений);
`docs/implementation/experience/check.py`; `update-translations.sh --check`
(2 каталога, 4012 сообщений); `qmlformat` для изменённых QML-файлов; хук
`pre-commit`. Вывод `check-qml-order.py` совпал с HEAD — новых инверсий порядка
членов нет.

## Границы и риски

Wayland-прогон выполнен на настоящем Wayland QPA, но на приватном headless
композиторе; физический дисплей, GPU-композитинг и AT-SPI не проверялись. Штатный
`scripts/test-wayland.py` по-прежнему не может быть запущен из-за отсутствующих
фикстур в стандартных путях; использован отдельный `labwc` с SHA
`261c7c722aab4ea2f0374934b6d7d3d436883162d317cb6d43eb651200a4852b`.
Back вставляется отдельной строкой после первой команды, а заголовок подменю не
выводится; это UX-долг, не входящий в критерий. Решение page/cascade принимается
при открытии и при изменении размера не пересчитывается; учитывается свободное
место по горизонтали. Вложенные страницы зависят от переключения `cascade` у уже
открытого меню — поведение Qt проверено на 6.12.1, но не документировано и требует
перепроверки при обновлении Qt. RTL, поиск, экранный диктор, reduced motion и
многоуровневые ленивые подменю отдельно не проверялись.

Полный `scripts/presentation_contracts.py` и `scripts/acceptance.py` в приёмку F06
не входили. `presentation_contracts.py` в снимке остаётся красным на
предсуществующем `PropertiesDialog: direct object alias aclButton`; корпус
QML-инвентаря уже отставал по многим типам. Новый делегат Back выполнен через
`Component`, а не через delegate без model-входов, но новые публичные члены
`HicsMenu` не внесены в `tooling/qml-members-v1.json`. Этот статический долг не
относится к пользовательскому сценарию F06 и оставлен следующему проходу.
