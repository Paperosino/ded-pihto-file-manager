# REQ-TEST-073. Проверки для §13 главы 14

В столбце результата указан наблюдаемый эффект основного сочетания.
Альтернативы сохранены для сверки исходной таблицы. Покрытие каждой
альтернативы отдельно не заявлено.

- window воспроизводит Shortcut из HicsFileManager с заводской привязкой
  и реальным onActivated. Проверяется получатель команды. При несовпадении
  кода и получателя оба указаны через косую черту. Проверка не моделирует
  все условия enabled и выполнение файловой операции.
- region повторяет те же сочетания вне вида и проверяет выбор области.
- view и vim запускают обработчики FileView в Qt Quick на модели с 90
  элементами и текущим индексом 12. Проверяются переданные модели действия,
  аргументы, битовые маски Qt для Shift и Ctrl и состояние визуального режима.
- field проверяет выделение, буфер и историю ввода Qt Quick TextInput.
- route проверяет результаты приложения из all.sh и extended.sh.
  Для №71 выделен script:keyboard-terminal с настоящим PTY и проверкой
  пикселей. Один запуск extended.sh эту строку не подтверждает.
  Число после имени обозначает сценарий внутри пробы. Строка 39 требует
  двух отдельных журналов для обычного вида и Columns. Строки 86 и 87
  проверяют содержимое справки, обе клавиши меню и возврат фокуса.
  Для строк 60, 70 и 103 нужны обе ширины и все фазы side-preview и
  preview-context. Ctrl+4 проверяется вне вида, внутри и в редакторах.
  Ctrl+Alt+O и zi требуют реального текста и возврата фокуса.
  Для строки 126 window подтверждает вызов команды печати листа PDF.
  Печать на устройстве требует отдельной проверки.

Запуск из hics-files под общей блокировкой QA с дисковым TMPDIR и
Qt offscreen software выполняется автоматически из qa/keyboard/all.sh
и qa/keyboard/extended.sh. Отдельная команда для изолированных проверок
`python3 -B qa/keyboard/keymap.py --qt`. Для уже полученных каталогов
`python3 -B qa/keyboard/keymap.py --basic DIR1 --extended DIR2`.
Целостность карты проверяется без GUI через
`python3 -B tests/keyboard/keymap_test.py`.

