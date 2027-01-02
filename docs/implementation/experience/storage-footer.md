# F05 · «Сеть и диски» внизу

Коммит 185634f158ea1984524151e9cd4104d7e506d489.
Сборка dev `2b76b48a7abcf5895a9f83bd2c1db4621b2ce8cb7e134fb43ff35e281b02964d`
из изолированного снимка HEAD `bed5389b` и только дельты этого коммита.
Сравнены 4779 файлов с кандидатом (кроме `target`, `out`, `run` и
сгенерированного `.qmlls.ini`), различий нет. Rust 1.99.0, Qt 6.12.1,
offscreen software, приватная шина D-Bus с имитатором UDisks2.

## Изменение

`storageButton` перенесён после `placesList` в нижнюю часть `ColumnLayout`.
Список остаётся `Layout.fillHeight`, поэтому уменьшает высоту и
прокручивается, а вход и статический разделитель `storageFooterDivider`
остаются вне прокрутки. Тома F01 и снимок F02 не менялись.

Tab из списка теперь явно ведёт к кнопке, Shift+Tab от кнопки возвращает
в список, Shift+Tab из списка — в поиск. Раньше Tab уходил в кнопки
виртуализированных строк, а до переноса кнопка была предыдущим соседом
списка. Home/End дополнительно вызывают `positionViewAtIndex(..., Contain)`,
поэтому низкая панель показывает последнюю строку, а не только меняет
`currentIndex`.

**Motion.** Нового визуального перехода нет: кнопка неподвижна,
разделитель статичен. Публичный канал HICS Motion для этого сценария не
требуется; reduced motion на результат не влияет.

## Запуск

Из `hics-files`; каждый OUT — новый каталог на диске.

~~~sh
bash qa/experience/storage-footer.sh APP OUT/en0 en_US.UTF-8 0
bash qa/experience/storage-footer.sh APP OUT/en100 en_US.UTF-8 100
bash qa/experience/storage-footer.sh APP OUT/ru0 ru_RU.UTF-8 0
bash qa/experience/storage-footer.sh APP OUT/ru100 ru_RU.UTF-8 100
~~~

Проба запускает настоящий `hics-fm-app`, создаёт реальные 0 или 100
закладок и каталоги, проверяет постоянный элемент в окне 1100×760,
1024×600 и выдвижной панели 640×480. Она сравнивает прямоугольники
списка, разделителя и кнопки, наличие родителя, границы окна и панели,
неизменность Y после прокрутки, полную видимость последней строки и
последней закладки, доступное имя и роль, клавиатурный маршрут и
открытие диалога. Кадры и `preview.log` лежат в OUT.

| Закладок | Локаль | Всего строк | Список 1100×760 | 1024×600 | 640×480 | Кнопка |
|---:|---|---:|---:|---:|---:|---:|
| 0 | en | 18 | 412 | 200 | 299 | 44 |
| 100 | en | 119 | 412 | 200 | 299 | 44 |
| 0 | ru | 18 | 358 | 198 | 299 | 44 |
| 100 | ru | 119 | 358 | 198 | 299 | 44 |

Высоты в пикселях по результатам `M`-строк журнала; кнопка во всех
режимах 44 px. Во всех четырёх сериях после `End` последняя строка
целиком внутри viewport, при 100 закладках полностью видна и последняя
закладка `test100`. Кнопка не является потомком списка, не пересекает
разделитель и последнюю строку, не выходит за панель и окно, её Y не
меняется после прокрутки.

Клавиатурный маршрут во всех трёх размерах: F6 (в узком режиме F9) →
список, Tab → кнопка, Shift+Tab → список, Shift+Tab → поиск, Tab →
список, Tab → кнопка, Space → диалог. В широком окне отдельно выполнен
настоящий щелчок мышью по кнопке. Диалог получает `opened` и `visible`,
закрывается Escape, фокус возвращается в область файлов. Доступное имя
совпадает с локализованным текстом «Сеть и диски» / «Network and drives»,
роль — `Button`. В узком режиме активация закрывает выдвижную панель и
открывает тот же диалог.

Просмотрены кадры: `wide-100-start.png`, `wide-end.png`, `wide-focus.png`,
`low-end.png`, `narrow-100-en_US.UTF-8.png`, `narrow-end.png`,
`wide-dialog.png`, `narrow-dialog.png` (en, 100); `wide-end.png` и
`wide-dialog.png` (ru, 100); `wide-0-start.png` (en, 0);
`narrow-0-ru_RU.UTF-8.png` (ru, 0). На них кнопка остаётся внизу после
прокрутки, фокусное кольцо видно, последняя строка и последняя закладка
не перекрыты, диалог открывается поверх окна. В кадре ru-диалога виден
этап ожидания системы; полное перечисление томов проверяет F01, здесь
подтверждается открытие.

## Регрессии

~~~sh
bash qa/experience/volumes.sh APP OUT/f01-ru ru_RU.UTF-8
bash qa/experience/volumes.sh APP OUT/f01-en en_US.UTF-8
bash qa/experience/volumes.sh APP OUT/f02-ru ru_RU.UTF-8 sections
bash qa/experience/volumes.sh APP OUT/f02-en en_US.UTF-8 sections
bash qa/keyboard/storage-auth.sh APP OUT/kbd-storage-auth
bash qa/keyboard/offline-place.sh APP OUT/kbd-offline-place
bash qa/keyboard/davs-keyboard-auth.sh APP OUT/kbd-davs-auth
bash qa/keyboard/retry-network.sh APP OUT/kbd-retry download
python3 -B qa/keyboard/storage-devices.py APP OUT/kbd-storage-devices
~~~

F01: PASS devices dialog startup twins external detach reattach narrow home
в обеих локалях. F02: PASS sections 10 cycles в обеих локалях. Клавиатурные
пробы: storage-auth (5 маркеров), offline-place (pin/offline/remove), DAVS
keyboard, retry-network download, storage-devices — PASS. В четырёх
клавиатурных пробах переход к нижней кнопке изменён с Shift+Tab на Tab
под текущий видимый порядок; остальные условия не менялись.

Статические проверки: `git diff --check`, `check-translations` (2 каталога,
4006 сообщений), `check-motion`, `check-contrast`, `check-symbols`,
`check-test-suite --early` (0 голых утверждений),
`docs/implementation/experience/check.py` — PASS. Вывод
`check-qml-order.py` совпал с HEAD; прежние глобальные инверсии не
расширены. Хук `pre-commit` прошёл; общий полный CI и весь workspace в
этот прогон не входили.

## Границы

Проверка выполнена в offscreen software без физического Wayland, GPU и
экранного диктора. RTL, крупный текст, псевдолокаль и смена темы
отдельно не запускались; перенос вертикальный и использует существующие
роли Theme. Повторная приёмка перечисления томов не выполнялась.
