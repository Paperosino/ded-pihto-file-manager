# HM-TST-010 · запись для авторской оценки

Ревизия 73a25208c7fb0f183fee48b964f40e3939eea291. Qt 6.12.1 Release, offscreen software, ручные часы.
MotionLab.manual, MotionLab.frames, MotionLab.scenes прошли. Экспорт
motion/lab/film.py и проверка декодированием прошли для всех трёх пар.
Путь на стенде ~/Видео/HICS-Motion-HM-TST-010. Воспроизведение описано
в motion/README.md. Для каждой пары 120 кадров при 60 и 15 кадрах/с.
Число изменений соседних кадров 35 для reverse, 66 для menu и 25 для resize.
Проверены выборочные кадры. Это не результат проверки реального дисплея.

Статус partial. По каждому из трёх сценариев ожидается отдельное решение
владельца дизайна по пластике, читаемости, стыкам и ощущению отклика.
До отдельного этапа авторской полировки согласование не запрашиваем.

~~~text
1eea0d301f5375a98c2a047ab8c879836ae91293c8ebea1f28ce7b34c5af212d  menu-15.mp4
bc36e9d02a0b589d6869a7f7c34f7945cae9fab3465b9bf0eec9a97db74a3b05  menu-60.mp4
820c10eefa8d5f6391652a719a7ed251f4ae5824d5f564a449e3bae58674e6e4  resize-15.mp4
e1c982c0872b6e3e0a682e83f73f879519f459286c65a8809ba6945a7c17fdd7  resize-60.mp4
62423f32261a72395a3fe517705da2b995bb157837f735d7bd80b0b3e456c8bd  reverse-15.mp4
a15d020c6732a783e125088e67a903e859d41b96524ac14a494fc8fd400439d4  reverse-60.mp4
10772f2fe858fdcf5aefbe199c1820ade06b58a8f7672dd05a9e403249683f75  menu-trace.json
5bba08a4ef587156ab10f899758ba9a610f58df11697e15741129259f099327e  menu.json
382b9e1109abdfa8fd949bae23623568e3b872c01ede07b97fecfda1a4504c18  resize-trace.json
835410bca89f81d99f65610c4efd98bfd700c192675d5852392e89630c7447bf  resize.json
a3af342493f9d6c3c379230779279c5ec039f1d4bee740e9f13e6598911d682f  reverse-trace.json
8a9c337db000f477acb4a7cd0c3b86138f06cd4db65ec80f613edba313ea0ce9  reverse.json
~~~

## Сверка после изменений MotionMorph.qml

На 8e135038 заново собраны MotionLab и MotionSystemTests в Release
с Qt 6.12.1. MotionLab.manual, MotionLab.frames и MotionLab.scenes прошли.
Повторный экспорт lab/film.py в отдельном каталоге дал те же 35, 66 и 25
изменений соответственно. SHA-256 всех шести MP4, трёх заданий и трёх
трасс совпали с ранее переданным комплектом. Итог относится к сценам
MotionLab, без переноса на конкретные окна файлового менеджера.
Решение владельца по этим трём сценам остаётся открытым.
