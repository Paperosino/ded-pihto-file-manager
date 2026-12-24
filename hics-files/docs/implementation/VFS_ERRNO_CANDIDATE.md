# REQ-VFS-086 — кандидат типизированного отказа EROFS

База исходников `6cd8d4e`; срез применяется после кандидатов TEST-103, VFS-013, META-102, ENG-037/039. Реестр и исторический журнал не меняются. Нативный EROFS, полученный в `from_io`/`from_write`, становится `ReadOnly { uri, source }`, исходный `io::Error` остаётся доступен через `Error::source`. Код и перевод `vfs.EROFS` не путаются с immutable, append-only или квотой. Старый `Io{EROFS}` по-прежнему распознаётся в UI, если иной backend вернул его напрямую. EROFS после публикации остаётся `Published`, не обещанием отсутствия изменений. Движок журнала не считает явно отклонённую мутацию неопределённым результатом.

## Проверки на стенде Rust 1.85

* Red/green `diagnostics::tests::read_only_error_keeps_native_errno_and_distinct_category`: до изменения `vfs.io` вместо `vfs.EROFS`, после — URI, errno, локализуемый тип и приоритет Published. 4/4 diagnostics.
* 13/13 `permission_edit::`, включая реальные изменения режима, замену пути, ELOOP и отказ O_PATH. `cargo check` обоих существующих примеров `volume_access` и `removal_guest` успешно; они теперь строго ожидают ReadOnly с нужным URI и EROFS. Это компиляция, не прохождение fixture read-only mount.
* `cargo test -p hics-fm-ops --test engine read_only_refusal_aborts_without_observation_or_recovery -- --exact` — PASS. EROFS подставлен на границе мутации в VFS; стат наблюдения и журнал реальны. Каталог не создан, ровно Begin→Abort, список recovery пуст. Не выдавать инъекцию за readonly mount.
* Clippy `--lib -- -D warnings` для hics-fm-vfs, hics-fm-backend-local, hics-fm-ops — PASS. Qt runtime и настоящая изолированная read-only mount-проба ещё не приняты. `Readonly` UI test должен быть исполнен на полном SDK; контроль старого `Io{EROFS}` оставлен.

## §12 — оставшиеся границы

| Случай | Что наблюдается в текущем коде | Что ещё не доказано |
|---|---|---|
| umount и umount -l | `mounts::VolumeWatch::detached`; специальные UI пути stale/disconnected; тип `Unmounted` отсутствует | реальная потеря тома в ходе открытого потока, сброс кэшей и запрет новых операций |
| ENOSPC и EDQUOT | `from_write` даёт NoSpace с quota, URI, source и неизвестным needed; тест capacity_context_preserves_source_and_publication и copy capacity fixture | полный перечень всех путей записи, реальная квота/диск |
| EACCES в рекурсии | `PermissionDenied`, tally.skipped у локального обхода размера | все рекурсивные операции и фактический результат skipped |
| ELOOP | остаётся Io с исходным errno; локальные descriptor guards | реальная цепочка >40 и отображение UI |
| ENAMETOOLONG компонента/пути | `name_limit` уже считывает реальный `_PC_NAME_MAX`, UI preflight получает `max_name_bytes`; общий отказ пока Io | тип NameTooLong с известным пределом, отличать слишком длинный путь без придуманного максимума, все пути мутаций |
| raw имена/newline/% | EntryName хранит байты, URI percent; проект имеет регрессии URI | полный лог-формат и интерфейс не перезапускались |
| ENOENT между getdents/statx | `observe_entries` отбрасывает vanished leaf, `NotFound` mapping | счётчик и все бэкенды |
| 5 млн | потоковые батчи | заявленный RSS и отмена на реальном объёме |
| ESTALE | Io с errno, Qt модель имеет ветвь stale | NFS fixture и восстановление |
| FAT timestamps | отдельные правила отображения относятся к метаданным | реальные FAT mount и TIME_LOCAL |
| EROFS | этот кандидат; отдельные локализованные маршруты для trash/ACL/chmod/create; журнал отказа проверен | настоящая readonly mount и Qt runtime |
| EPERM immutable/append | отдельные варианты `Immutable`, `AppendOnly` | границы поддерживаемых native flags и всех операций |
| DT_UNKNOWN / statx | локальный fallback | отдельный стенд старого ядра/ФС |
| inotify ENOSPC | `watch::fallback` распознаёт ENOSPC и переключает на polling; прежний контроль в критериях | независимая текущая проверка на лимите ядра |
| EEXIST | raw Io используется для conflict UI, `renameat2` no-replace | требуется согласованная типизация WouldOverwrite, в том числе vfat; не менять без всех потребителей |
| rename открытого каталога | watcher/модель имеют отдельные маршруты | Rescan, `(dev,ino)` и открытая вкладка |
| mnt_id | `UNIQUE_MOUNT_MASK`, `mount_id_unique` | настоящий mount ID reuse/переполнение |

Ни эта таблица, ни локальные PASS не закрывают REQ-VFS-086: исходы, ещё не проверенные на актуальном стенде, остаются partial.

## Кандидат NameTooLong — реальный предел компонента, а не число символов

Ранее `name_limit` уже измерял `_PC_NAME_MAX`, но при нативном отказе `mkdir` возвращался общий `vfs.io`; red-first реального 256-байтного имени на локальном ext4 это воспроизвёл. `NameTooLong { uri, max, source }` распознаёт ENAMETOOLONG; общий путь оставляет `max=None`, не приписывая предел компонента к ошибке целого пути. `leaf_error` уточняет предел только если `fpathconf` закреплённого каталога известен и байты имени реально превышают его. Другие нативные ошибки записи сохраняют прежнюю классификацию, включая NoSpace и ReadOnly; Published по-прежнему имеет приоритет после публикации. UI использует уже существующий код `entry_name_too_long` с длиной и измеренным пределом в байтах; неопределённый предел оставляет общую подсказку.

`getconf NAME_MAX` на том же дисковом mount = 255. Тест `name_limit_matches_the_last_accepted_component` на Rust 1.85 и реальном локальном backend проходит: 255-байтные ASCII/многобайтовые положительные контроли, независимый нативный `fs::write` отказывает 256 байтам, 5 маршрутов (mkdir, checked mkdir, create file, rename, copy) × оба вида 256-байтного имени возвращают точный target URI, `max=255`, исходный ENAMETOOLONG. Исходные байты `ok`, количество записей каталога 3 остаются неизменными после всех отказов. 5/5 диагностики, Clippy трёх затронутых Rust библиотек `-D warnings` и check-requirements PASS. Qt 6.12.1 actual C++ translation dispatcher на новых en/ru/qps QM возвращает «Имя слишком длинное для этой папки (256 байт, не более 255 байт).»; штатная проверка каталогов проходит. Это не испытание живого интерфейса и не весь §12. Проверка полного длинного пути, прочих файловых систем и всех иных бэкендов ещё остаётся.
