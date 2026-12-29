# REQ-KBD-131 · клавиатура в §8.2.1, §8.2.2, §8.2.5 и порталах

Сверка с 93502b91 по исходным строкам §8.2. Имена проб без пути относятся к
`qa/keyboard`. Журналы kbdN/status и cf409.log лежат в
`/var/tmp/dpfm/integrate-b4a0255c`. qa5 и cf392 взяты из прежней матрицы KBD-131.
Ссылки на код описывают проверяемые условия. Приведённые запуски исторические.
Ни один из них не устанавливает результат на новой общей сборке.

| REQ | Действие | Доказательство и граница |
|---|---|---|
| VIEW-101 | Пройти четыре уровня колонок и вернуться | projections.cpp, kbd11/status, режим 3. Дерево фикстуры отличается от /usr/share/doc. |
| VIEW-102 | Изменить столбцы A, проверить B | view-restore, два запуска и сверка диска, cf392. |
| VIEW-103 | Группировать по типу с сортировкой по размеру | grouping, десять вариантов и независимый порядок, qa5. |
| VIEW-104 | Сверить file.2 перед file.10 | places-extended проверяет также обратный порядок. |
| VIEW-105 | Разрешить равенство размеров вторичным ключом имени | view-more secondary проверяет порядок и снятие ключа. |
| VIEW-106 | Переключить режим и регистр, ввести неверный Glob | view-more glob, regex, filter-combo. В kbd9/status подтверждены popup и сброс. |
| VIEW-107 | Набрать fil и увидеть найденное имя | crates/hics-fm-qt/cpp/application.cpp, HICS_FM_TEST_PREFIX_10K, file2.txt. Нужен журнал 10k. |
| VIEW-108 | Открыть A и B после рестарта | view-restore проверяет режим, масштаб, сортировку, фильтр и столбцы, cf392. |
| VIEW-109 | Перемещаться стрелками в галерее | projections 5 и middle-tab gallery в kbd11 и kbd9. Нет доказательства 500 JPEG этим маршрутом. |
| VIEW-110 | Открыть плоское дерево и проверить пути | view-more branch, отчёт обхода и пути. Глубину и исключения дополнительно проверяет branch_depth_bytes_exclusions_and_cancellation. |
| VIEW-111 | Добавить колонку свойства | annotation-keys для ticket и рейтинга в kbd8. Отдельно требуется «Разрешение» изображения. |
| VIEW-112 | Открыть инспектор 12 файлов | inspection-keys, kbd7, три типа, диапазон 1–12 января, 166 байт. |
| VIEW-113 | Открыть вид до разрешения дорогих ролей | projections проверяет доступность. Для отсутствия массового statx нужен профиль первого кадра. |
| VIEW-114 | Проверить статус выделения трёх файлов | inspection-keys, kbd7, 28 байт и контроль полного набора. |
| NAV-101 | Перейти из хлебных крошек в поле и открыть URI | navigation-keys, path-keys и sftp-address. Последний подтверждён kbd7. |
| NAV-102 | Дублировать, переместить, закрыть соседние вкладки | tabs, qa5. Фоновые вкладки в четырёх видах проверены middle-tab в kbd9. |
| NAV-103 | Переключить панели и пройти обе истории | split, Ctrl+Alt+E и F6/Shift+F6. F3 зависит от пресета Dolphin. |
| NAV-104 | Выбрать Orthodox и скопировать через F5 | layout-keys проверяет соседнюю панель и файлы. |
| NAV-105 | Открыть вкладку и разделить окно, восстановить после SIGKILL | Новая session-keys, запуск ожидается. Дополнительные окна отдельно в scripts/test-window-session.py с подготовленными профилями. Позиция прокрутки этим не доказана. |
| NAV-106 | Переместить файл к предку | routes.sh ancestors, сценарий 22 проверяет Ctrl+X, два Alt+Up, Ctrl+V и исчезновение источника, qa5. |
| NAV-107 | Включить Spatial и открыть три каталога | layout-keys проверяет аргументы и каталоги дочерних окон. |
| NAV-108 | Открыть SFTP из адресной строки и CLI | sftp-address, kbd7, обе фазы exit=0. Другие схемы этим не проверяются. |
| NAV-109 | Проверить результат переноса в каталог предка | Тот же 22 проверяет байты и отсутствие копии в промежуточной папке. Подсказка перетаскивания относится к gui:DROP_PATH. |
| SRC-101 | Свернуть и раскрыть секцию после рестарта | bookmarks.cpp сверяет маску 2 после запуска и 0 после раскрытия. |
| SRC-102 | Закрепить SFTP и открыть без сети | offline-place, kbd8, pin и offline прошли. Удаление дало exit=1 на проверке фокуса. Нужен повтор. |
| SEARCH-111 | Открыть индексированное попадание | search, qa5, child/needle. 1000 переименований отдельно в inode_term_survives_bulk_rename_and_preserves_aliases. |
| SEARCH-112 | Повторить без индекса с предупреждением | search fallback, qa5, и search-extended content с переходом от needsIndex к a.txt. |
| SEARCH-113 | Сохранить Ctrl+S и открыть через Places | search, qa5. Файл .hicsquery отдельно в qa/paste-focus/saved.cpp. |
| SEARCH-114 | Исправить неверный диапазон размера | search-extended range проверяет выделение ошибки 5+5, сохранение двух строк и фильтр 1..9. Это часть грамматики. |
| SEARCH-115 | Получить пустой ответ и объяснение охвата | search-extended empty, смена indexed и предупреждение после Space. |
| META-141 | Ввести и проверить тег | surfaces проверяет имя и отказ. Не доказаны назначение цвета с клавиатуры и паритет xattr с БД. |
| META-142 | Добавить поле и перечитать рейтинг | annotation-keys, kbd8, ticket=7319 и user.xdg.rating=5 на диске после открытия. |
| META-143 | Прочитать типизированные свойства | annotation-keys проверяет представление. Сериализация отдельно в properties_registry и тестах реестра. |
| THM-151 | Показать кэшированную миниатюру | Галерея доступна через projections. Формат PNG и поля проверяются отдельно script:cache-ui. |
| THM-152 | Сохранить рабочий вид при ошибке генератора | Для отказа и лимитов нужен script:thumbnail-isolation. Обычная галерея не доказывает обработку сбоя. |
| THM-153 | Отобразить миниатюры из кэша | Порог 2 мс на 10 000 попаданий относится к script:thumb-cache. |
| THM-154 | Открыть и закрыть панель и модальный просмотр | side-preview и preview-context, kbd10, два размера, текст и фокус. search-extended image проверяет PNG. Новый jpeg ожидает запуска. |
| INT-191 | Выбрать файл, папку, несколько файлов, отменить и подтвердить перезапись | qa/portal/provider.sh --keyboard, cf358, runner-portal01.log, восемь маркеров и пять кадров по fast29-keyboard-portal.md. |
| INT-192 | Открыть документ, получить свойства и независимую копию | qa/portal/flatpak.py --keyboard, cf409.log строки 28–39, read-only fd, Alt+Return, copyTo после отзыва, DONE. Есть предупреждение шины. Не переносить на все получатели FileTransfer. |

