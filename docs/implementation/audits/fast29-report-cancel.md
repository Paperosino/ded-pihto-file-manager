# REQ-ENG-065 · REQ-OPS-005 · отмена экспорта ошибок

База e3904a9c. Пятый BLOCKED из startup-191136dc95378683283f9782a8eaf5d522c67041.json.
Нормативная граница — §3.5 документа 05 и строка ENG-065 документа 29.

При восстановлении последнего отчёта copy_controller.rs передаёт один токен
чтению, построению индекса и report_errors_until. Перед каждой строкой
форматирование уже проверяло отмену. У последней строки и у сводки без записей
не было следующего шага. Теперь проверка перед возвратом отбрасывает накопленный
текст и в этих случаях. Контроллер дополнительно проверял отмену после вызова,
поэтому наблюдаемую утечку в системный буфер на исходной сборке не утверждаем.

Граница доставки в Qt сохранена в CopyJobRust::accepts_loaded_report. Нужны
действующий токен конкретной загрузки, тот же номер операции и отсутствие более
нового отчёта. Номер операции при повторе загрузки может остаться прежним.
Текст reportErrors становится доступен для явного действия copyErrorList
в CopyReportDialog.qml. Фоновая загрузка сама не должна изменять буфер.
Создание итогового отчёта отменённой операции копирования остаётся обязательным.
Её токен не используется для отказа от итоговой сводки.

## Привязка для владельца общей схемы

В fast29-cancel.md в строку «Возврат отчёта» к существующим пробам добавить

```text
qt:error_export_cancelled_between_rows_discards_prefix_and_allows_retry
qt:error_export_cancellation_at_completion_discards_last_row_and_summary
qt:cancelled_error_export_already_queued_cannot_replace_retry
```

В scripts/cancel_admission.py для hics-fm-qt нужны три полных имени после
префикса rust:hics-fm-qt: из таблицы. Для пятого условия нужны все четыре пробы.

| Проба | Требуемое наблюдение |
|---|---|
| rust:hics-fm-qt:copy_job::tests::error_export_cancelled_between_rows_discards_prefix_and_allows_retry | Отмена через клон токена на второй границе, сразу после первой ошибки из трёх. Ровно две проверки, нет префикса и сводки, повтор возвращает три очищенных строки по порядку. |
| rust:hics-fm-qt:copy_job::tests::error_export_cancellation_at_completion_discards_last_row_and_summary | Отмена на выходе из обработки одной ошибки и отдельная отмена при пустом списке со сводкой. Старый код пропускает последнюю границу. |
| rust:hics-fm-qt:copy_job::controller::tests::cancelled_error_export_already_queued_cannot_replace_retry | После формирования непустого текста отозвать старый токен и проверить реальное условие допуска Qt для того же serial, нового токена, другого serial и существующего отчёта. Это проверка условия без запуска event loop. |
| script:report-cancel | В обоих вариантах button и escape старое чтение отпускается после начала повтора. До отпускания повтора reportErrors пуст, после него видна сводка и ровно две очищенные ошибки. Никаких dataChanged после установки контрольного текста в частный буфер Qt offscreen. Сохранены контроль файла, кадра и срок 200 мс. |

Остановка между строками детерминирована в Rust. В Qt задерживается реальное
чтение файла, а не обработка конкретной строки. Две проверки дополняют друг друга.
Профиль review с журналом использует отдельную ветвь без работы с буфером.

## Запуск интегратором

Из hics-files в общей очереди QA на диске с Qt6Quick, Qt6Test, g++, pkg-config,
dbus-run-session и приложением соответствующего SHA. После регистрации привязок

```bash
python3 -B scripts/check-cancellation-routes.py
python3 -B scripts/acceptance.py --plan --requirements REQ-ENG-065
for test in \
    copy_job::tests::error_export_cancelled_between_rows_discards_prefix_and_allows_retry \
    copy_job::tests::error_export_cancellation_at_completion_discards_last_row_and_summary \
    copy_job::controller::tests::cancelled_error_export_already_queued_cannot_replace_retry
do
    cargo test --offline --locked -p hics-fm-qt --lib "$test" -- --exact || exit 1
done
bash qa/report-cancel/run.sh "$CARGO_TARGET_DIR/debug/hics-fm-app" "$TMPDIR/report-$(git rev-parse --short HEAD)"
```

Для каждого --exact требуется одна строка test с полным именем и результатом ok,
один пройденный тест и ноль пропущенных. Для Qt требуются две строки
`PASS report cancellation button ready_ns=… frame_ns=…` и
`PASS report cancellation escape ready_ns=… frame_ns=…`.

## Локальные результаты

Прошли план ENG-065, bash -n qa/report-cancel/run.sh, проверка C++ ниже,
python3 -B scripts/test-cancellation-routes.py IndirectCommands (4 теста),
построение трёх фикстур встроенным Python в памяти, сверка счётчиков и URI,
git diff --check. Файлы button и escape по 150476 байт, больше двух блоков чтения.

```bash
g++ -std=c++20 -Wall -Wextra -Werror -fPIC -fsyntax-only qa/report-cancel/probe.cpp $(pkg-config --cflags Qt6Quick Qt6Test)
```

scripts/check-cancellation-routes.py вернул 1 ровно по трём новым unclassified test.
При добавлении перечисленных qt: имён к строке «Возврат отчёта» только в памяти
функция audit вернула пустой список ошибок. Центральная схема не изменена.
Сборка, Rust-тесты и запуск Qt остаются интегратору. Статус не присвоен.
