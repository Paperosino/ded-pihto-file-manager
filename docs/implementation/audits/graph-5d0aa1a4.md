# Журнал среза build/graph-5d0aa1a4

База Git — 5d0aa1a43094d75d3e600aa731d5b7338e7a1e67. На старте 1824 met, 30 partial, 24 unassessed.
План — REQ-ARC-001, REQ-ENG-146, REQ-INT-162. Все три unassessed.
Действующий общий проход [20261225T182913Z](../sessions/20261225T182913Z.md) принадлежит координатору.
Команда agent_work.py start отклонила второй проход. Этот журнал фиксирует только выделенный срез.

## Контроль зависимостей

- graph проверил манифесты и добавил отрицательные тесты. Ведущий подключил проверку к build.rs общего листового крейта unicode и к check-deps-graph.sh.
- minimal вынес сборку и публикацию hics-fm-media под media-preview с передачей из app. Ведущий добавил проверку минимальной сборки и этапы единой приёмки. Сравнивать следует каталог OUT_DIR выбранного Cargo варианта. В общем target/debug может остаться опубликованный helper от сборки с другими флагами.
- isolation проверил явные маркеры оболочки в ядре и вызовы вне адаптера. Ведущий сверил места вызовов с §3.2 главы 18. Изменения runtime и Qt UI исключены поручением.

## Проверки

- python3 -B scripts/acceptance.py --plan --requirements REQ-ARC-001 REQ-ENG-146 REQ-INT-162 на базе показал только диагностические этапы.
- bash scripts/check-deps-graph.sh и python3 -OB scripts/test_dependency_graph.py прошли. Проверяются прямые декларации, включая отключённые опции, платформы, сборочные и тестовые секции. Список реализованных сервисов расширяет неполную диаграмму §3.1 по §3.3. Расхождение с D1 по зависимостям core отдельно от проверки слоёв.
- python3 -B scripts/check-hics-isolation.py --core-only прошёл. Полный запуск завершился кодом 1. В workspace нет hics-fm-hics. Реальные обращения в palette.cpp:59 и activation/desktop.rs:186,203 требуют переноса за трейты. application.cpp:6892 и smoke_places.inc:216 содержат данные проверок.

## Сборка e1eabe60 и SWITCH

Историческая запись из 71f8548e относится к сборке e1eabe60 от 28 декабря. С тех пор добавлен адаптер hics-fm-hics. Действующие статусы приведены в [реестре](../requirements.json).

- Rust 1.85.0, Linux x86_64, qa.lock, MemoryMax=5G, MemorySwapMax=0, два задания. cargo build --locked --offline --no-default-features прошёл за 5 мин 39 с. SHA-256 hics-fm-app abb439e58b491b2451c0a9c2fb7bf9d0daca1c9b1642d9a8b80579833c386f2d. python3 -B scripts/test-minimal-build.py подтвердил отсутствие тяжёлых прямых ELF-зависимостей и media в выбранном OUT_DIR.
- В полном клоне --no-local добавление hics-fm-unicode в build-dependencies ядра остановило cargo build --offline --locked -p hics-fm-unicode с кодом 101 и REQ-ARC-001. После восстановления манифеста Git чист.
- Единая приёмка дважды выявила ограничения временного каталога. Сначала отсутствовала отдельная ФС, превышен SUN_LEN и истёк тайм-аут poll. После сокращения пути и выделения второго подтома 1732 passed, 7 skipped, 0 failed при пределе 4 пропуска. Проверка ACL отдельно прошла в одноразовом KVM ext4 под UID 1000 с ядром 7.4.0-3-cachyos.
- SWITCH после третьего workspace. При TMPDIR в подтоме без собственной точки монтирования trash.rs:674 обнаружил различие устройства объекта и /home. Аудит INT-162 независимо подтвердил прямые вызовы оболочки. Условие возврата к сборке — отдельно подтвердить три сценария trash с TMPDIR в обычном каталоге /home, сохранив отдельный st_dev у клона с тестовыми исходниками. Для этого перенести сам клон с историей проверок в подтом.

## Итог приёмки

В отдельном подтоме для клона и обычном дисковом TMPDIR три теста trash прошли без пропусков. При двух потоках libtest workspace занял 70,2 с при пороге 60. Стандартная параллельность дала повторный Timeout в poll::tests::directory_stamp_observes_raw_namespace_missing_return_and_paused_cancel (SWITCH). Адресный запуск poll прошёл. Изменена только параллельность тестов, лимиты и пороги сохранены.

28 декабря 2026 года, Rust 1.85.0, CARGO_BUILD_JOBS=2, RUST_TEST_THREADS=5, CARGO_INCREMENTAL=0, CARGO_PROFILE_DEV_DEBUG=0, CARGO_PROFILE_TEST_DEBUG=0. HICS_FM_TEST_ACL_KERNEL=/usr/lib/modules/7.4.0-3-cachyos/vmlinuz. HICS_FM_TEST_SECOND_FS указывал на подтом клона, отдельный от TMPDIR. В чистом клоне e1eabe60 после добавления матриц и предложенных изменений реестра выполнен python3 -B scripts/acceptance.py --fresh --base 5d0aa1a4 --requirements REQ-ARC-001 REQ-ENG-146 с дисковым --output вне клона.

- 1735 passed, 4 skipped, 0 failed, 55,6 с. Штатные пропуски — две пробы заполненного диска, отсутствие birth time и специальная точка без корзины. Форматирование, Clippy, минимальная и обычная сборки, отрицательные пробы графа прошли. В обычном варианте readelf -d hics-fm-media показал libavformat, libavcodec, libavutil, libpoppler-cpp и libraw.
- Протоколы ARC-001 и ENG-146 без повторного использования этапов сохранены в Git на ревизии 71f8548e в docs/implementation/acceptance/.
- На этой ревизии INT-162 оставался открытым до переноса взаимодействия с оболочкой из Qt и runtime в адаптер. Проверка маркеров дополняет ревью и не гарантирует обнаружение косвенных вызовов.
