# HM-ARC-002 · Устанавливаемый Hics.Motion

База e0fba2ebdd4a104f31fce6f56c6af2f1a52afe28. Результат в main 4b7e8fd994eacebb24e0fdeb2b9f12bcb2e02272.
Изменения ограничены motion и журналом experience. [Воспроизведение](../../../../motion/README.md).

## Приёмка 4/4

Прогон 5780, Linux, Qt 6.12.1, Ninja и CMake 4.5.2. Из каталога motion выполнен
`bash tests/install.sh "$TMPDIR/import-5780"` на новом дисковом каталоге.

1. Установлены HicsMotionConfig с версией 1.0.0, экспорт Hics::MotionCore и Hics::MotionQuick, заголовок, библиотеки, плагин, qmldir, MotionQuick.qmltypes и MotionLab. Используется разделяемый плагин вместо статического из первого прогона HM-ARC-001. CTest 2/2.
2. Перенесены префикс и каталог сборки. В метаданных нет ссылок на исходники и прежние пути. Отдельная копия examples/consumer собрана с единственным CMAKE_PREFIX_PATH на перенесённую установку.
3. Описание типов содержит Hics.Motion/MotionScalar 1.0. qmllint с --max-warnings 0 и путём импорта из установленного пакета прошёл.
4. Обычный пример, клиент без линковки MotionQuick и установленный MotionLab --smoke прошли на offscreen. В обоих клиентах проверены target 0.75 и активность. При скрытом каталоге модуля второй клиент завершился кодом 2 с ошибкой отсутствия Hics.Motion. После восстановления повтор успешен. В прогоне 5779 stderr Qt не попал в журнал, в 5780 явно включён QT_FORCE_STDERR_LOGGING.

Отдельная установка с HICS_MOTION_QUICK=OFF прошла CTest 1/1. Чистый клиент компонента Core собран и запущен без Qt в ldd. CMake сообщил о неиспользованном CMAKE_DISABLE_FIND_PACKAGE_Qt6, так как поиск Qt вообще не выполнялся.

SHA-256 установленного плагина 7e1acff988d208075dadefd109baf81f3c357d605a2145cab20230a4c3f617f5.
SHA-256 libMotionQuick.so 3d1c25e669e9da3e373277ae3647b4dc0f7a959a7e211a6fa052cd1804da5bb7.
Системный префикс и пользовательская установка DPFM не менялись.
