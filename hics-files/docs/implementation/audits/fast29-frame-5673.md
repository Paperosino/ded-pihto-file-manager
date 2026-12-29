# REQ-PERF-176 и REQ-UX-001 · Профиль до первого окна

База 5673c54d366723ac0579b5cdbb57859d51371272. В hics-fm-app/src/main.rs run_session ждёт initialize_view_state до run_gui. Поставщик представлений и чтение хранилища уже выполняются параллельно. Изменения касаются ожидания хранилища и установки его результата.

## Два источника лишней работы

1. При первой успешной загрузке runtime_store создавал на вызывающем потоке запасной RuntimeStore с вычислением Home, восьми стандартных каталогов XDG и установкой защищённых путей. Его сразу заменял готовый результат рабочего потока. Теперь RuntimeStore::install передаёт этот результат в OnceLock::set. При уже созданном хранилище сохранены блокировка и проверка пользовательских изменений. При ошибке чтения доступен прежний запасной вариант.
2. Если views.json существует, decode_document проверял и канонизировал записи. Затем import_document повторно разбирал global и views, повторял канонизацию, кодировал каждую итоговую запись в строку и снова разбирал её. Теперь checked_document возвращает исходные поля, глобальное состояние и проверенную карту. Загрузка использует их напрямую. Создание JSON для миграции осталось на пути сохранения. Типы отдельных полей проверяются при разборе всех записей и читаются при импорте победителей. Это сохраняет отказ при ошибке в вытесненной записи и не требует параллельной коллекции ViewState на весь вход.

Тестовый счётчик opaque::object локален для потока и отсутствует в обычной сборке. Для входа с global, тремя записями и двумя каноническими ключами ожидается шесть построений объектов — корень, global, views и три записи. По коду базы ожидалось 17 для старой схемы и 19 для версии 1. Это подсчёт вызовов функции, время не измерялось. Фикстура проверяет исходный файл, восстановление сессии, возраст, приоритет URI и явные overrides. Отрицательные случаи — недопустимые биты старой записи и разные числовые лексемы неизвестного поля.

В scripts/view-perf.py функция run для каждого процесса создаёт отдельный XDG_CONFIG_HOME. scripts/view_profile.py записывает только config.toml. На этом стенде первый пункт применим, второй требует отдельного профиля с сохранёнными представлениями. Нельзя приписывать результат пустого профиля оптимизации чтения заполненного views.json. Сигналы кадра, ввод, наблюдатели, условия готовности и пороги не менялись.

## Локальные проверки

    python3 -B qa/view-perf/startup_reports_test.py
    python3 -B scripts/test-oracles.py Oracles.test_warm_renderer_budget_and_complete_frames Oracles.test_chapter_four_drift Oracles.test_navigation_uses_the_first_content_swap
    git diff --check

Четыре и три теста прошли. Дополнительно через python3 -B проверены обе формы JSON фикстуры, имена трёх новых тестов через rust_tests("qt"), отсутствие повторной сериализации в import_document и runtime_store в initialize. check_assertion_messages из scripts/check-test-suite.py сообщил ноль замечаний. Сборка, выполнение Rust, GUI и измерения не запускались.

## Интегратору

Из hics-files под общей блокировкой на одной ревизии со штатными зависимостями Qt и локальным кэшем Cargo

    cargo test --locked --offline -p hics-fm-qt --lib view_store::document::tests::startup_builds_each_profile_object_once -- --exact
    cargo test --locked --offline -p hics-fm-qt --lib view_store::document::tests::startup_publishes_once_and_preserves_a_modified_host_store -- --exact
    cargo test --locked --offline -p hics-fm-qt --lib view_store::document::tests::startup_rejects_bad_shadowed_alias_before_installing_session -- --exact
    cargo test --locked --offline -p hics-fm-qt --lib view_store::tests::
    cargo test --locked --offline -p hics-fm-qt --lib qt_profile::tests::host_profile_pins_delayed_writes -- --exact
    cargo build --locked --offline --release -p hics-fm-app
    test -x "$CARGO_TARGET_DIR/release/hics-fm-preview"

Для каждого --exact нужен один пройденный тест. В группе view_store::tests:: проверить миграцию, сохранность повреждённых документов, сроки LRU и неизвестные значения. На базе и кандидате сохранить раздельные SHA-256, журналы и отчёты. Порядок подготовки референсного стенда и переменных описан в [допуске запуска](fast29-startup-admission.md). Для каждой комбинации файловой системы, дисплея и DPR выполнить

    binary="$CARGO_TARGET_DIR/release/hics-fm-app"
    APP_SHA256=$(sha256sum "$binary" | cut -d' ' -f1)
    python3 -B scripts/view-perf.py "$binary" --warm-wayland "$WAYLAND_SOCKET_PATH" --opengl --strict-warm --expected-sha256 "$APP_SHA256" --expected-dpr "$DPR" > "$REPORT_DIR/$FS-$DISPLAY_SIZE-$DPR.json"

После 12 серий по 30 наблюдений на сценарий для каждого бинарника

    python3 -B qa/view-perf/startup_reports.py "$REPORT_DIR" "$APP_SHA256"

Отдельно подтвердить оборудование, частоту, драйвер, explicit sync, файловую систему и размеры экрана. Имя отчёта это не подтверждает. Сохранить коды выхода и различать метрики первого кадра и ответа на ввод.

## Проект дельты реестра без изменения статусов

Для каждого из REQ-PERF-176 и REQ-UX-001 дополнить implementation_evidence

- crates/hics-fm-qt/src/lib.rs
- crates/hics-fm-qt/src/view_store.rs
- crates/hics-fm-qt/src/view_store/document.rs

Для обоих ID добавить в verification_evidence ссылку на docs/implementation/audits/fast29-frame-5673.md с границами статических проверок. После успешного запуска добавить только подтверждённые пробы

- rust:hics-fm-qt:view_store::document::tests::startup_builds_each_profile_object_once
- rust:hics-fm-qt:view_store::document::tests::startup_publishes_once_and_preserves_a_modified_host_store
- rust:hics-fm-qt:view_store::document::tests::startup_rejects_bad_shadowed_alias_before_installing_session
- qa/view-perf/startup_reports.py вместе с путями к 12 отчётам, SHA-256 release-бинарника и внешней сверкой стенда.

Для REQ-PERF-176 значение remaining — на предыдущем стенде первый кадр 653,72 мс, ответ на ввод 716,46 мс. Нет замера от execve до первого frameSwapped на текущей интеграционной ревизии и подтверждения медианы startup_ms ≤ 400 мс во всех 12 конфигурациях с контрольной проверкой интерактивности. Нужны выполнение Rust-проб, отчёты и сверка референсного стенда.

Для REQ-UX-001 значение remaining — предыдущий ответ на ввод 716,46 мс превышает 400 мс. Для новой ревизии нет подтверждения медианы interactive_ms ≤ 400 мс после прогрева в каждой из 12 референсных конфигураций и проверки сохранённой сессии после оптимизации. Нужны выполнение Rust-проб и исходные отметки фактического ответа на ввод. Первый кадр отдельно этого не доказывает.
