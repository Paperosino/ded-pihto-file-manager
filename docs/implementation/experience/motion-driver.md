# HM-API-008 · MotionDriver

Реализация cd29eb4a921e8d855c9c00e54785db3ff1c636a4 на базе 141c3c22. Проба motion/tests/driver.cpp загружает QML в QQuickWindow. Обозначения журнала B — начало, M — перемещение, C — отмена, R — отпускание.

1. Внешние begin, update, release и cancel дают BMCBR. Проверены локальные координаты, время, состояние active и ID. Отвергнуты второй захват, регресс времени, отпускание чужим ID и повтор после отмены.
2. Мышь добавляет BMR до локальной точки (80,80). Касание через QTest::touchEvent добавляет один BMR до (110,80) с учётом смещения элемента (10,20).
3. После MouseEventSynthesizedByQt и MouseEventSynthesizedBySystem журнал остаётся BMCBRBMRBMR. Следующее обычное нажатие с движением и отпусканием сразу даёт BMCBRBMRBMRBMR.

Linux Release offscreen software. tests/compatibility.sh, compat-5913, Qt 6.9.0 и 6.12.1 по 28/28, перенос модуля и клиент 1.0 прошли. События введены программно через Qt. Физический сенсорный экран и маршрутизация конкретного композитора не проверялись.
