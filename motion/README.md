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
./build/MotionLab
```

Нажмите кнопку под дорожкой и нажмите её повторно во время движения. В первой сцене видны координата и скорость. В режиме `--smoke` цель меняется автоматически при прохождении середины пути. В CTest используется программная отрисовка без дисплея.

Это начальная версия библиотеки. Канал MotionScalar показывает скалярную пружину с целью в диапазоне от 0 до 1. Время в ядро передаёт вызывающая сторона. В галерее выборка выполняется по FrameAnimation только при активном движении. Полный набор сцен, общая служба кадров окна и интеграции с приложениями ещё не готовы.
