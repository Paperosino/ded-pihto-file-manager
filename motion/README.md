# HICS Motion

Самостоятельный проект на C++20. Для ядра достаточно компилятора и CMake 3.24 или новее. Команды выполняются из каталога motion. Для сборочных каталогов выберите диск с доступным местом.

```sh
cmake -S . -B build-core -G Ninja -DHICS_MOTION_QUICK=OFF -DHICS_MOTION_LAB=OFF
cmake --build build-core -j2
ctest --test-dir build-core --output-on-failure
```

MotionCore не импортирует Qt. Для модуля Hics.Motion требуется Qt Quick от 6.9, для галереи также Quick Controls. Для сборки только модуля и ядра укажите `-DHICS_MOTION_LAB=OFF`.

```sh
cmake -S . -B build -G Ninja -DCMAKE_BUILD_TYPE=Release
cmake --build build -j2
ctest --test-dir build --output-on-failure
./build/bin/MotionLab
```

Нажмите кнопку под дорожкой и нажмите её повторно во время движения. В первой сцене видны координата и скорость. В режиме `--smoke` цель меняется автоматически при прохождении середины пути. В CTest используется программная отрисовка без дисплея.

Это начальная версия библиотеки. Канал MotionScalar показывает скалярную пружину с целью в диапазоне от 0 до 1. Время в ядро передаёт вызывающая сторона. Полный набор сцен и интеграции с приложениями ещё не готовы.

## Установка и независимый импорт

```sh
prefix="$PWD/stage"
cmake --install build --prefix "$prefix"
cmake -S examples/consumer -B build-client -G Ninja -DCMAKE_PREFIX_PATH="$prefix"
cmake --build build-client -j2
./build-client/consumer
./build-client/plugin_consumer
"$prefix/bin/MotionLab"
```

Команда `find_package(HicsMotion 1.0 REQUIRED COMPONENTS Core Quick)` предоставляет цели
`Hics::MotionCore` и `Hics::MotionQuick`. Вариант только с ядром устанавливает компонент
`Core` без поиска Qt. Для QML добавьте `HicsMotion_QML_IMPORT_PATH` в QQmlEngine и
используйте `import Hics.Motion 1.0`. Установленный плагин загружает библиотеку
относительно себя. При перемещении префикса заново настройте внешний пример,
так как он запоминает путь к модулю во время конфигурации.

Проверка из чистого каталога — `bash tests/install.sh /путь/к/новому-каталогу`.
Сценарий переносит установку, собирает оба примера и проверяет отсутствие импорта
без модуля. При нестандартном SDK задайте QT_BIN_DIR для qmllint.

## Проверка независимости в Linux

После успешного tests/install.sh запустите в той же среде

```sh
bash tests/independence.sh /путь/к/результату-установки /новый/каталог-проверки
```

Нужны CMake, Ninja, binutils, strace и bubblewrap с доступными пользовательскими
пространствами имён. Проверка строит отдельный клиент со всем статическим архивом
MotionCore, сохраняет граф CMake, таблицы символов, динамические зависимости
и трассу. В изоляции запускаются клиент ядра, независимый клиент плагина и MotionLab.
У Qt Quick могут быть собственные зависимости от Qt Network и Qt D-Bus. Для
запуска примера не нужны подключение к сети, запущенная шина или рабочий стол.

### Совместимость с Qt на Linux

Из каталога motion выполните команду с префиксами двух полных SDK, старого
Qt Base и путём к ещё не созданному каталогу результатов.

```sh
bash tests/compatibility.sh /path/qt-6.9 /usr /path/qt-6.8 /new/workspace
```

Здесь /usr содержит Qt 6.12. Каждый SDK проходит установку, перенос и запуск
клиентов отдельно. Скрипт проверяет выбор Qt в CMake и ldd, реально включённые
заголовки через Ninja и импорты приватных символов через readelf. Qt 6.9 сама
добавляет пути поиска private в CMake. Их наличие не означает включения заголовков.
Для MotionLab выбран NO_CACHEGEN из-за зависимости сгенерированного Qt 6.12
кода от Qt_6_PRIVATE_API. Для старого SDK ожидается ошибка конфигурации с версией.

### Владение кадрами

Разместите один MotionHost в визуальном корне окна. В Component.onCompleted
вызовите track(channel) для каждого MotionScalar этого окна. Пример есть
в lab/Main.qml. Повторное подключение того же канала к тому же хозяину
идемпотентно. Объект из другого QQmlEngine или занятый канал отклоняется.
Свойство attached показывает подключение к окну. Второй MotionHost в том же
окне остаётся отключённым с предупреждением.

