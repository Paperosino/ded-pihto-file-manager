# F10 · Ширина боковой панели мышью

Коммит 32cdb2dcaf2c59fc639602a85ce55cfe8cdc7d7e.
Сборка dev `200b24a65acbf0f30eb6de2d2fe1e17bc744cb4059f932114dd69bcf466ff29e`
из изолированного снимка HEAD `5ca0a4b1` и только дельты этого коммита.
Сравнены 2127 файлов входов сборки (crates, qml, i18n, qa, scripts, data,
tooling, motion, Cargo.toml/lock) с кандидатом; различий нет. Rust 1.99.0,
Qt 6.12.1, offscreen software, отдельный профиль с 100 закладками и
100 каталогами. Физическая мышь и Wayland не использовались.

## Изменение

Между `widePlacesSidebar` и `folderView` добавлен `placesDivider`:
доступная граница 44 px с курсором `SplitHCursor`, видимой вертикальной
меткой, ролью `Button`, именем «Resize sidebar» / «Изменить ширину
боковой панели» и описанием. Поддерживаются drag, стрелки влево/вправо
(шаг 16 логических px), Space/Return и двойной щелчок для сброса на 224;
Escape возвращает фокус в файловую область. Ширина записывается после
завершения жеста. При узком окне и скрытой панели маркер не виден.

Ширина хранится в `paneSession.places_width` (`view_store`, отдельный
модуль `sidebar_width.rs`): логические 160–480 px, default 224. QML
применяет `Theme.scaled`, поэтому масштаб интерфейса не делает
сохранённое значение чужим. Диапазон расширен с прежних 160–320 до
160–480: при текущем окне ширина дополнительно ограничивается так, чтобы
оставались 320 px файловой области и 44 px маркера. Предпочтение при
этом не перезаписывается. В узком режиме (`width < 700`) постоянная
панель и маркер скрываются, используется прежняя выдвижная панель;
после возврата ширина восстанавливается.

**Motion.** Нового визуального перехода нет: изменение ширины прямое,
метка статична, её цвет и толщина отражают hover/pressed/focus. Публичный
канал HICS Motion для этого жеста не требуется; reduced motion не влияет.

## Запуск

Из `hics-files`; OUT — новый каталог на диске. Скрипт запускает
приложение дважды на одном профиле: `resize`, затем `restart`.

~~~sh
bash qa/experience/places-width.sh APP OUT/en en_US.UTF-8
bash qa/experience/places-width.sh APP OUT/ru ru_RU.UTF-8
~~~

Проба проверяет настоящий drag и двойной щелчок, курсор, доступное
имя/роль/описание, стрелки и Space, отсутствие файлового drag
(`draggingUris` во время каждого движения), сохранение выбора файла
`folder1` и текущей строки списка Places, ограничение на окне 700 px,
скрытие маркера в 640 px, выдвижную панель, независимость ручек в split и
повторный запуск. Кадры и логи — в OUT.

| Состояние | en | ru |
|---|---:|---:|
| Стартовая ширина | 224 | 224 |
| После drag до предела | 480 | 480 |
| Окно 700 px: видимая ширина / предпочтение | 312 / 480 | 312 / 480 |
| После возврата в 1100 px | 480 | 480 |
| После перезапуска | 480 | 480 |

`paneSession.places_width` в `views.json` равен 480 после жеста и
читается как 480 следующим процессом. На 700 px сохранённое 480 не
меняется, а фактическая ширина ограничена 312 (панель 700 − 320 для
файловой области − 44 маркера − поля). В узком режиме постоянная панель
и маркер скрыты, открывается прежний Drawer; после возврата ширина 480.

Клавиатурный маршрут: F6 из файловой области → список Places, Tab →
маркер, Right×2 (+32), Left (−16), Space → сброс на 224. После drag
двойной щелчок также сбрасывает ширину на 224. Во время drag маркера и
разделителя panes `draggingUris` остаётся пустым.

