# Привилегии 39 проб архивов, хранилища, поиска, журнала и VFS

Статический срез на `9a60edbd76241f427cc25859242eff0bafdf7226` из [диагностической разницы 94 проб](OWNERSHIP-INVENTORY.md). Оба исторических переезда учтены только при вычислении разницы. Для каждого имени найдена одна функция в указанном пакете. Нумерация строк относится к этой ревизии.

**Все 39 проб по исходникам рассчитаны на обычного пользователя.** У 38 нет явного запуска сторонней программы в проверенных ветвях, одна вызывает `7z`. Не обнаружено необходимости выдавать root, capabilities, доступ к системным службам или настоящему SFTP-серверу. Условие для файловых проб — собственный временный каталог на дисковой Linux ФС. Реестр, карту и исторические матрицы этот отчёт не меняет. Сборку, проверку списка libtest и исполнение проб в этом аудите не проводили.

## Границы классификации

- В [архивном модуле](../../../crates/hics-fm-backend-archive/src/archive_worker.rs#L52) отдельный декодер требует регистрации `archive_process`. В рассматриваемых тестах регистрации нет. Подтверждение по ветвям [ZIP](../../../crates/hics-fm-backend-archive/src/index.rs#L284), [TAR](../../../crates/hics-fm-backend-archive/src/tar_index.rs#L126) и [legacy](../../../crates/hics-fm-backend-archive/src/archive_worker.rs#L368). Вывод не распространяется на приложение с зарегистрированным `bwrap`.
- Для [интеграционной пробы ZIP](../../../crates/hics-fm-backend-archive/tests/extraction.rs#L74) важен доверенный PATH. Запускается `7z` с собственным набором данных и тестовым вводом по stdin. [Промежуточный файл](../../../crates/hics-fm-backend-archive/src/archive_worker.rs#L20) создаётся непосредственно в `/var/tmp`, отдельно от TMPDIR. Если требуется строгая изоляция корня временных файлов, запускать эту пробу на выделенном стенде.
- [Проверки аренды](../../../crates/hics-fm-vfs/src/mounts/lease.rs#L201) используют локальные каталоги, маркеры и блокировки. Реального монтирования, `fusermount3` и доступа к устройству FUSE в этих функциях нет. [Передача](../../../crates/hics-fm-storage/src/native/transfer.rs#L87) проверяется на локальных дескрипторах. [Публикация](../../../crates/hics-fm-vfs/src/resolution.rs#L90) учитывает отказ `AT_EMPTY_PATH` через procfs. Нужны совместимая ФС и доступ к собственным fd, а не выдача CAP_DAC_READ_SEARCH.
- Пять проверок [known_hosts](../../../crates/hics-fm-storage/src/native/auth.rs#L75) требуют включённой возможности `native-sftp`. Фикстуры формируются внутри временных каталогов. SSH-агент и пользовательский `~/.ssh` не требуются.
- При дальнейшем сравнении имён проверять отдельно интеграционные цели `extraction`, `archive_stream`, `journal` и библиотеки. В [поиске](../../../crates/hics-fm-search/src/recovery.rs#L216) важно точное совпадение имени. Запуск всего модуля захватит соседний тест с дочерним процессом.

## hics-fm-backend-archive · 17

| Идентификатор | Источник | Наблюдение |
|---|---|---|
| `rust:hics-fm-backend-archive:archive_worker::member_tests::bounded_credential_channel` | [archive_worker.rs:694](../../../crates/hics-fm-backend-archive/src/archive_worker.rs#L694) | Синтетический поток в памяти, пустой ввод и граница размера. Доступа к хранилищу учётных данных нет. |
| `rust:hics-fm-backend-archive:archive_worker::member_tests::deflate_worker_limits_reads_to_the_requested_member` | [archive_worker.rs:704](../../../crates/hics-fm-backend-archive/src/archive_worker.rs#L704) | Локальный временный файл и библиотека flate2. Проверяются размеры и границы диапазона. |
| `rust:hics-fm-backend-archive:archive_worker::member_tests::member_pipe_accepts_only_read_only_owned_input` | [archive_worker.rs:668](../../../crates/hics-fm-backend-archive/src/archive_worker.rs#L668) | Файлы стенда и O_PATH. MemberPipe не начинает чтение, отсутствие дочернего процесса проверяется явно. |
| `rust:hics-fm-backend-archive:drag::tests::drag_drop_stays_with_renamed_parent_and_refuses_substituted_offer` | [drag.rs:197](../../../crates/hics-fm-backend-archive/src/drag.rs#L197) | Переименование каталога предложения и очистка при drop в пределах tempdir. Проверяется сохранность замены. |
| `rust:hics-fm-backend-archive:drag::tests::retained_drag_expires_without_following_external_links` | [drag.rs:224](../../../crates/hics-fm-backend-archive/src/drag.rs#L224) | Симлинк на соседний файл стенда, изменение mtime и очистка истёкшего предложения. |
| `rust:hics-fm-backend-archive:edit::compact::tests::rewrite_preserves_payload_and_rejects_mismatched_names` | [compact.rs:259](../../../crates/hics-fm-backend-archive/src/edit/compact.rs#L259) | Локальная перезапись ZIP, повреждение локального имени и контроль отсутствия остатка .part. |
| `rust:hics-fm-backend-archive:edit::compact::tests::zip64_fields_and_end_record` | [compact.rs:295](../../../crates/hics-fm-backend-archive/src/edit/compact.rs#L295) | В памяти моделируются большие размеры ZIP64. Во временный файл пишется короткая конечная запись. |
| `rust:hics-fm-backend-archive:index::wire::tests::rejects_forged_zip_index` | [wire.rs:197](../../../crates/hics-fm-backend-archive/src/index/wire.rs#L197) | Кодирование и повреждение индекса ZIP в памяти, включая недопустимый компонент пути. |
| `rust:hics-fm-backend-archive:legacy_zip_preflight_checks_all_members_before_publication` | [extraction.rs:67](../../../crates/hics-fm-backend-archive/tests/extraction.rs#L67) | **Внешний процесс 7z** для собственного тестового ZIP. Проверка планирования и извлечения синтетических данных. Учитывать отдельный файл в /var/tmp. |
| `rust:hics-fm-backend-archive:mount_runtime::tests::release_refuses_a_replaced_or_linked_marker` | [mount_runtime.rs:119](../../../crates/hics-fm-backend-archive/src/mount_runtime.rs#L119) | Замена маркера одноимённым файлом или симлинком. Проверяется отказ очистки чужой записи. |
| `rust:hics-fm-backend-archive:mount_runtime::tests::release_removes_only_empty_mount_and_matching_marker` | [mount_runtime.rs:90](../../../crates/hics-fm-backend-archive/src/mount_runtime.rs#L90) | Блокировка flock, непустой каталог, затем удаление пустого каталога и своего маркера. |
| `rust:hics-fm-backend-archive:namespace::tests::archive_entry_and_publication_are_confined` | [namespace.rs:115](../../../crates/hics-fm-backend-archive/src/namespace.rs#L115) | Попытки пройти по симлинку, выйти за пределы каталога и занять существующее имя. Все цели в tempdir. |
| `rust:hics-fm-backend-archive:namespace::tests::decoder_pin_survives_replacement_without_sharing_access` | [namespace.rs:90](../../../crates/hics-fm-backend-archive/src/namespace.rs#L90) | Удержание удалённого файла, раздельные курсоры только для чтения и отказ записи. Нужен procfs. |
| `rust:hics-fm-backend-archive:protected::tests::encrypted_ranges_require_exact_sizes_and_crc` | [protected.rs:219](../../../crates/hics-fm-backend-archive/src/protected.rs#L219) | Проверка длины и CRC на коротких последовательностях в памяти, без запуска архиватора. |
| `rust:hics-fm-backend-archive:recovery::tests::rejects_forged_salvage_offsets` | [recovery.rs:193](../../../crates/hics-fm-backend-archive/src/recovery.rs#L193) | Синтетические смещения восстановления и проверка сигнатуры в памяти. |
| `rust:hics-fm-backend-archive:stream_rejects_redirected_ancestor_even_when_it_still_names_the_pinned_inode` | [archive_stream.rs:842](../../../crates/hics-fm-backend-archive/tests/archive_stream.rs#L842) | TAR создан Rust-кодом. Подмена родителя симлинком при чтении или завершении проверяет ESTALE. |
| `rust:hics-fm-backend-archive:tar_index::tests::rejects_forged_tar_index` | [tar_index.rs:214](../../../crates/hics-fm-backend-archive/src/tar_index.rs#L214) | Разбор и повреждение индекса TAR в памяти с библиотекой tar. |

## hics-fm-storage · 13

| Идентификатор | Источник | Наблюдение |
|---|---|---|
| `rust:hics-fm-storage:native::auth::hosts::tests::host_file_rejects_redirected_ancestors_oversize_and_invalid_reads` | [hosts.rs:349](../../../crates/hics-fm-storage/src/native/auth/hosts.rs#L349) | Отказ при симлинке в родителе, превышении размера и недопустимом содержимом локального known_hosts. |
| `rust:hics-fm-storage:native::auth::hosts::tests::host_file_swaps_and_concurrent_creation_never_receive_an_append` | [hosts.rs:323](../../../crates/hics-fm-storage/src/native/auth/hosts.rs#L323) | Создание, замена файла, симлинк и жёсткая ссылка внутри стенда. Проверяется отказ дописывания. |
| `rust:hics-fm-storage:native::auth::hosts::tests::host_priority_read_only_fallback_and_persistent_nonstandard_port` | [hosts.rs:295](../../../crates/hics-fm-storage/src/native/auth/hosts.rs#L295) | Искусственные .ssh и каталог приложения в tempdir. Роль порта в выборе записи, режим 0600. |
| `rust:hics-fm-storage:native::auth::hosts::tests::pinned_lookup_matches_openssh_hashes_aliases_and_multiple_keys` | [hosts.rs:248](../../../crates/hics-fm-storage/src/native/auth/hosts.rs#L248) | Локальный поиск по подготовленной записи и псевдонимам. ssh-keygen упомянут только в комментарии. |
| `rust:hics-fm-storage:native::auth::hosts::tests::unreadable_or_invalid_trust_records_never_offer_first_use` | [hosts.rs:271](../../../crates/hics-fm-storage/src/native/auth/hosts.rs#L271) | Синтетические некорректные записи и открытый только для записи файл. Отказ без исправления списка доверия. |
| `rust:hics-fm-storage:native::bridge::tests::lease::pinned_cleanup_ignores_replaced_runtime_and_mount` | [bridge.rs:297](../../../crates/hics-fm-storage/src/native/bridge.rs#L297) | Замена временного каталога и папки с арендой. Очистка маркера под блокировкой. |
| `rust:hics-fm-storage:native::bridge::tests::lease::sweep_refuses_redirects_and_preserves_creation_collisions` | [bridge.rs:325](../../../crates/hics-fm-storage/src/native/bridge.rs#L325) | Симлинк на второй временный каталог, коллизия имени и отказ удаления подменённого маркера. |
| `rust:hics-fm-storage:native::transfer::destination::local_tests::download_confines_publication_and_keeps_existing_names` | [destination.rs:77](../../../crates/hics-fm-storage/src/native/transfer/destination.rs#L77) | Публикация временного файла в том же каталоге, конфликт имени и подмена каталога. Нужна поддержка ссылок. |
| `rust:hics-fm-storage:native::transfer::destination::local_tests::upload_cursors_remain_independent_after_replacement` | [destination.rs:108](../../../crates/hics-fm-storage/src/native/transfer/destination.rs#L108) | Два независимых курсора локального файла после подмены пути. Чтение через procfs. |
| `rust:hics-fm-storage:native::transfer::positioned::tests::bounded_put_rejects_short_source` | [positioned.rs:58](../../../crates/hics-fm-storage/src/native/transfer/positioned.rs#L58) | Асинхронное чтение ограниченного локального файла. Проверка короткого и нулевого ввода. |
| `rust:hics-fm-storage:native::transfer::positioned::tests::concurrent_puts_ignore_shared_cursor_and_replacement` | [positioned.rs:37](../../../crates/hics-fm-storage/src/native/transfer/positioned.rs#L37) | Параллельное позиционное чтение исходного файла после замены записи. Сеть не используется. |
| `rust:hics-fm-storage:native::transfer::snapshot::snapshot_tests::dav_body_is_anonymous_before_first_write_after_cache_swap` | [snapshot.rs:36](../../../crates/hics-fm-storage/src/native/transfer/snapshot.rs#L36) | Анонимный снимок DAV на локальном диске после замены каталога. O_TMPFILE либо создание и немедленный unlink. |
| `rust:hics-fm-storage:places::tests::place_writes_and_removal_stay_with_locked_directories` | [places.rs:413](../../../crates/hics-fm-storage/src/places.rs#L413) | Файл профилей и кеш временного Store. Адрес SFTP и тип agent служат данными, проверяется локальное сохранение и удаление. |

## hics-fm-search · 6

| Идентификатор | Источник | Наблюдение |
|---|---|---|
| `rust:hics-fm-search:durable::directory::catalog_writes_and_mappings_survive_slot_replacement` | [directory.rs:172](../../../crates/hics-fm-search/src/durable/directory.rs#L172) | Локальный индекс, отображение прежнего файла и атомарная запись после подмены слота. |
| `rust:hics-fm-search:durable::slot::tests::catalog_retirement_refuses_alias_and_stays_with_locked_parent` | [slot.rs:150](../../../crates/hics-fm-search/src/durable/slot.rs#L150) | Очистка каталога старого поколения под блокировкой с проверкой симлинков. |
| `rust:hics-fm-search:durable::tests::quota_recovery_and_purge_stay_with_owner_after_cache_swap` | [durable.rs:839](../../../crates/hics-fm-search/src/durable.rs#L839) | Индексирование каталогов стенда, лимиты кеша и очистка старого поколения. Квота прикладная, системные квоты не меняются. |
| `rust:hics-fm-search:recent::record::tests::history_merge_survives_directory_swap_without_touching_replacement` | [record.rs:101](../../../crates/hics-fm-search/src/recent/record.rs#L101) | Объединение истории и отказ при подмене каталога. URI служат данными истории. |
| `rust:hics-fm-search:recent::tests::recent_reveal_checks_pinned_target_but_reports_symlink_identity` | [recent.rs:183](../../../crates/hics-fm-search/src/recent.rs#L183) | Симлинк на файл стенда, затем битая ссылка и проверка отказа для /proc/self/fd/0. Ввод стенда лучше закрыть через /dev/null. |
| `rust:hics-fm-search:recovery::tests::replay_acknowledgement_stays_with_original_generation` | [recovery.rs:216](../../../crates/hics-fm-search/src/recovery.rs#L216) | Подтверждение повтора после замены каталога. Соседний тест с перезапуском процесса сюда не входит. |

## hics-fm-ops · 2

| Идентификатор | Источник | Наблюдение |
|---|---|---|
| `rust:hics-fm-ops:journal::retention::tests::rotation_keeps_directory_and_rejects_replaced_leaf` | [retention.rs:426](../../../crates/hics-fm-ops/src/journal/retention.rs#L426) | Ротация и блокировка локального журнала после замены родителя и файла, включая имя с невалидным UTF-8. |
| `rust:hics-fm-ops:retention_expires_completed_history_but_rejects_replaced_file` | [journal.rs:457](../../../crates/hics-fm-ops/tests/journal.rs#L457) | Ограничение истории и замена undo.jsonl внутри стенда. Пути /tmp в событии являются строками журнала. |

## hics-fm-vfs · 1

| Идентификатор | Источник | Наблюдение |
|---|---|---|
| `rust:hics-fm-vfs:resolution::tests::three_retries_only_for_unstable_resolution` | [resolution.rs:168](../../../crates/hics-fm-vfs/src/resolution.rs#L168) | Моделирование кодов ошибок замыканием в памяти, проверка количества повторов. |
