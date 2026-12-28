# Журнал проверки фоновых задач

База 5d0aa1a43094d75d3e600aa731d5b7338e7a1e67, ветка fix/panic-5d0aa1a4. На старте REQ-ARC-024, REQ-ASY-027, REQ-ENG-065 имели статус unassessed. В реестре 1824 met, 30 partial, 24 unassessed. Начальный acceptance.py --plan не нашёл новых заявок. Проверка реестра указала прежнее предупреждение REQ-OPS-130.

Общий проход 20261225T182913Z открыт на базе 11670066. agent_work.py start отказался создавать второй проход. Этот журнал относится только к выделенному worktree. Статус и план общего прохода оставлены координатору.

## Границы и исполнители

- mutex проверил разделяемые мьютексы вне Qt, перенёс вызов ReadSource за пределы блокировки, сохранил порог отключения действий и отбрасывание незавершённых записей кэша.
- copy обработал копирование, ссылки, отмену копирования и пакетное переименование.
- operations обработал вставку, перемещение, окончательное удаление, распаковку и её отмену.
- Ведущий добавил восстановление при опросе Future, проверку отчёта о панике в рабочем потоке, восстановление кэшей и очередей, завершение занятости в моделях, отмену подсчёта размера индекса, фильтра и ожидания декодера. В кэшах томов изменена только обработка PoisonError для ASY-027. Маршруты чтения папок, корзины, проверки подключений и polkit исключены из доработки отмены.

## Условия проверки

| Требование и условие | Вход и ожидаемый результат | Проверка |
| --- | --- | --- |
| ARC-024, диагностика | Паника дочернего потока оставляет локальную запись без содержимого исключения, процесс продолжает работу | crash::tests::panic_is_recorded_without_payload |
| ARC-024, прогресс | При аварии после yield таймер копирования останавливается, токены детей отменены. Успешная операция сохраняет токены. Распаковка не объявляет публикацию. Пакетное изменение сбрасывает применимость квитанции | copy_panic_stops_presentation_and_cancels_children, normal_copy_stops_presentation_without_cancelling, extraction_panic_ends_progress_without_claiming_publication, batch_panic_ends_rollback_and_invalidates_receipts |
| ARC-024, конечное состояние интерфейса | После фактической паники индикатор исчезает, позднее событие не возвращает его и не заменяет результат следующего задания | Нужен сценарий на живом объекте Qt с доставкой сигналов. Состояние Rust до доставки этого не доказывает |
| ASY-027, общий ресурс | При панике ReadSource соседний клон продолжает читать, закрытие отзывает доступ. При отравлении счётчика третья ошибка отключает только своё действие | backend_panic_does_not_poison_sibling_reads, poisoned_action_counts_keep_limits_and_allow_other_actions |
| ASY-027, восстановление очереди | После сбоя под блокировкой следующая задача видит сохранённое значение | panic_after_yield_releases_gate_and_reports_failure |
| ENG-065, шаги | Прерывание подсчёта размера не выдаёт частичный результат и освобождает каталог. Прерванный фильтр сохраняет последний полный набор. Ожидание занятого декодера учитывает отмену и срок | usage_and_purge_owned_staging, cancelled_filter_preserves_last_complete_projection, cancelled_media_wait_does_not_need_decoder_release |
| ENG-065, полнота | Для каждой долгой операции нужен маршрут от владельца токена до границы шага и отдельный тест | Сверить остальные операции с матрицей главы 22 и результатами владельцев исключённых маршрутов |

## Целостность

Контекст паники не включается в диагностическое сообщение. Слот чтения защищает только выдачу ссылки и отзыв доступа. Для счётчиков и очередей с независимыми записями восстанавливается доступ через PoisonError. При сомнительной актуальности снимка монтирований сохраняется только исходная таблица для сравнения и бюджет чтения. Для индекса требуется повторная проверка контрольных сумм. Незавершённый пакет вспомогательных записей миниатюр отбрасывается. Ошибка локальной истории исключений .hics-noindex останавливает текущую публикацию, новый обход получает отдельную историю. Повреждённая регистрация сокетов FTP прекращает текущую операцию, а Drop извлекает и закрывает оставшиеся соединения.

