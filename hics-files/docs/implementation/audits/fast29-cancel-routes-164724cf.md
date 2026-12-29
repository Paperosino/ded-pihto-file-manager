# REQ-ENG-065 и REQ-UX-003. Диагностика составных команд

Целевой снимок 164724cf621acda299d1a88f2daa5927a30d1c1c, каталог hics-files.
В изолированной копии git archive исходный --gaps --details показал 22/190
и 11/20. После наложения патча двух скриптов на тот же снимок осталось
0/190 и 0/20 неполных привязок. В инвентаризации 95 маршрутов.
**Строгий запуск по-прежнему возвращает 2** из-за исторического критерия
REQ-UX-003 № 1 без product scenario. Матрицы, план и реестр не менялись.

## Как проверяется маршрут

Обязательный минимум строится через acceptance_contract.plan без условных
проб матрицы. Сверяются реальная очередь acceptance.stages_for и аргументы
из acceptance.commands, включая интерпретатор, исполняемый файл, выходной
каталог, флаги, ветвь сценария и полные имена специальных тестов. Затем
проверяются точки перехода в самих драйверах. Для прямых Rust-проб остаётся
прежняя проверка имени в пакете. Обычный Rust-тест не заменяет тест на
отдельном корпусе или специальную команду с дополнительными параметрами.

| Путь | Что должно присутствовать одновременно |
|---|---|
| Чтение и очистка | listing-cancel 1–4, mounted-cancel 1, 2, 5 и trash-cancel 1, 2. Для UX также ux-cancel-frames с проверкой всех девяти режимов. |
| Отчёт и разбор сбоя | report-cancel с button и escape, review-cancel с аргументом review, сборка и загрузка probe.cpp. |
| Права и восстановление | permissions-progress для mode, acl, acl-escape и restore-progress для button, escape. |
| Операции после публикации | cancel-create-file и cancel-mkdir с разными --test при одном имени Rust. |
| Локальная отмена | cancel-io с выводом успешных тестов и cancel-copy-window с целью copy_window. |
| Соединения | cancel-connect с network-acceptance и всеми тремя точными тестами. |
| Хранилище | cancel-peers собирает клиент storage, выполняет udisks и multipart. Для storage_fixture нужны и частный том, и cancel-pressure. |
| Сценарии batch-rename-smoke | cancel-pressure с переменной нагрузки и flow storage, cancel-recent и cancel-s3 с разными flow. |
| Гостевые системы | cancel-nfs и cancel-mtp с разными HICS_NATIVE_ONLY, сборкой и запуском нужных примеров. ownership-kvm-policy доходит до test-ownership-guest.sh без подмены режима. |
| Поиск и SFTP | cancel-search передаёт отдельный корпус точному cancel_disk_walk. cancel-sftp запускает sftp_acceptance с очищенными переменными других режимов. |

## Проверки на снимке

```bash
git diff --check
python3 -B scripts/test-cancellation-routes.py
python3 -B scripts/test-cancel-admission.py --integrated
python3 -B scripts/test-cancellation-contract.py
python3 -B scripts/check-cancellation-routes.py --gaps --details
```

Прошли 15, 8 и 4 теста соответственно. --integrated построил планы 195
и 43 этапов, включая 14 GUI cases для UX. Дополнительно в памяти для
каждой команды по очереди удалялись обязательный этап, команда из таблицы
или её последний аргумент. Во всех 84 проверках ENG и 69 проверках UX
диагностика отметила ровно зависимые пути. Отдельные тесты удаляют варианты
из вложенных драйверов и проверяют, что совпадения имени недостаточно.

Это структурная проверка исходников. Скрипты испытаний, Cargo build/test,
GUI, гостевые ОС и сеть не запускались. Она не доказывает фактическое
выполнение команд или соответствие требованиям. Статус met не присваивался.
