# REQ-ENG-065 · Срок жизни повторной пробы места

База e3904a9c. Второй BLOCKED кандидата startup-191136dc95378683283f9782a8eaf5d522c67041.json. В model/navigation.rs запрос display_space раньше получал независимый OpContext. Смена номера запроса отбрасывала поздний ответ, но не останавливала исполнителя.

Теперь begin_volume_probe выдаёт дочерний токен активного refresh или чтения папки. Замена DropGuard отзывает предыдущую пробу без остановки родителя. Обычное обновление в refresh.rs также снимает пробу предыдущего поколения. Остановка ручного обновления, навигация и уничтожение модели используют существующие токены владельцев. Проверка токена заменяет порядковый номер пробы. Сохранены проверки поколения папки, эпохи кэша и отключения. После сигнала смены read-only условие проверяется ещё раз перед записью свободного места.

## Кандидаты для центральной схемы

В строке ручного обновления добавить две привязки после интеграции. Схема и инвентаризация в этой дельте не изменены.

- rust:hics-fm-qt:model::navigation::volume_probe_tests::hard_refresh_stop_retires_volume_worker_and_allows_retry
- rust:hics-fm-qt:model::navigation::tests::late_volume_reply_cannot_reenable_mutations

Первая проверка занимает единственный блокирующий поток собственного Tokio runtime. После подтверждения запуска она доводит настоящий display_space с LocalBackend до Pending и отзывает refresh_cancellation. Требуется завершение JoinHandle с VfsError::Cancelled до освобождения потока, пока родительское чтение папки остаётся доступным. Затем повтор для того же временного каталога должен вернуть положительный размер блока. Проверяется и отзыв токена при уничтожении владельца. Вторая проверка различает два запроса при одинаковом поколении, смену папки, отключение, изменение эпохи и отмену при навигации.

## Команды интегратору

Из hics-files на единой ревизии со штатными зависимостями Qt и локального backend

```bash
cargo test --locked --offline -p hics-fm-qt --lib model::navigation::volume_probe_tests::hard_refresh_stop_retires_volume_worker_and_allows_retry -- --exact
cargo test --locked --offline -p hics-fm-qt --lib model::navigation::tests::late_volume_reply_cannot_reenable_mutations -- --exact
cargo test --locked --offline -p hics-fm-backend-local --lib blocking::tests::dropped_read_stops_worker_after_stalled_call -- --exact
cargo test --locked --offline -p hics-fm-backend-local --lib space::tests::directory_space_handles_raw_names_and_refuses_leaf_links_and_cancel -- --exact
python3 -B scripts/acceptance.py --plan --requirements REQ-ENG-065
```

Каждая команда Cargo должна выполнить ровно один названный тест. Последние две проверяют имеющиеся границы backend. Уже исполняющийся системный вызов не прерывается принудительно. После его возврата исполнитель проверяет токен до следующего шага. Две секунды в новом тесте ограничивают ожидание зависания внутри изолированного runtime и не задают продуктовый норматив. Маршрут Stop из интерфейса остаётся самостоятельным условием первого BLOCKED.

Локально выполнены python3 -B scripts/check-cancellation-routes.py --gaps (96 строк, 0/199 ENG и 0/20 UX), python3 -B scripts/test-cancellation-routes.py (17 тестов), проверка двух имён через rust_tests("qt"), check_assertion_messages из scripts/check-test-suite.py (0 замечаний), git diff --check. Rust-тесты и GUI не запускались. Исполнение и решение о допуске остаются у интегратора.

## Дополнение к 19e9e202 · Смена URI внутри одного поколения

В model/listing.rs:180–204 новый токен и поколение устанавливаются до set_refreshing(false), а новый URI после него. Синхронный обработчик мог запросить место по прежнему адресу уже в новом поколении. В model/navigation.rs модель теперь сверяет URI запроса перед set_volume_read_only и после его сигнала перед set_volume_free_bytes. Отсутствие адреса также исключает публикацию. Порядок сигналов в listing.rs не менялся.

Дополнительная привязка для интегратора

    rust:hics-fm-qt:model::navigation::volume_probe_tests::volume_reply_rechecks_uri_within_one_generation

    cargo test --locked --offline -p hics-fm-qt --lib model::navigation::volume_probe_tests::volume_reply_rechecks_uri_within_one_generation -- --exact

Требуется один успешный тест. При неизменных поколении и эпохе с живым токеном исходный адрес допускается, другой адрес и отсутствие URI отвергаются. Это проверка условия публикации на модели, реальный сигнал QML не воспроизводился. Также повторить оба теста Qt выше на объединённой ревизии. Локально подтверждены три имени через rust_tests("qt"), 17 тестов test-cancellation-routes.py, check-cancellation-routes.py --gaps (0/199 ENG и 0/20 UX), check_assertion_messages (0 замечаний) и git diff --check. Сборка и GUI не запускались.
