# HM-ARC-007 — раздельная сборка адаптеров

Ревизия 4f0f4bacac20f9a9d614bcec7b2e7c3dc250de45. Linux, Qt 6.12.1, Release, offscreen, software.
Входы взяты из FileView.qml (activeDirectoryModel.selectedCount) и
shell/modules/session/LogoutBlockersWindow.qml (visible и backingWindowVisible).
Сценарии в motion/examples/adapters имитируют модель и готовность поверхности.
Доказательство касается автономности примеров. Миграция рабочих окон и
измерения в композиторе требуют отдельной проверки.

| Пример без второго адаптера | Установленный пакет | add_subdirectory |
|---|---|---|
| Выделение DPFM | PASS dpfm-package.log | PASS dpfm-subdir.log |
| Панель HICS | PASS hics-package.log | PASS hics-subdir.log |

Журналы в /mnt/SSD200/recovery.lKF5Eb2k/adp-5801. В обоих пакетных CMakeCache
проверен путь к перенесённой установке compat-5796/6.12/relocated.
Изменение CMake библиотеки касается передачи пути импорта родительскому проекту.
В режиме подкаталога каждый клиент заново собрал библиотеку и плагин из копии
без examples. Каталоги клиентов содержали только общий загрузчик, CMake и
выбранный подкаталог. Команда для повторения описана в motion/README.md.

Все четыре варианта прошли qmllint без предупреждений, проверку немедленного
применения команды, цели до готовности панели, разворота во время движения
и конечного нуля без возврата прикладного состояния. Проверка добавлена
в motion-api.yml. Локально проверены YAML и синтаксис команд, без запуска Actions.