При сбое после публикации без квитанции нельзя гарантировать автоматический откат. Не повторять мутацию вслепую. Проверить каталог и устойчивый журнал до следующего действия.

## Проверки 28 декабря

На 4efc18c3 адресные cargo test --offline --locked прошли. Для --lib -p hics-fm-qt -p hics-fm-core -p hics-fm-search использован набор фильтров panic normal_copy_stops cancelled_sort_discards cancelled_filter_preserves cancelled_media_wait usage_and_purge_owned_staging, результаты 8 + 3 + 1. Для --lib -p hics-fm-api -p hics-fm-vfs --features hics-fm-api/unstable poison прошли два теста, для -p hics-fm-vfs --test drop_ownership ещё два. Для -p hics-fm-app --bin hics-fm-app panic_is_recorded_without_payload прошёл один. Прерванные ожидания блокировки и запуск check-domain.py без --staged вне блокировки исключены из результатов. Созданный им qa/domain/target удалён.

План единой приёмки включал только ASY-027. В прогоне 01 Clippy выявил explicit_auto_deref, в 02 workspace выявил отсутствие пояснений у assert! и превышение лимита строк в двух модулях. Исправлено без исключений. В 03 пройдены requirements, format, clippy и статические правила workspace. Итог cargo test --workspace 1744 passed, 5 skipped, 0 failed. REQ-TEST-032 заблокировал приёмку из-за foreign_owner_acl_change_is_permission_denied (unprivileged subordinate-UID map is not available). Допускается четыре пропуска. Бюджет 60 с не подтверждён. Протокол met не выпущен. Чужой тест и базовый список не менялись.

## Дополнительная проверка отката

Нашёл разрыв между CopyJob.cancel и контекстом undo_copy_batch. Модель теперь хранит новый токен до публикации busy. У каждой мутации есть проверка контекста. При остановке запрашивается обновление известного каталога. Сканирование конфликтов при панике отдаёт состояние недоступности, отмена не разрешает создание жёстких ссылок. Проверено 9 адресных тестов cargo test --workspace --locked --offline --lib, включая copy_batch_undo_deletes_only_observed_targets (после отмены сохранены содержимое и квитанция, повтор успешен), duplicate_raw_names_and_dangling_link_are_conflicts и cancelled_sort_discards_partial_merge. cargo clippy --workspace --locked --offline --all-targets -- -D warnings прошёл.

## SWITCH на c8342a41

28 декабря, 04:05 МСК. В прогоне 03 время cargo test составило 206,9 с при RUST_TEST_THREADS=2, лимит 60 с не подтверждён. Прогон 04 с HICS_FM_TEST_ACL_KERNEL=/usr/lib/modules/7.4.0-3-cachyos/vmlinuz, штатным числом потоков libtest, двумя заданиями Cargo и MemoryMax=5G MemorySwapMax=0 прошёл requirements, format, clippy. На workspace после prebuild 95,9 с команда cargo test прервалась через 25,0 с, код 101. В наборе backend-local 344 passed, 1 failed. poll::tests::directory_stamp_observes_raw_namespace_missing_return_and_paused_cancel вернул Error: Timeout. Гипотеза о зависимости от нагрузки не проверена. Файл poll.rs не изменялся. Нужна локализация владельцем наблюдения за каталогами и подтверждение стабильности с рабочей нагрузкой. До этого общий барьер блокирует выпуск протоколов. Серия на workspace остановлена по SWITCH. Остальные условия ARC и ENG перечислены отдельно, их приёмка не подменяет этот прогон.

В 04:14 МСК независимо пройдены все три целевых теста ASY-027 и foreign_owner_acl_change_is_permission_denied. Команда cargo test --workspace --locked --offline -- foreign_owner_acl_change_is_permission_denied poisoned_action_counts_keep_limits_and_allow_other_actions backend_panic_does_not_poison_sibling_reads panic_after_yield_releases_gate_and_reports_failure --nocapture --test-threads=1 с тем же HICS_FM_TEST_ACL_KERNEL. После отказа newuidmap штатный резервный сценарий вывел PASS ACL on disposable ext4 guest under UID 1000. Исключения из подсчёта тестов не добавлялись. Результат не заменяет единую приёмку.
