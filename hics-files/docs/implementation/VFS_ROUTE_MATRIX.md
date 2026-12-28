# REQ-VFS-105 и REQ-VFS-107. Исполнители

Срез 090bbff9 с изменениями ArchiveBackend, SearchBackend, GIO и GOA. Основание — 01-competitive-analysis.md, строки 1092 и 1094, research/facts.md F-08. Строки объединяют операции с одним механизмом исполнения. Таймаут ожидания ответа сам по себе не доказывает остановку системного вызова.

Обозначения для таблицы. Л — локальный доверенный том, не классифицирован как неограниченно блокирующий, внутрипроцессный пул с OpContext, без принудительного убийства потока. И — возможна неограниченная блокировка, отдельный mounted_read, отмена по контексту или сбросу запроса, SIGKILL и сбор процесса. Для D-state сигнал не гарантирует немедленного выхода из ядра. Срок bounded — до 10 с с учётом более раннего deadline. М — проверки qa/mounted-mkdir/run.sh и MOUNT_PROBE_WORKER.md. Для мутаций после разрешения публикации остановка не означает отката.

| Вход | Риск и исполнитель | Срок и остановка | Свидетельство или конкретный пробел |
|---|---|---|---|
| LocalBackend list, stat, open_read, чтение диапазона | Л или И по тому | первая порция 5 с, stat 4 с, чтение bounded | MOUNT_PROBE_WORKER, NFS, FUSE |
| stat_siblings | Л, удалённый быстрый путь отклоняется | контекст, без убийства | metadata.rs |
| mkdir, create_file_checked, rename, rmdir, unlink, hard_link, copy_symlink | Л или И | обмен с исполнителем 10 с, отмена контекстом | М, в том числе проверка журнала |
| copy_file и перенос через копию | Л или И | transfer.rs 10 с без активности, отмена и остановка И | М |
| sync_directory, check_tree_destination, filesystem_space, set_directory_metadata, set_mode, set_acl_checked | Л или И | directory::dispatch и space::query bounded, links и access через обмен мутации 10 с | М, sync_directory.rs, ancestry.rs, directory_metadata.rs, acl_edit.rs |
| trash_checked, resolve_trashed, restore_trash_checked, purge_trash_checked | Л или И, учитываются каталоги корзины | bounded для receipt, протокол мутации для записи | М, local_routes измеряет помещение |
| panel_entries, panel_size | Л для проверенных корней, И для смешанных томов | bounded | recycled_view.rs, М |
| inspect_file, access_acl, чтение пользовательских полей | Л или И с учётом профиля | bounded, у Qt общий срок свойств 5 с | properties.rs, М |
| PropertiesModel.edit_annotation → OperationEngine.edit_metadata / edit_mounted_metadata | Л при локальном объекте и кэше, иначе процесс с приватным сокетом | общий срок 10 с, токен, остановка по pidfd, отдельный сбор процесса. Родитель проверяет идентичность и журналирует Begin до разрешения изменения | mounted_annotation и qa/mounted-mkdir/annotation.py, отдельные проверки журнала и xattr |
| ArchiveBackend list/stat/open_read/open_stream_source | Л для известной локальной цепочки монтирования, иначе отдельная группа процессов, 2 места | 30 с на запрос, read_next и finish либо более ранний срок. Токен, SIGKILL группе и kill_on_drop | mounted_container, cf261. Реальный ZIP и re-exec, синтетическая таблица, остановленный дочерний stat, контроль EOF. Регрессия VFS-086 устранена до интеграции, сохранены ENAMETOOLONG, EROFS, read_rar, solid_over_limit |
| SearchBackend list, Qt load_portable | .hicsquery и файл боковой панели через LocalBackend.open_read и read_at, Л или И. stat виртуальный | 10 с на всё чтение с момента запроса, включая очередь, токен, SIGKILL для И | cf260 и cf263, mounted_query, зависший getattr на FUSE, затем открытие локального файла. cf249, четыре теста backend |
| Scope::select | только локальные корни поиска. Проверка цепочки по cached_plan до openat2, ссылки раскрываются через закреплённые дескрипторы по компонентам | отказ до обращения к неподдерживаемой ФС, нет сетевого исполнителя | scope/admission.rs, cf251 и cf263. Реальный FUSE, прямой путь и ссылка отклонены без getattr, затем контрольный stat создал маркер |
| GVFS mounts/stat/list | внешний демон, возможна задержка | 30 с либо раньше по контексту, drop запроса, демон общий и не убивается | GVFS_DBUS.md, 30,152 с и повторное открытие |
| GIO connect, NFS fallback, cloud, MTP/FUSE open | потенциально зависающий GLib в процессе gio_worker | 30 с, MTP 4 с, FUSE 4 с на открытие, Cancellable, pidfd SIGKILL, сбор процесса | cf257, gio_mount_acceptance. Настоящий вход, отдельный имитатор диалога и зависания. Проверены отмена и повторный доступ к двум слотам |
| GOA получение учётных записей и EnsureCredentials | асинхронный клиент внешнего D-Bus на выделенном GLib-контексте | 3/5 с с очередью, подключением и ответом, drop GioFuture с отменой запроса. Внешняя служба остаётся жива | cf251, остановленный AUTH, EOF и возврат 4 слотов. cf257, scripts/test-goa.py на закрытой шине. Локальное сопоставление URI из Variant в blocking, его задача не убивается |
| UDisks2 list/mount/unmount/eject, automount | отдельная служба | 5/25 с, общий 30 с, auto 35 с, отмена ожидания, нет убийства службы | storage/src/lib.rs, automount.rs |
| Проверка доступности NFS, FUSE и готовых точек | возможна блокировка, отдельный процесс | 30 с, FUSE 4 с, отмена, kill и wait | shares/isolated.rs, MOUNT_PROBE_WORKER.md |

