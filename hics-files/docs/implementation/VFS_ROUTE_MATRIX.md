# REQ-VFS-105 и REQ-VFS-107. Исполнители

Срез 3f7640ae с изменениями locality и local_routes. Основание — 01-competitive-analysis.md, строки 1092 и 1094, research/facts.md F-08. Строки объединяют операции с одним механизмом исполнения. Таймаут ожидания ответа сам по себе не доказывает остановку системного вызова.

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
| ArchiveBackend list/stat/open_read/open_stream_source | внешний контейнер может лежать на NFS, открытие в процессе | нет принудительной остановки open | namespace.rs, lib.rs:224, нужен зависший том |
| SearchBackend list, saved query, Scope | чтение .hicsquery и открытие корня до проверки типа ФС в процессе, возможна блокировка | нет остановки начатого syscall, stat синтетический | backend.rs:77, saved.rs:123, scope.rs:24 |
| GVFS mounts/stat/list | внешний демон, возможна задержка | 30 с либо раньше по контексту, drop запроса, демон общий и не убивается | GVFS_DBUS.md, 30,152 с и повторное открытие |
| GIO connect, MTP/FUSE open | потенциально зависающий GLib в blocking | 30/4 с, GCancellable, нет kill для loop_.run/query_info | RUNTIME_CANCELLATION.md, не подтверждён возврат двух слотов при игнорировании отмены |
| GOA получение учётных записей | D-Bus в процессе | вызовы 3/5 с с отменой, bus_get_sync без доказанного предела и kill | storage/src/goa.rs |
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
| MTP | attach и обмен 4 с, discovery в blocking | camera 1 с до kill, export 4 с и kill_on_drop, discovery без kill, test-mtp-batch.sh |
| FUSE bridge | дочерний процесс, ready 5 с, lookup/read 4/19 с | отдельный токен, wait 2 с затем kill, test-bridge.sh |

## Цена локального помещения

На одном стенде три последовательных замера без трассировщика, 100 файлов по 4 байта, собственные временные каталоги. Только цикл trash_checked, без стоимости Qt и журнала. До изменения 1 030 416, 1 066 593, 1 065 072 мкс. После изменения 587 940, 594 095, 580 448 мкс. Отдельная трасса до изменения показала 100 запусков trash-put и по одному inspect, read-acl и list. После изменения только exec самого примера. Пример проверяет исчезновение источников, байты объектов и исходные имена по квитанциям. Приёмка требует один execve/execveat на весь пример. Время под strace с этими замерами не сравнивается.
