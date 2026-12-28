# Статический аудит 31 пробы backend-local

Срез `9a60edbd76241f427cc25859242eff0bafdf7226` из [диагностики inventory](OWNERSHIP-INVENTORY.md).
Проверены определения функций и связанные участки исходников. Пробы не запускались.
Изменений карты привилегий, матриц и реестра нет.

**30 проб допускают обычный UID по исходникам.** В этих сценариях не обнаружен
запуск внешней программы или требование дополнительных полномочий. Две пробы
проверяют только данные в памяти. Остальные 28 используют собственные временные
объекты, в ряде случаев с доступом к метаданным корня процесса и procfs.
Для изоляции нужен доверенный дисковый TMPDIR. Исключение по расположению
фикстуры отмечено в таблице. Проверки AF_UNIX зависят от длины пути,
а наблюдение inotify расходует квоту UID.

**Одна проба требует отдельного рассмотрения.** В
[ancestry.rs](../../../crates/hics-fm-backend-local/src/ancestry.rs#L211)
запускается `unshare --user --map-root-user --mount --propagation private`
и затем этот же бинарник с точным фильтром. Для монтирования и отсоединения
нужны права в новом пространстве имён. Прав root хоста по коду не требуется.
При запрете пользовательских пространств имён проба завершится ошибкой.
Для отдельной проверки нужен доверенный PATH и исходно отсутствующая
переменная `HICS_FM_ANCESTRY_PARENT_NS`. Она выбирает дочернюю ветвь,
где проверяется только отличие текущего пространства монтирования от
переданного значения. Для общего запуска не подставлять эту переменную
и не предоставлять права монтирования в пространстве хоста.

В [hardlink.rs](../../../crates/hics-fm-backend-local/src/hardlink.rs#L97)
ветвь с `linkat(AT_EMPTY_PATH)` при ENOENT, EINVAL или EOPNOTSUPP
переходит к [linkat через procfs](../../../crates/hics-fm-backend-local/src/namespace.rs#L324).
Тест работает с собственным файлом. Неподдерживаемая конфигурация procfs
или ФС может заблокировать сценарий. Выдавать capabilities хоста для него
не требуется.

## Точные имена и места определения

К каждому имени в таблице добавляется префикс `rust:hics-fm-backend-local:`.

| Имя после префикса | Исходник | Действия и границы |
|---|---|---|
| `ancestry::tests::confined_trace_rejects_replaced_and_redirected_components` | [src/ancestry.rs:303](../../../crates/hics-fm-backend-local/src/ancestry.rs#L303) | Подмена каталога, симлинк и компонент `..` внутри временного дерева. |
| `ancestry::tests::only_process_root_can_end_the_parent_walk` | [src/ancestry.rs:273](../../../crates/hics-fm-backend-local/src/ancestry.rs#L273) | Читает метаданные корня процесса `/`. Другой идентификатор монтирования моделируется. |
| `ancestry::tests::rename_rejects_detached_mount` | [src/ancestry.rs:201](../../../crates/hics-fm-backend-local/src/ancestry.rs#L201) | Отдельный режим. Внешний `unshare`, повторный запуск тестового бинарника, настоящий bind-mount и MNT_DETACH в дочернем пространстве имён. |
| `ancestry::tests::reparented_ancestor_changes_chain_even_with_same_leaf_and_depth` | [src/ancestry.rs:342](../../../crates/hics-fm-backend-local/src/ancestry.rs#L342) | Перенос предка между двумя временными каталогами при закреплённом листе. |
| `copy::source_check::tests::copy_size_probe_rejects_magic_parent_and_keeps_link_leaf` | [src/copy/source_check.rs:150](../../../crates/hics-fm-backend-local/src/copy/source_check.rs#L150) | Висячая ссылка во временном каталоге и отрицательная проверка через собственный `/proc/thread-self/fd`. |
| `copy_metadata::tests::default_acl_rejects_lossy_or_incomplete_attributes` | [src/copy_metadata.rs:541](../../../crates/hics-fm-backend-local/src/copy_metadata.rs#L541) | Проверка сериализованных ACL в памяти без записи xattr. |
| `hardlink::tests::pinned_inode_is_linked_when_source_path_is_replaced_after_final_check` | [src/hardlink.rs:139](../../../crates/hics-fm-backend-local/src/hardlink.rs#L139) | Создаёт жёсткую ссылку на собственный файл. При отказах совместимости есть ветка публикации через procfs. |
| `hardlink::tests::rechecks_target_parent_and_refuses_dangling_link` | [src/hardlink.rs:181](../../../crates/hics-fm-backend-local/src/hardlink.rs#L181) | Перестановка каталогов и висячая ссылка в [собственной фикстуре](../../../crates/hics-fm-backend-local/src/lib.rs#L309). Проверяется отказ публикации. |
| `metadata::tests::socket_acl_uses_pinned_mode_without_opening_for_io` | [src/metadata.rs:213](../../../crates/hics-fm-backend-local/src/metadata.rs#L213) | Файловый сокет AF_UNIX во временном каталоге, чтение проекции прав. |
| `mime::source::mime_cache_bounds_and_redirects` | [src/mime/source.rs:109](../../../crates/hics-fm-backend-local/src/mime/source.rs#L109) | Временный файл длиной `CACHE_LIMIT + 1` через set_len и отказ на ссылке procfs. |
| `mime::source::mime_probe_refuses_substitution_and_retains_parent` | [src/mime/source.rs:88](../../../crates/hics-fm-backend-local/src/mime/source.rs#L88) | Повторное открытие и чтение временного файла после замены родителя и листа. |
| `namespace::observation::tests::rooted_ascent_clamps_links_and_rejects_replaced_leaf` | [src/namespace/observation.rs:214](../../../crates/hics-fm-backend-local/src/namespace/observation.rs#L214) | Ссылка с абсолютной целью и подъёмом через `..` разрешается относительно тестового fd. |
| `namespace::tests::navigation_relaxes_only_on_boundary_with_shared_retry_budget` | [src/namespace.rs:703](../../../crates/hics-fm-backend-local/src/namespace.rs#L703) | Моделирует ошибки и повторные вызовы в памяти. |
| `namespace::tests::proc_directory_belongs_to_the_worker_and_rejects_stale_ownership` | [src/namespace.rs:465](../../../crates/hics-fm-backend-local/src/namespace.rs#L465) | Подмена сохранённого идентификатора процесса в памяти. Проверяется отказ для своего procfs без fork. |
| `namespace::tests::redirected_navigation_follows_raw_chains_and_refuses_magic_or_stale_parents` | [src/namespace.rs:763](../../../crates/hics-fm-backend-local/src/namespace.rs#L763) | Ссылки, циклы, удаление и повторное создание тестовой папки. Отказ на ссылке к `/proc/self/fd/0`. |
| `namespace::tests::regular_pin_requires_numeric_magic_link` | [src/namespace.rs:530](../../../crates/hics-fm-backend-local/src/namespace.rs#L530) | Удаляет свой открытый файл и проверяет повторное открытие по номеру fd. |
| `namespace::tests::reopen_rejects_same_inode_with_mismatched_mount` | [src/namespace.rs:518](../../../crates/hics-fm-backend-local/src/namespace.rs#L518) | Меняет ожидаемый идентификатор монтирования только в памяти. |
| `namespace::tests::root_entry_preserves_raw_absolute_chains_and_creation_flags` | [src/namespace.rs:629](../../../crates/hics-fm-backend-local/src/namespace.rs#L629) | Создаёт собственный файл через цепочку ссылок, проверяет флаги открытия и метаданные `///`. |
| `namespace::tests::root_entry_rejects_redirected_magic_and_deep_links` | [src/namespace.rs:667](../../../crates/hics-fm-backend-local/src/namespace.rs#L667) | Проверяет предел глубины ссылок и отказ при переходе в procfs. |
| `namespace::tests::sibling_navigation_is_metadata_only_and_never_escapes_anchored_scans` | [src/namespace.rs:729](../../../crates/hics-fm-backend-local/src/namespace.rs#L729) | Проверяет ограничение перехода к соседу в том же временном дереве и дескриптор только для метаданных. |
| `permission_edit::tests::socket_swap_is_rejected_before_io_open` | [src/permission_edit.rs:322](../../../crates/hics-fm-backend-local/src/permission_edit.rs#L322) | Переименовывает файл, подставляет сокет AF_UNIX и проверяет неизменность прав. |
| `thumbnail_io::tests::invalid_cache_suffix_cannot_create_a_prefix` | [src/thumbnail_io.rs:379](../../../crates/hics-fm-backend-local/src/thumbnail_io.rs#L379) | Проверяет отсутствие побочного создания папок при неверном суффиксе временного кэша. |
| `trash::location::tests::shared_trash_creation_stays_on_authorized_parent` | [src/trash/location.rs:752](../../../crates/hics-fm-backend-local/src/trash/location.rs#L752) | Устанавливает sticky bit на своём временном каталоге и создаёт структуру корзины для текущего UID. |
| `trash::publish::claim_probes_and_rollback_stay_with_the_original_pair` | [src/trash/publish.rs:201](../../../crates/hics-fm-backend-local/src/trash/publish.rs#L201) | Резервирование имени и удаление созданной записи при откате в собственной временной корзине. |
| `trash::publish::nested_trash_detection_propagates_unresolvable_info` | [src/trash/publish.rs:248](../../../crates/hics-fm-backend-local/src/trash/publish.rs#L248) | Создаёт и удаляет циклическую ссылку в имитации корзины. |
| `trash::tests::info_bounds::receipt_rechecks_contents_and_refuses_redirected_info` | [src/trash.rs:1303](../../../crates/hics-fm-backend-local/src/trash.rs#L1303) | Меняет содержимое тестовой квитанции и подставляет ссылку. [Фикстура](../../../crates/hics-fm-backend-local/src/trash.rs#L1206) выбирает отдельный подкаталог `/var/tmp/dpfm` независимо от TMPDIR. |
| `trash_mount_facts_follow_normal_links_but_refuse_magic_parents` | [tests/trash_safety.rs:607](../../../crates/hics-fm-backend-local/tests/trash_safety.rs#L607) | Интеграционный тест. Получает метаданные монтирования `/proc/version`, создаёт макет корзины и отвергает переход по fd. |
| `volume::tests::volume_probe_rejects_redirect_before_scratch_creation` | [src/volume.rs:201](../../../crates/hics-fm-backend-local/src/volume.rs#L201) | Проверяет отказ на ссылке до создания служебного каталога на тестовом томе. |
| `watch::tests::budget_uses_one_pinned_directory_and_rejects_redirects` | [src/watch.rs:682](../../../crates/hics-fm-backend-local/src/watch.rs#L682) | Лимиты inotify имитируются файлами временного каталога. Системные параметры не изменяются. |
| `watch::tests::registration_observes_pinned_directory_after_name_replacement` | [src/watch.rs:439](../../../crates/hics-fm-backend-local/src/watch.rs#L439) | Создаёт экземпляр inotify и ставит наблюдение на временный каталог через собственный procfs. Нужна свободная квота UID. |
| `watch::tests::root_watch_distinguishes_user_alias_from_kernel_magic_link` | [src/watch.rs:469](../../../crates/hics-fm-backend-local/src/watch.rs#L469) | Проверяет закрепление временной папки и отказ на ссылке procfs без регистрации наблюдения. |