Службой кадров владеет QQuickWindow. Выборка идёт в GUI-потоке по afterAnimating.
Следующий кадр запрашивается только для видимого окна с движением. Скрытие
не останавливает монотонные часы пружины. При следующей выборке учитывается
прошедшее время. При уничтожении окна служба удаляется вместе с ним.
Тест MotionQuick.windows запускает три окна на двух QQmlEngine.

### Публичный контракт 1.0

Первая база сравнения находится в tests/api/1.0. Это контракт исходного кода
и QML. Двоичную совместимость между сборками Qt он не гарантирует.

| Поверхность | Имена и смысл |
|---|---|
| CMake | HicsMotion 1.0, компоненты Core и Quick, цели Hics::MotionCore и Hics::MotionQuick, пути HicsMotion_QML_IMPORT_PATH и HicsMotion_TOKENS_V1 |
| hics::motion | Clock (steady_clock), State с double value и velocity, Step со значениями idle=0, running=1, settled=2, backward=3, invalid=4 |
| Spring | Конструктор с точкой времени и необязательной частотой, advance, retarget, state, target, active |
| Hics.Motion 1.0 | MotionHost (QQuickItem), attached, attachedChanged, track(MotionScalar*) |
| MotionScalar | Записываемая target, читаемые value, velocity, active, сигналы targetChanged и sampled, метод sample() |
| MotionPolicy.Mode | Full=0, Reduced=1, Off=2. Здесь закреплены значения перечисления. Поведение переходов при смене политики проверяется отдельно. |
| tokens-v1.json | Объект со schema=1 и объектом omega. Положительные угловые частоты пружин в рад/с. feedback 48, compact 34, spatial 25, expansive 20, settle 30. |

При выпуске следующей минорной версии добавьте каталог tests/api с новым
номером версии рядом с сохранёнными примерами. Оставляйте существующие
каталоги и контрольные суммы без изменений. Для несовместимого формата
используйте отдельный номер схемы и файл. Проверка tests/install.sh собирает
все сохранённые клиенты после переноса установки. В CI motion-api.yml также
проверяет неизменность существующих каталогов относительно базы PR.

### Отдельные потребители

В examples/adapters находятся два проекта с общим загрузчиком. В сборку
попадает только выбранная пара Main.qml и Presentation.qml. Для запуска
нажмите на область окна. Повторное нажатие меняет направление движения.

```sh
cmake -S examples/adapters -B demo-files -G Ninja -DADAPTER=dpfm -DCMAKE_PREFIX_PATH=/path/to/install
cmake --build demo-files --target adapter
./demo-files/adapter
cmake -S examples/adapters -B demo-panel -G Ninja -DADAPTER=hics -DMOTION_SOURCE="$PWD"
cmake --build demo-panel --target adapter
./demo-panel/adapter
```

В DPFM привяжите selectedCount адаптера к activeDirectoryModel.selectedCount
из FileView.qml с нулём при отсутствии модели. В HICS привяжите requestedVisible
и backingWindowVisible к visible и backingWindowVisible компонента PanelWindow,
как в shell/modules/session/LogoutBlockersWindow.qml. Подключайте канал к
существующему MotionHost окна. Значение value управляет только декором.
Фокус, выбор и видимость поверхности остаются у потребителя. Примеры
используют локальные модели для воспроизведения этих входов. В рабочие
приложения они автоматически не встраиваются.

Команда `bash tests/adapters.sh /path/to/install /new/workspace` по очереди
собирает каждый пример без файлов второго, против пакета и через add_subdirectory.
Для варианта из исходников копируются только библиотека и её файлы сборки.

### Ключи каналов модели

Для объектов модели используйте `host.trackKeyed(channel, scope, containerId,
objectId, generation, group)`. Обратный поиск через `host.lookup(scope,
containerId, objectId, generation, group)` возвращает канал либо null.

* Host задаёт отдельную таблицу на визуальный корень. Область scope разделяет
  представления внутри него. Например, у двух панелей свои постоянные ID.
* Устойчивый ключ записи состоит из ID контейнера и ID записи модели.
  Не подставляйте номер строки, адрес делегата или только отображаемое имя.
  Две жёсткие ссылки в одном каталоге требуют разных ID записей даже при
  совпадении inode. Устойчивость ID при сортировке обеспечивает модель.
* Поколение передавайте строкой с самого начала, без преобразования через
  JavaScript Number. При замене объекта выдайте новое поколение.
* Группа свойств различает, например, смещение и прозрачность.

Все части обязательны и сравниваются раздельно. Повтор с тем же ключом и
каналом безопасен. Другой владелец, занятый ключ или попытка сменить ключ
живого канала дают false. Канал принадлежит создавшему его потребителю.
Держите его у модели представления, если он должен пережить смену делегата.
После уничтожения канала запись удаляется. Для автономной пружины без модели
сохранён track с отдельной внутренней областью и локальным порядковым ID.
