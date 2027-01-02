# Пробы Qt, визуальные сценарии и скрипты в расхождении карты прав

Статический срез [общей диагностики](OWNERSHIP-INVENTORY.md) на базе
`9a60edbd76241f427cc25859242eff0bafdf7226`. Разобраны 24 имени из 94.
В этих вызовах не обнаружено необходимости получать UID 0 на хосте,
выдавать исполняемым файлам capabilities или устанавливать службу.
Для отдельных проб обязательны пользовательские пространства имён,
фильтры ядра или трассировка дочерних процессов. Пробы не запускались.
Это перечень для проверки карты. Он не подтверждает прохождение тестов
и не изменяет старые вердикты.

## Rust, 15 имён

К каждому имени в таблице добавить префикс `rust:hics-fm-qt:`.
Ссылки ведут к функциям в [исходниках Qt](../../../crates/hics-fm-qt/src/).
Для тестов с файловыми операциями нужен собственный дисковый TMPDIR.
Вызовы внешней программы обнаружены у одной из 15 проб.

| Имя после префикса | Файл и строка | Права и границы |
|---|---|---|
| `bookmarks::edit_keeps_directory_and_refuses_a_replaced_lock` | [bookmarks.rs:444](../../../crates/hics-fm-qt/src/bookmarks.rs#L444) | Запись и переименование своих закладок и блокировки в tempdir |
| `places::section_state_is_bounded_and_never_redirects` | [places.rs:690](../../../crates/hics-fm-qt/src/places.rs#L690) | Собственный файл состояния, подстановка симлинка |
| `preferences::persistence::config_and_backup_follow_pinned_parent` | [persistence.rs:367](../../../crates/hics-fm-qt/src/preferences/persistence.rs#L367) | Перестановка своих каталогов и резервной копии |
| `preferences::persistence::config_edit_rejects_replaced_file_and_magic_link` | [persistence.rs:393](../../../crates/hics-fm-qt/src/preferences/persistence.rs#L393) | Свой открытый fd и procfs, подмена имени |
| `preferences::tests::telemetry_requires_a_boolean_and_survives_restart_and_revocation` | [tests.rs:375](../../../crates/hics-fm-qt/src/preferences/tests.rs#L375) | Чтение и запись тестового TOML, без отправки телеметрии |
| `preview::inspector::tests::gps_policy` | [preview_inspector.rs:186](../../../crates/hics-fm-qt/src/preview_inspector.rs#L186) | Синтетические EXIF и временная конфигурация |
| `preview::inspector::tests::metadata_reader_stops_at_the_byte_limit_even_on_short_reads` | [preview_inspector.rs:172](../../../crates/hics-fm-qt/src/preview_inspector.rs#L172) | Локальный Reader, лимит 262144 байта |
| `preview::mime::tests::rejects_unconfined_and_malformed_mime` | [mime.rs:56](../../../crates/hics-fm-qt/src/preview/mime.rs#L56) | Только разбор тестовых ответов |
| `preview::mime::tests::sealed_prefix_uses_mime_worker_even_for_media_like_basename` | [mime.rs:69](../../../crates/hics-fm-qt/src/preview/mime.rs#L69) | Нужны запечатанный fd, hics-fm-preview, [bwrap](../../../crates/hics-fm-qt/src/preview/worker.rs#L78), seccomp и Landlock. Доступность userns критична |
| `preview::tests::png_dimensions_are_checked_before_qml_receives_the_data` | [preview.rs:1060](../../../crates/hics-fm-qt/src/preview.rs#L1060) | Синтетический заголовок PNG |
| `preview::thumbnail_runtime::tests::normal_reply_requires_complete_png_before_cache_write` | [thumbnail_runtime.rs:875](../../../crates/hics-fm-qt/src/thumbnail_runtime.rs#L875) | Проверка содержимого PNG в памяти |
| `preview::transport::tests::rejects_broken_png_envelopes` | [preview_transport.rs:115](../../../crates/hics-fm-qt/src/preview_transport.rs#L115) | Свой memfd, печати F_ADD_SEALS и разбор ответа |
| `preview::transport::tests::sealed_png_round_trip_and_size_gate` | [preview_transport.rs:84](../../../crates/hics-fm-qt/src/preview_transport.rs#L84) | Свой memfd и дубликат fd, проверка отказов записи и усечения |
| `view_store::pinned::linked_inputs_reanchor_and_refuse_magic_targets` | [pinned.rs:182](../../../crates/hics-fm-qt/src/view_store/pinned.rs#L182) | Свои симлинки и procfs, внешняя цель внутри tempdir |
| `view_store::pinned::tests::edit_stays_with_parent_and_rejects_replaced_leaf` | [pinned.rs:152](../../../crates/hics-fm-qt/src/view_store/pinned.rs#L152) | Переименование своего каталога и замена файла |

## Семь скриптов и два GUI-сценария

| Полное имя | Точка входа | Условия и риски |
|---|---|---|
| `script:archive-edit` | [test-archive-edit.py:165](../../../scripts/test-archive-edit.py#L165) | Cargo offline, hics-fm-cli, findmnt, strace с инъекцией ошибок и unshare. Внутри новых user/mount namespaces с private propagation пользователь отображается в UID 0 для [bind-mount](../../../crates/hics-fm-backend-archive/examples/archive_boundary.rs#L17). Требуются userns и разрешение монтирования внутри них. Фикстура 1 ГиБ и копии требуют свободного диска |
| `script:descriptor-trace` | [test-descriptor-trace.py:63–106](../../../scripts/test-descriptor-trace.py#L63) | Cargo test --no-run и strace собственных дочерних libtest. Политика ptrace может запретить трассировку. Проверяется точное имя каждого теста, старое имя способно остановить прогон |
| `script:document-child` | [test-document-child.py:15–96](../../../scripts/test-document-child.py#L15) | hics-fm-app и CLI, strace собственных процессов индексирования и поиска. Входные DOCX/PDF синтетические. Для первых прямых запусков наследуется окружение. Python assert отключается с -O, поэтому нужен обычный интерпретатор |
| `script:font-preview` | [test-font-preview.py:10–23](../../../scripts/test-font-preview.py#L10) | bwrap --unshare-all, hics-fm-preview, шрифт из репозитория и Pillow. Нужны userns, seccomp и Landlock |
| `script:media-preview` | [test-media-preview.py:40–71](../../../scripts/test-media-preview.py#L40) | ffmpeg генерирует локальную фикстуру, bwrap изолирует hics-fm-media. Требуются кодеки, Pillow, userns, seccomp и Landlock |
| `script:preview-raster` | [test-preview-raster.py:34–104](../../../scripts/test-preview-raster.py#L34) | Дочерний Python и hics-fm-preview запускаются для измерений напрямую с проверкой seccomp и Landlock. Отдельно hics-fm-app --diagnose требует bwrap. Нужны Pillow и разреженный файл 4 ГиБ. Зависимость от нагрузки и лимитов памяти |
| `script:thumbnail-isolation` | [acceptance.py:694–784](../../../qa/thumbnail-isolation/acceptance.py#L694) | Статический анализ Rust, C++ и скриптов плюс самотесты Python. Упоминания bwrap в проверяемых строках не запускают его |
| `gui:GALLERY` | [gui-smoke.py:366–385](../../../scripts/gui-smoke.py#L366) | Два тестовых BMP, собственные кеши, проверка обновления и отсутствия перезаписи чужой записи. Нужны Qt offscreen, приложение и путь декодирования миниатюр |
| `gui:QUICKVIEW` | [gui-smoke.py:729](../../../scripts/gui-smoke.py#L729) | Синтетическая картинка и Qt offscreen. [Запускатель](../../../scripts/visual/run.py#L84) копирует соседние декодеры при наличии. Результат зависит от доступной изоляции и фактического состава поставки |

Обе GUI-пробы используют [сборку наблюдателя Qt](../../../scripts/visual/build.sh)
через qmake6, moc, pkg-config и c++, затем Python и приложение. Запускатель
задаёт [отдельные HOME и XDG](../../../scripts/gui-smoke.py#L606).
Для проб с инструментами из PATH нужно доверенное окружение. Если хост
запрещает userns или ptrace потомков, следует фиксировать недоступный
стенд и сохранять барьеры. Для `archive-edit` при ревью карты отдельно
подтвердить разрешённость локального UID 0 внутри userns. Этот случай
отличается от полноценной привилегированной службы в госте KVM.