| № | Действие | Сочетание | Альтернатива | Контекст | Приоритет | Тип | Результат или причина |
|---|---|---|---|---|---|---|---|
| 1 | Открыть | `Enter` | `→` | вид | 2 | view | open:12 |
| 2 | Открыть в новой вкладке | `Ctrl+Enter` | `t` (vim) | вид | 2 | window | openNewTab |
| 3 | Открыть в новом окне | `Ctrl+Shift+Enter` | — | вид | 2 | window | openNewWindow |
| 4 | Открыть в другой панели | `Ctrl+Shift+Enter` | — | вид, split | 2 | route | split/across |
| 5 | Быстрый просмотр | `Space` | — | вид | 2 | view | preview:12 |
| 6 | Переименовать | `F2` | `R` (vim) | вид | 2 | window | view.rename/rename |
| 7 | Пакетное переименование | `Ctrl+Shift+R` | — | вид, ≥2 | 2 | window | batchRename |
| 8 | В корзину | `Delete` | `F8`, `dd` | вид | 2 | view | trash |
| 9 | Удалить безвозвратно | `Shift+Delete` | — | вид | 2 | view | delete |
| 10 | Очистить корзину | `Ctrl+Shift+Delete` | — | корзина | 2 | window | clearTrash |
| 11 | Копировать | `Ctrl+C` | `Ctrl+Insert`, `yy` | вид | 2 | view | copy |
| 12 | Вырезать | `Ctrl+X` | — | вид | 2 | view | cut |
| 13 | Вставить | `Ctrl+V` | `Shift+Insert`, `p` | вид | 2 | view | paste |
| 14 | Вставить как | `Ctrl+Shift+V` | `P` | вид | 2 | route | navigation/modes |
| 15 | Вставить в папку… | `Ctrl+Alt+V` | — | вид | 2 | route | navigation/destination |
| 16 | Выделить всё | `Ctrl+A` | — | вид | 2 | view | all |
| 17 | Инвертировать | `Ctrl+Shift+A` | — | вид | 2 | view | invert |
| 18 | Выделить по шаблону | `Ctrl+Shift+S` | — | вид | 2 | window | pattern |
| 19 | Снять выделение | `Ctrl+Shift+Space` | `Esc` | вид | 2 | view | clear |
| 20 | Выделить до конца | `Shift+End` | — | вид | 2 | view | move:89:33554432 |
| 21 | Выделить до начала | `Shift+Home` | — | вид | 2 | view | move:0:33554432 |
| 22 | Расширить вниз | `Shift+↓` | `V`+`j` | вид | 2 | view | move:13:33554432 |
| 23 | Расширить вверх | `Shift+↑` | `V`+`k` | вид | 2 | view | move:11:33554432 |
| 24 | Расширить страницей | `Shift+PageDown` | — | вид | 2 | view | move:22:33554432 |
| 25 | Toggle выделения | `Ctrl+Space` | — | вид | 2 | view | anchor:12:12:1 |
| 26 | Вниз | `↓` | `j` | вид | 2 | view | move:13:0 |
| 27 | Вверх | `↑` | `k` | вид | 2 | view | move:11:0 |
| 28 | Вправо / войти | `→` | `l` | вид | 2 | route | projections/3 |
| 29 | Влево / выйти | `←` | `h` | вид | 2 | route | projections/3 |
| 30 | В начало | `Home` | `gg` | вид | 2 | view | move:0:0 |
| 31 | В конец | `End` | `G` | вид | 2 | view | move:89:0 |
| 32 | Страница вниз | `PageDown` | — | вид | 2 | view | move:22:0 |
| 33 | Страница вверх | `PageUp` | — | вид | 2 | view | move:2:0 |
| 34 | В начало (без групп) | `Ctrl+Home` | — | вид | 2 | view | move:0:67108864 |
| 35 | В конец (без групп) | `Ctrl+End` | — | вид | 2 | view | move:89:67108864 |
| 36 | К родителю | `Alt+↑` | `Backspace`, `-` | вид | 2 | window | up |
| 37 | Назад | `Alt+←` | кнопка мыши | окно | 1 | window | back |
| 38 | Вперёд | `Alt+→` | кнопка мыши | окно | 1 | window | forward |
| 39 | История (список) | `Alt+↓` | — | окно | 1 | route | history/default |
| 40 | Домашний каталог | `Ctrl+Alt+H` | `~`, `gh` | окно | 1 | window | home |
| 41 | Адресная строка | `Ctrl+L` | `/` | окно | 1 | window | address |
| 42 | Фильтр | `Ctrl+F` | `/` (vim) | окно | 1 | window | filter |
| 43 | Глобальный поиск | `Ctrl+Shift+F` | — | окно | 1 | window | search |
| 44 | Обновить | `F5` | `Ctrl+R` | окно | 1 | window | refresh |
| 45 | Обновить с кэшем | `Ctrl+Shift+R` | — | окно | 1 | route | hard-reload |
| 46 | Новая вкладка | `Ctrl+T` | — | окно | 1 | window | newTab |
| 47 | Закрыть вкладку | `Ctrl+W` | `q` | окно | 1 | window | closeTab |
| 48 | Восстановить вкладку | `Ctrl+Shift+T` | — | окно | 1 | window | restoreTab |
| 49 | Следующая вкладка | `Ctrl+Tab` | `Ctrl+PageDown`, `Ctrl+6` | окно | 1 | window | nextTab |
| 50 | Предыдущая вкладка | `Ctrl+Shift+Tab` | `Ctrl+PageUp` | окно | 1 | window | previousTab |
| 51 | Вкладка N | `Alt+1`…`Alt+9` | — | окно | 1 | window | numberedTab |
| 52 | Дублировать вкладку | `Ctrl+Shift+D` | — | окно | 1 | window | duplicateTab |
| 53 | Разделить панель | `Ctrl+Alt+E` | — | окно | 1 | window | split |
| 54 | Закрыть панель | `Ctrl+Shift+W` | — | окно, split | 1 | window | closeSplit |
| 55 | Следующая область | `F6` | `Tab` | окно | 1 | window | focusNext |
| 56 | Предыдущая область | `Shift+F6` | `Shift+Tab` | окно | 1 | window | focusPrevious |
| 57 | Фокус в панель 1 | `Ctrl+1` | — | окно, вне вида | 3 | region | icons/focusPrimary |
| 58 | Фокус в панель 2 | `Ctrl+2` | — | окно, split | 3 | region | list/focusSecondary |
| 59 | Фокус в места | `Ctrl+3` | — | окно | 3 | region | columns/focusPlaces |
| 60 | Фокус в превью | `Ctrl+4` | — | окно | 3 | route | preview-context/region |
| 61 | Вид: Icons | `Ctrl+1` | — | вид | 2 | window | icons |
| 62 | Вид: Details | `Ctrl+2` | — | вид | 2 | window | list |
| 63 | Вид: Columns | `Ctrl+3` | — | вид | 2 | window | columns |
| 64 | Вид: Tree | `Ctrl+4` | — | вид | 2 | window | tree |
| 65 | Вид: Gallery | `Ctrl+5` | — | вид | 2 | window | gallery |
| 66 | Сортировка (меню) | `Ctrl+Shift+L` | — | вид | 2 | window | sort |
| 67 | Группировка (меню) | `Ctrl+Shift+G` | — | вид | 2 | route | grouping/menu |
| 68 | Скрытые файлы | `Ctrl+H` | — | окно | 1 | window | hidden |
| 69 | Панель мест | `Ctrl+Alt+P` | `F9` | окно | 1 | window | places |
| 70 | Панель превью | `Ctrl+Alt+O` | — | окно | 1 | route | side-preview/toggle |
| 71 | Панель терминала | `Ctrl+Alt+T` | — | окно | 1 | route | keyboard-terminal |
| 72 | Терминал в каталоге | `Shift+F4` | `F4` | окно | 1 | window | view.terminal/showTerminal |
| 73 | Свойства | `Alt+Enter` | `Ctrl+I` | вид | 2 | window | properties |
| 74 | Новая папка | `Ctrl+Shift+N` | `F7` | вид | 2 | window | view.new_folder/newFolder |
| 75 | Новый файл | `Ctrl+Shift+M` | — | вид | 2 | window | view.new_file/newFile |
| 76 | Создать ссылку | `Ctrl+Alt+L` | — | вид | 2 | route | create-link |
| 77 | Создать архив | `Ctrl+Alt+A` | — | вид | 2 | window | createTar |
| 78 | Извлечь архив | `Ctrl+Shift+E` | — | архив | 2 | window | extractHere |
| 79 | Открыть с помощью | `Ctrl+Shift+O` | — | вид | 2 | window | openWith |
| 80 | Скопировать путь | `Ctrl+Shift+C` | `Y` | вид | 2 | view | path |
| 81 | Скопировать имя | `Ctrl+Alt+C` | — | вид | 2 | view | name |
| 82 | Отменить | `Ctrl+Z` | — | окно | 1 | window | undo |
| 83 | Повторить | `Ctrl+Shift+Z` | `Ctrl+Y` | окно | 1 | window | redo |
| 84 | Палитра команд | `Ctrl+Shift+P` | `Ctrl+K` | окно | 1 | window | palette.open/palette |
| 85 | Cheat sheet | `F1` | `g?` | окно | 1 | window | help |
| 86 | Справка по элементу | `Ctrl+F1` | — | окно | 1 | route | history/help |
| 87 | Меню приложения | `Ctrl+M` | `F10` | окно | 1 | route | history/app-menu |
| 88 | Контекстное меню | `Shift+F10` | `Menu` | вид | 2 | view | menu |
| 89 | Полный экран | `Ctrl+Shift+F11` | `F11` | окно | 1 | window | fullscreen |
| 90 | Масштаб + | `Ctrl+=` | `Ctrl++`, `Ctrl+колесо` | окно | 1 | window | zoomIn |
| 91 | Масштаб − | `Ctrl+-` | `Ctrl+колесо` | окно | 1 | window | zoomOut |
| 92 | Масштаб 100 % | `Ctrl+0` | — | окно | 1 | window | zoomReset |
| 93 | Следующее совпадение | `F3` | `Ctrl+G` | вид | 2 | view | next |
| 94 | Предыдущее совпадение | `Shift+F3` | `Ctrl+Shift+G` | вид | 2 | view | previous |
| 95 | Визуальный режим | — | `v` | vim | 5 | vim | True |
| 96 | Блочный выбор | — | `Ctrl+V` | vim | 5 | route | vim-keys/block |
| 97 | Командная строка | — | `:` | vim | 5 | route | vim-ex |
| 98 | Метка | — | `m`+буква | vim | 5 | route | vim-keys/mark |
| 99 | К метке | — | `` ` ``+буква | vim | 5 | route | vim-keys/jump |
| 100 | Jumplist назад | — | `Ctrl+O` | vim | 5 | vim | jump:-1 |
| 101 | Jumplist вперёд | — | `Ctrl+I` | vim | 5 | vim | jump:1 |
| 102 | Повторить действие | — | `.` | vim | 5 | route | vim-dot |
| 103 | Превью вкл/выкл | — | `zi` | vim | 5 | route | side-preview/vim |
| 104 | Диалог: ОК | `Enter` | — | диалог | 4 | route | template/1 |
| 105 | Диалог: отмена | `Escape` | — | диалог | 4 | route | surfaces/12 |
| 106 | Диалог: следующее поле | `Tab` | — | диалог | 4 | route | surfaces/12 |
| 107 | Диалог: опасное подтверждение | `Ctrl+Enter` | — | диалог | 4 | route | danger-confirm |
| 108 | Поле: вставить | `Ctrl+V` | `Shift+Insert` | поле | 4 | field | paste |
| 109 | Поле: копировать | `Ctrl+C` | `Ctrl+Insert` | поле | 4 | field | start |
| 110 | Поле: отменить ввод | `Ctrl+Z` | — | поле | 4 | field | start |
| 111 | Поле: выделить всё | `Ctrl+A` | — | поле | 4 | field | start |
| 112 | Поле: выход | `Escape` | — | поле | 4 | route | regex/1 |
| 113 | Развернуть всё (дерево) | `Ctrl+Alt+→` | `*` (vim) | дерево | 2 | route | tree-walk/expand |
| 114 | Свернуть всё (дерево) | `Ctrl+Alt+←` | — | дерево | 2 | route | tree-walk/collapse |
| 115 | Открыть родителя в новой вкладке | `Ctrl+Alt+↑` | — | вид | 2 | window | parentTab |
| 116 | Свернуть/развернуть узел | `Ctrl+Alt+Space` | — | дерево | 2 | route | projections/4 |
| 117 | Размер папки (расчёт) | `Ctrl+Alt+S` | — | вид, 1 папка | 2 | route | projections/117 |
| 118 | Пересчитать миниатюры | `Ctrl+Alt+R` | — | вид | 2 | route | refresh-thumbnails |
| 119 | Перейти в корзину | `Ctrl+Alt+Delete` | — | окно | 1 | window | openTrash |
| 120 | Переключить тему | `Ctrl+Alt+K` | — | окно | 1 | window | toggleTheme |
| 121 | Переключить плотность | `Ctrl+Alt+D` | — | окно | 1 | window | toggleDensity |
| 122 | Скопировать список ошибок | `Ctrl+Alt+Shift+C` | — | диалог | 4 | route | ops-extended/errors |
| 123 | Экспорт привязок | `Ctrl+Alt+Shift+E` | — | окно | 1 | window | exportShortcuts |
| 124 | Импорт привязок | `Ctrl+Alt+Shift+I` | — | окно | 1 | window | importShortcuts |
| 125 | Сброс привязок | `Ctrl+Alt+Shift+R` | — | окно | 1 | window | resetShortcuts |
| 126 | Печать | `Ctrl+P` | — | окно | 1 | window | printShortcutSheet |