## Две новые проверки

session-keys создаёт профиль без подготовленного views.json. Ctrl+T и Ctrl+L
готовят вкладки HOME и left. Ctrl+Alt+E открывает вторую панель, Ctrl+L ведёт
в right. Shift+Tab достигает разделителя, две стрелки вправо устанавливают 60%.
Супервизор внутри bwrap ждёт одновременно READY и точного paneSession на диске,
сохраняет checkpoint.json и посылает SIGKILL только собственному процессу.
Первый --new-window должен вернуть активную вторую вкладку, обе папки и пропорцию.
F6, Shift+F6 и два Ctrl+Tab проверяют работоспособность после восстановления.

Вариант jpeg добавлен по явному аргументу. Прежние пять вариантов search-extended
по умолчанию сохранены. Для JPEG 4000×3000 проверяются красная и зелёная половины
реального кадра в обеих поверхностях, закрытие повтором клавиши и фокус списка.
frame_ms включает доставку клавиши, ожидание и grabWindow до первого совпадения.
Сохранение PNG не входит в интервал. Второе открытие может использовать кэш.
Это время наблюдения в Qt offscreen. По нему нельзя судить о физическом дисплее,
непрерывности кадров, отсутствии внешних процессов или порогах PERF.

## Передача в очередь QA

Из hics-files под штатной блокировкой QA. Нужны дисковый TMPDIR, отдельный OUT,
g++, pkg-config, Qt6Quick/Qt6Test, bubblewrap, user namespaces, Python с Pillow,
соседний hics-fm-preview. Для повторов порталов нужны Flatpak, GIO, D-Bus,
python-dbus, PyGObject, xdg-document-portal и зависимости qa/portal.

```bash
APP="$CARGO_TARGET_DIR/debug/hics-fm-app"
OUT=$(mktemp -d "$TMPDIR/kbd-scope.XXXXXXXX")
bash qa/keyboard/session-keys.sh "$APP" "$OUT/session"
bash qa/keyboard/search-extended.sh "$APP" "$OUT/photo" jpeg
bash qa/keyboard/offline-place.sh "$APP" "$OUT/offline"
bash qa/portal/provider.sh "$APP" "$OUT/chooser" --keyboard
python3 -B qa/portal/flatpak.py "$APP" "$OUT/docs" --keyboard
```

Требуются rc=0 и точные строки
`PASS keyboard session-keys SIGKILL --new-window tabs=2 active=1 split=left,right divider=60 F6 cycle`,
`PASS extended jpeg`, обе строки JPEG с frame_ms, panel.png и modal.png.
Проверить initial.log, checkpoint.json, restart.log и photo/jpeg/probe.log.
Клавиатурный режим порталов требует явного --keyboard. Обычные стадии его не заменяют.

Локально выполнены план acceptance.py --plan --requirements REQ-KBD-131,
bash -n обоих скриптов, compile в памяти четырёх блоков Python, отказ session-keys
без аргументов с кодом 2, git diff --check и синтаксические проверки ниже.
Приложение, порталы и нагрузка не запускались. Карта, реестр и статусы сохранены.

```bash
g++ -std=c++20 -Wall -Wextra -Werror -fPIC -fsyntax-only qa/keyboard/session-keys.cpp $(pkg-config --cflags Qt6Quick Qt6Test)
g++ -std=c++17 -Wall -Wextra -Werror -fPIC -fsyntax-only qa/keyboard/search-extended.cpp $(pkg-config --cflags Qt6Quick Qt6Test)
```
