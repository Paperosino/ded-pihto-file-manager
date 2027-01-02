# HM-RND-001. Потоки Qt Quick

База 000f40b250fc5c7ad2ffb61579f8fe32e02b3834. Проверки 57df8a5ba14293f61071783589ad0019e9c388e4.
Linux Release, motion/tests/renderloop.cpp. Команды для XCB в motion/README.md.
Для программной отрисовки — ctest -V -R '^MotionQuick.render-'.

1. Восемь запусков с установленным модулем. В каждом MotionDriver получил
   одно отпускание и ListModel одну вставку. Прямые обработчики этих сигналов
   и каждого sampled проверяли поток приложения вне синхронизации.
2. Обе поверхности используют штатный QQuickPaintedItem. Наблюдатели
   вызывают его updatePaintNode и проверяют создание и повторное обновление
   между beforeSynchronizing и afterSynchronizing на одном потоке.
   Вызовы paint обеих поверхностей также проверены по потоку.
3. Реальный режим определён сравнением QThread, а не переменной окружения.
   Во всех строках нарушение отсутствует. Числа показывают выборки и кадры
   в момент проверки и не являются измерением производительности.

| Qt | QPA и API | Режим | Поток синхронизации | Выборки / кадры |
|---|---|---|---|---|
| 6.9.0 | offscreen Software | basic | Qt mainThread | 38 / 38 |
| 6.9.0 | offscreen Software | threaded | QSGSoftwareRenderThread | 26 / 25 |
| 6.9.0 | xcb OpenGL | basic | Qt mainThread | 38 / 39 |
| 6.9.0 | xcb OpenGL | threaded | QSGRenderThread | 39 / 39 |
| 6.12.1 | offscreen Software | basic | Qt mainThread | 38 / 38 |
| 6.12.1 | offscreen Software | threaded | QSGSoftwareRenderThread | 26 / 25 |
| 6.12.1 | xcb OpenGL | basic | Qt mainThread | 38 / 39 |
| 6.12.1 | xcb OpenGL | threaded | QSGRenderThread | 40 / 40 |

Общая матрица по 76/76 на обоих SDK. В дополнительном прогоне с унаследованным
threaded на 6.12.1 тест nested увидел высоту 152,594 вместо исходных 160.
QTest::keyClick обрабатывал кадр между двумя Escape. Для проверки одного
такта обе пары событий теперь доставляются синхронно через окно и Shortcut.
Проверка точного размера сохранена. После изменения только этой пробы
прошло восемь повторов nested, по два на каждую пару SDK и режима.
