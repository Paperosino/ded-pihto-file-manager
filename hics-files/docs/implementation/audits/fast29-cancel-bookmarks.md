# REQ-ENG-065 и REQ-UX-003 · Проверка маршрутов от 5bb09a4e

REQ-SRC-044 охватывает GTK и KDE. Раньше обязательная проба XBEL
проверяла только KDE. Проверка изменения закладки начинала с пустого
документа и добавляла одну строку. Она не заходила в обработку повторов.
Теперь отдельные тесты проверяют остановку перед второй строкой GTK,
повторный разбор, остановку при слиянии одних дубликатов и сохранение
первой метки при повторной попытке. Обе пробы обязательны в группе
mutations файла scripts/cancellation_contract.py.

Вызов PlacesSidebar → cancelBookmarkEdit → change_until теперь проверяет
отмену при разборе каждой сохранённой записи, при построении множества URI,
между кандидатами импорта и перед возвратом результата без записи. Ранее
до 4096 кандидатов обрабатывались без проверки, а при одних дубликатах
возвращалось успешное уведомление в обход последней проверки перед записью.
Валидация таблиц TOML выполняется один раз. После публикации отмена не
имитирует откат. Парсер TOML ограничен 1 МиБ, внутри него прерывания нет.

## Добавка интегратору в scripts/cancel_admission.py

В 5bb09a4e тесты прерывания проекции (REQ-VIEW-032, фильтрация и сортировка)
и каталога шаблонов (REQ-OPS-146) обязательны для ENG через cancellation_contract.
Тест выделения по шаблону REQ-SEL-026 проверяет другую операцию.
GUI-проба каталога шаблонов существует, но отсутствует в обязательном плане UX.

- В PRODUCT добавить `script:templates-progress`.
- В commands задать `["bash", "qa/template-cancel/run.sh", binary, out/"templates-progress"]`.
- В MARKERS требовать ровно по одной строке `PASS template button cancel and retry`
  и `PASS template escape cancel and retry`.
- В audit добавить этап к ветке restore-progress. Полученный префикс
  `UX003 templates` совпадает с выводом пробы. Обязательны обе пары
  button и escape с 0 < ready_ns ≤ frame_ns ≤ 200000000, без дублей.
  Негативные проверки должны отвергать пропуск каждого действия, дубль,
  обратный порядок времён и 200000001 нс.
- Для GTK и слияния дополнительных записей в WORKERS не требуется.
  При переносе dae62ca1 на эту базу исключить повторную привязку
  edit::parallel::tests::changed_second_input_and_cancelled_writer_stop_the_pair,
  уже присутствующую в WORKERS. Сохранить обе новые проверки поиска.

## Локальные результаты

- python3 -B scripts/test-cancellation-routes.py — 17 прошли.
- python3 -B scripts/test-cancel-admission.py --integrated — 10 прошли,
  планы ENG 202 и UX 43 без исполнения.
- python3 -B scripts/test-cancellation-contract.py — 4 прошли.
- python3 -B scripts/check-cancellation-routes.py --gaps — 96 маршрутов,
  0/197 и 0/20 пропусков среди привязанных проверок. Этот счётчик
  не обнаруживает отсутствие GUI-пробы шаблонов в самом плане.
- python3 -B -c 'import sys,runpy;sys.path.insert(0,"scripts");g=runpy.run_path("scripts/check-test-suite.py");print(*g["check_assertion_messages"](),sep="\n")' — 0.
- git diff --check прошла.

## На интеграционной сборке из hics-files

~~~sh
cargo test --locked --offline -p hics-fm-qt --lib -- --exact bookmarks::import::tests::cancelled_gtk_import_stops_between_records bookmarks::import::tests::cancelled_xbel_import_stops_between_records bookmarks::tests::cancelled_bookmark_import_stops_duplicate_only_merge bookmarks::tests::cancelled_bookmark_change_preserves_file_and_releases_lock
bash qa/template-cancel/run.sh "$CARGO_TARGET_DIR/debug/hics-fm-app" "${OUT:?}/templates-progress"
~~~

Ожидаются четыре пройденных Rust-теста и обе проверки кнопки и Escape
для шаблонов. Нужен свежий каталог вывода на диске. Здесь Rust, GUI,
измерение кадров и полная приёмка не запускались. Статус met не присваивался.
