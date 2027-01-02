# HM-API-002 · MotionValue

База 6496954031e8973940e34f29e8c83343c87ad926. Реализация 5476980cbc12f331961364f73b8a5b625380c109. Область — MotionValue, MotionProfile, MotionScalar, MotionHost, Spring, MotionLab, tests/value.cpp.

1. MotionQuick.value создаёт два канала из QML. Проверены свойства value, velocity, running и requestId только для чтения с уведомлениями, разные ID и получение частоты Compact из темы окна. Декларативный вариант также используется в MotionLab.
2. За 800 вызовов afterAnimating с шагом тестовых часов 1 мс совпали положение, скорость, цель и активность у привязки target и команды retarget. Проверены повтор на 40 мс, разворот на 80 мс, смена профиля на Expansive на 115 мс и цель 0,5 на 160 мс. Дополнительно положение на 30 мс сверено с аналитическим эталоном при частоте 36.
3. snap точно выставляет 0,5001 из 0,5, отклоняет −2 без новой заявки и при прерывании даёт Superseded предыдущей заявке. settle завершает текущую заявку как Settled с нулевой скоростью. Повторный settle не меняет счётчики.

Linux Release offscreen software. motion/tests/compatibility.sh на Qt 6.9.0 и 6.12.1 дал по 23/23 CTest, в обоих LastTest.log строка PASS 800 equal samples, retarget snap settle, 10 receipts. Пройдены проверка перенесённой установки и исходный клиент 1.0.