StorageModel::remote_task задаёт для последующих строк общий предел 30 с на Login, Forget, Visit, PickerStep, Camera и 300 с на Transfer (включая prepare, preview, bridge, releaseBridge, скачивание, импорт и мутации) и SendCamera. Медленный открытый Browser удваивает сроки. until_leave прекращает ожидание, токен отсекает поздний результат. Допуск begin_storage и intent.finish вне этого таймера. Сеть может перестать отвечать у каждого провайдера.

| Провайдер | Исполнение и пределы | Принудительное прекращение и доказательства |
|---|---|---|
| FTP/FTPS | DNS и dial по 10 с, control 10/20 с | shutdown сокетов, поток не убивается, leave.rs и ftp_cancel.rs |
| SMB | Python, connect 10 с, receive 12/24 с, отдельная ветка 40 с | kill_on_drop, leave.rs, smb-interrupt.py |
| S3 | HTTP connect 5/10 с, запрос 30/60 с, list 10 с | select, drop HTTP, синхронный parser не убивается, leave.rs, ranges.rs, s3_race |
| SFTP | session 10/20 с, запись блока 8/16 с | закрытие соединения, без убийства потока, sftp_acceptance READDIR/READ |
| DAV(S) | connect 8/16 с, HTTP 20/40 с, quota 3 с | drop HTTP, ожидание parser 10 с без kill, leave.rs, dav_acceptance |
| MTP | чтение ID_MTP_DEVICE и busnum/devnum из локальных udev/sysfs в camera::present. Обмен USB через hics-fm-mtp, attach и обмен 4 с | camera 1 с до kill, export 4 с и kill_on_drop, test-mtp-batch.sh. Для локального перечисления см. mtp.rs:18–37, проверка исходников |
| FUSE bridge | дочерний процесс, ready 5 с, lookup/read 4/19 с | отдельный токен, wait 2 с затем kill, test-bridge.sh |

## Цена локального помещения

На одном стенде три последовательных замера без трассировщика, 100 файлов по 4 байта, собственные временные каталоги. Только цикл trash_checked, без стоимости Qt и журнала. До изменения 1 030 416, 1 066 593, 1 065 072 мкс. После изменения 587 940, 594 095, 580 448 мкс. Отдельная трасса до изменения показала 100 запусков trash-put и по одному inspect, read-acl и list. После изменения только exec самого примера. Пример проверяет исчезновение источников, байты объектов и исходные имена по квитанциям. Приёмка требует один execve/execveat на весь пример. Время под strace с этими замерами не сравнивается.

### Блочный FUSE

Для mountinfo и проверки открытого объекта один критерий `mounts::is_fuse`.
Типы fuse, fuse.*, fuseblk и fuseblk.* зависят от пользовательского демона.
Для открытия действует тот же изолированный маршрут mounted_read, ограничения
времени, отмена и завершение, что для FUSE выше. Признак блочного устройства
не исключает зависания. cf270 проверяет remote_thumbnail_policy с вложенным
локальным томом и filesystem_magic_resolves_known_types_and_rejects_unknown_values
с отрицательными fusectl, fuseblk2, ext4. Это проверка классификации по типу,
отдельный реальный NTFS-3G не монтировался.