В split ручка Places и `panelDivider` независимы: drag ручки на −80 даёт
ширину 400 при неизменном проценте панелей; drag `panelDivider` на +60
меняет процент, не меняя ширину 400; возврат ручки на +80 даёт 480 при
сохранённом новом проценте. Выбор `folder1` в первичной панели и текущая
строка Places сохраняются.

При открытии split активной становится вторичная панель: общий футер
выбора скрывается, высота списка Places меняется на 52 px, поэтому
`contentY` ограничивается границей viewport (5258 → 5206 при русской
раскладке). Текущая строка `test99` и выбор `folder1` при этом
сохраняются; ручка ширины и её drag такой сдвиг не вызывают. Это
наблюдение относится к переключению активной панели, не к F10.

Просмотрены кадры en: `resize-initial.png`, `resize-wide.png`,
`resize-focus.png`, `resize-clamped.png`, `resize-narrow.png`,
`resize-split.png`, `resize-split-moved.png`, `restart.png`; ru:
`resize-split.png`, `restart.png`. На них видна вертикальная метка между
Places и файлами, фокусное кольцо, ширина 480/312, прежний Drawer в
узком режиме, две независимые панели в split и восстановленная ширина
после перезапуска.

## Регрессии и проверки

~~~sh
bash qa/experience/storage-footer.sh APP OUT/en0 en_US.UTF-8 0
bash qa/experience/storage-footer.sh APP OUT/en100 en_US.UTF-8 100
bash qa/experience/storage-footer.sh APP OUT/ru0 ru_RU.UTF-8 0
bash qa/experience/storage-footer.sh APP OUT/ru100 ru_RU.UTF-8 100
bash qa/experience/volumes.sh APP OUT/f01-ru ru_RU.UTF-8
bash qa/experience/volumes.sh APP OUT/f01-en en_US.UTF-8
bash qa/experience/volumes.sh APP OUT/f02-ru ru_RU.UTF-8 sections
bash qa/experience/volumes.sh APP OUT/f02-en en_US.UTF-8 sections
bash qa/keyboard/storage-auth.sh APP OUT/kbd-storage-auth
bash qa/keyboard/offline-place.sh APP OUT/kbd-offline-place
bash qa/keyboard/davs-keyboard-auth.sh APP OUT/kbd-davs-auth
bash qa/keyboard/retry-network.sh APP OUT/kbd-retry download
python3 -B qa/keyboard/storage-devices.py APP OUT/kbd-storage-devices
bash qa/keyboard/session-keys.sh APP OUT/kbd-session-keys
~~~

F05 — 4/4 PASS (en/ru × 0/100 закладок). F01 — PASS в обеих локалях;
F02 — PASS sections 10 cycles в обеих локалях. Клавиатурные пробы
storage-auth, offline-place, DAVS, retry-network, storage-devices и
session-keys — PASS. `cargo test -p hics-fm-qt --lib view_store` — 44
теста, включая новый `sidebar_width` round-trip; сборочный набор
`cargo fmt --all -- --check` и тестовая проверка проходят.

Статические проверки: `git diff --check`, `check-translations` (2
каталога, 4010 сообщений), `check-motion`, `check-contrast`,
`check-symbols`, `check-test-suite --early` (0 голых утверждений,
`view_store.rs` 1487 строк — новый код вынесен в
`view_store/sidebar_width.rs`), `docs/implementation/experience/check.py`.
Вывод `check-qml-order.py` совпал с HEAD; новых инверсий нет. Хук
`pre-commit` прошёл; полный CI и весь workspace в этот прогон не входили.

## Границы

Проверка выполнена в offscreen software без физического Wayland, GPU и
экранного диктора. RTL, крупный текст, псевдолокаль и тёмная/светлая
темы отдельно не запускались; геометрия и цвета используют общие
Theme-роли. Полное перечисление томов и сетевых мест не перепроверялось.
