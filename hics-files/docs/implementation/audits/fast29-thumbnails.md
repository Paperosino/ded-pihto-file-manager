# REQ-KBD-001 · §13 №118 · пересчёт миниатюр

База df854f2347d538a40186b146f097fcb1c719aaa3. В docs/spec/14-keyboard.md:860 для вида предусмотрен пересчёт миниатюр. Границы хранения заданы в docs/spec/10-thumbnails-and-preview.md:260–263. Изменён слой Qt/Rust. QML, раскладки, команды, реестр и протоколы сохранены.

## API для подключения

На экземпляре PreviewModel видимой миниатюры вызвать `refreshThumbnail(entryUri)`. Сигнатура Qt — `Q_INVOKABLE void refreshThumbnail(const QString &uri)`. Аргумент — текущий локальный URI этой строки. Возврат из вызова означает только запуск запроса. Для нескольких строк использовать собственные экземпляры делегатов, поскольку следующий вызов на том же объекте отменяет предыдущий. Не создавать модели для всех файлов каталога.

* Для FileDelegate использовать уже существующий cached, для ленты GalleryView — thumb. Перед вызовом остановить отложенный обычный запрос этой строки, чтобы он не отменил пересчёт. При смене строки оставить штатную отмену и запрос новой строки.
* Модель снимает прежний билет текстуры, сбрасывает отложенный результат, увеличивает поколение и отбрасывает поздний ответ. Доступны requestedUri, busy, errorCode, kind и imageSource. При batchImages сохраняется цепочка imageStaged → очередь вида → thumbnailsBatchChanged → publishStagedImage(). Завершение busy само по себе не подтверждает публикацию.
* Каждый явный запрос имеет отдельный ключ выполняемой работы. Он проходит ограниченную очередь строк, допуск тома, бюджет формата, ограничения на питание и частоту, проверку источника и штатный изолированный декодер. Обычные запросы продолжают объединяться.
* Для пересчёта недействительны положительные попадания в частный L2, старый частный PNG и общий TMS. Вместо их чтения выполняется новое декодирование исходника. Существующие отрицательные записи, включая чужие, продолжают ограничивать запуск. Принудительного снятия запретов нет.
* После успешной проверки исходника штатная публикация заменяет управляемую запись L2. Общий TMS сохраняет RENAME_NOREPLACE. Нет массовой очистки или удаления чужих файлов. При занятом частном кэше, недостаточной точности времени или отказе записи возможен результат только в памяти. Следующий обычный запрос тогда может получить прежнее изображение с диска.

## Проверка

Новая проба refresh_decodes_source_over_warm_private_and_shared_entries подставляет в L2 другую валидную картинку через штатный индекс с точной идентичностью неизменённого исходника. Обычное чтение должно показать подставленную картинку. Пересчёт должен вернуть исходные пиксели, увеличить source_generations ровно на один, не увеличивать cache_decodes, сохранить общий PNG и исправить L2 для последующего cache-only. Используются два BMP, lossless WebP, отдельные каталоги и настоящий hics-fm-preview в тестовом режиме. Это не проверка изоляции bwrap.

Отдельно проверяются независимость запросов, блокировка по чужому fail-файлу, бюджет и отбрасывание устаревших ответов. Из hics-files локально прошли

```bash
rustfmt --edition 2024 --config skip_children=true --check crates/hics-fm-qt/src/{preview,thumbnail_jobs,thumbnail_runtime,thumbnail_schedule}.rs
python3 -B -c 'import sys,runpy;sys.path.insert(0,"scripts");g=runpy.run_path("scripts/check-test-suite.py");issues=g["check_assertion_messages"]();print(*issues,sep="\n");sys.exit(bool(issues))'
git diff --exit-code df854f23 -- qml docs/implementation/requirements.json
git diff --cached --check
```

REQ-TEST-006 выдал 0 bare assertions. Rust-тесты и GUI локально не запускались.

## Заявка интегратору

Из hics-files на общей ревизии под штатной блокировкой QA с дисковой ФС с точными временами, локальным кэшем Cargo и зависимостями hics-fm-qt. build.rs собирает hics-fm-preview с Qt6Gui, freetype2, gio-2.0 и libseccomp. Не подставлять декодер другой ревизии.

```bash
set -euo pipefail
export TMPDIR=/var/tmp/dpfm/tmp CARGO_TARGET_DIR=/var/tmp/dpfm/target-base CARGO_INCREMENTAL=0
unset HICS_FM_PREVIEW_HELPER
git rev-parse HEAD
cargo test --locked --offline -p hics-fm-qt --lib -- \
    preview::thumbnail_runtime::tests::refresh_decodes_source_over_warm_private_and_shared_entries \
    preview::thumbnail_runtime::tests::foreign_failure_blocks_generation_and_live_ttl_retries \
    preview::thumbnail_runtime::tests::hover_reads_cache_without_generating \
    preview::thumbnail_jobs::tests::refresh_never_joins_an_older_thumbnail_flight \
    preview::thumbnail_jobs::tests::row_revision_separates_inflight_decodes \
    preview::schedule::tests::resumed_requests_expire_after_their_mode_budget \
    preview::tests::stale_or_cancelled_reply_cannot_publish --exact --test-threads=1
```

Ожидаются семь выполненных тестов без пропусков. После отдельного подключения вида нужна проверка нажатия в активной панели, фактического запуска декодера на прогретом кэше, смены текстуры и отмены при уходе из каталога. Сочетание и сквозной сценарий здесь не реализованы по границе поручения. Статус met не присваивался.
