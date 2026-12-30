# Локальное копирование: одиночный regular-file primitive

Реализация: `hics-fm-vfs/src/copy.rs`, `hics-fm-backend-local/src/copy.rs`. Основание: `07-file-operations.md` §4.2, §5.2–5.3. Это backend API `VfsBackend::copy_file`, **ещё не пользовательская команда копирования**: OperationEngine и журнал подключены; clipboard/QML-команда копирования пока не подключены. Полный scope ТЗ сохраняется.

## Публикация и владение

Источник открывается O_PATH|O_NOFOLLOW, его тип проверяется до открытия содержимого. FIFO/device/symlink не открываются для чтения. Уже закреплённый regular inode переоткрывается через `/proc/self/fd/N`; подмена исходного имени не переключает чтение на другой объект. Known proc/sys/debug/trace/security/cgroup pseudo-files отвергаются: их stat size не является контрактом длины потока.

Назначение: pinned parent FD → `openat(".", O_TMPFILE|O_RDWR|O_CLOEXEC, 0600)` → перенос данных → ftruncate → проверка источника → optional fchown → xattr/ACL → fchmod → optional futimens → optional fsync inode → `linkat` для публикации → optional fsync каталога. O_TMPFILE+linkat — явно разрешённая альтернатива в §5.3 ТЗ и [open(2)](https://man7.org/linux/man-pages/man2/open.2.html). Для непривилегированного пользователя используется документированный `/proc/self/fd/N` с AT_SYMLINK_FOLLOW; флаг относится к нашему proc source, а не целевому имени.

До linkat конечного имени нет. Никакое существующее имя, включая dangling symlink, не заменяется. После ошибки/отмены до публикации закрытие FD освобождает безымянный inode; cleanup не удаляет пользовательские пути. После linkat отмена не маскирует успешную публикацию. Ошибка последующего directory fsync возвращает отдельный `VfsError::Published`, а не ложное «ничего не изменилось». Durability не подтверждается аппаратным power-loss испытанием.

## Перенос данных и метаданные

| Условие | Реализованный путь |
|---|---|
| Reflink явно разрешён, тот же device | FICLONE; capability refusal → transfer fallback |
| Обычные локальные FD | copy_file_range порциями до 1 МиБ |
| CFR unavailable/cross-device/нулевой результат до ожидаемого EOF | sendfile с явными смещениями |
| sendfile unavailable/нулевой результат | positioned read/write, буфер 256 КиБ |
| preserve_sparse | SEEK_DATA/SEEK_HOLE, перенос только extents, ftruncate до logical size |
| sparse discovery unavailable при запросе preservation | явный Unsupported; дыры не материализуются молча |

Каждый цикл проверяет cancellation/deadline; EINTR и short I/O обрабатываются. Отсутствие полного ожидаемого содержимого не публикуется как успех. Размер, mtime и ctime источника сверяются до/после; дополнительно проверяется отсутствие данных за ожидаемым EOF. Это детектор изменений, **не** универсальный атомарный snapshot при конкурентной записи. Whole-file reflink даёт отдельные гарантии [FICLONE](https://man7.org/linux/man-pages/man2/ioctl_ficlonerange.2.html); семантика прочих FS требует расширения capability matrix. Ограничение CFR для дыр описано в [copy_file_range(2)](https://man7.org/linux/man-pages/man2/copy_file_range.2.html).

Options выбираются явно: reflink, sparse, rwx mode, owner, atime/mtime, xattrs, POSIX access ACL, strict durability. Нет неявного user-facing default. `private_data()` — служебная политика private mode 0600, а не обещанный `cp -a` по умолчанию. Preserve mode now carries S_ISUID/S_ISGID when the final uid/gid still match the source. `preserve_owner` attempts `fchown` before xattrs, ACL and the final `fchmod`; EPERM/EACCES is a reported `owner_denied` degradation, not a silent success. If the published owner differs from the source, special bits are removed and `special_bits_cleared` is reported. Sticky is preserved as part of the ordinary mode when `preserve_mode` is requested; it is never dropped by the `0o777` mask. Xattr and ACL are supported on the regular-file path by separate flags. A dedicated capabilities/SELinux policy and full metadata policy are still open; security.capability remains subject to the documented permission warning. Timestamp is preserved with nanoseconds within the filesystem's actual precision.

## Асинхронность и ограничения

Используется существующий shared blocking pool (8 permits), операция и cleanup работают вне UI/runtime thread. Drop future отменяет queued/pre-publication work, но не прерывает уже выполняющийся syscall. Нельзя обещать ≤1 секунды отмены при зависшем mount/fsync/FICLONE. User-facing scheduler с admission/byte credits должен владеть copy jobs при интеграции; standalone primitive не заменяет его.

Нет named-temp fallback для FS без O_TMPFILE; сейчас явный Unsupported. Зависимость от procfs честная: без него нет обхода через непроверенный исходный pathname. Parent FD не даёт полного RESOLVE_BENEATH для будущего рекурсивного дерева: промежуточные компоненты первоначального пути ещё разрешаются обычным open. Raw leaf bytes валидируются существующим EntryName. Receipt содержит logical size, последний использованный transfer method и факт requested/supported sparse preservation; это не identity token для Undo.

Остаются: directory/symlink/special-file policies, именованный temp fallback с доказанным владением, recursion/self-descendant checks, явная политика capabilities/SELinux, полный batch/capability cache, проверки checksum/resume, Undo, directory ownership, FS matrix и нагрузочные SLA. Изолированный успех этого primitive не закрывает эти требования. UI copy/paste и file clipboard уже подключены отдельными подсистемами и описаны в COPY_UI.md и FILE_CLIPBOARD.md.

## Проверки

Actual VFS integration: non-UTF-8 names, multi-MiB contents, mode/timestamps/strict fsync path, CoW/inode independence, existing regular/dangling symlink preservation, sparse 128 МиБ и all-hole файл с проверкой blocks, cancellation/deadline/unsupported metadata/pseudo-source отказ, empty private file, конкурирующие copy с одним полным победителем.

Deterministic unit checkpoints: cancellation перед publication освобождает inode; cancellation после publication возвращает фактический успех; source content change не публикуется; namespace source replacement не переключает inode; concurrent target symlink не затрагивает sentinel; replacement destination parent не перенаправляет запись. Sendfile и buffered paths проверены отдельно на нескольких chunks и short read. Это synthetic fault/race injection, не воспроизведение пользовательского бага. ENOSPC/EIO/fsync faults, настоящие SIGKILL/power loss и все FS пока не испытаны.


## Подключение к OperationEngine

`Mutation::CopyFile { source, target, options }` использует общую очередь 64 outstanding / 4 running и existing per-parent locks. До backend mutation сохраняется durable `op.begin` (`kind: copy`, source/target URI, observed source identity, все policy booleans текущего CopyFileOptions). Бюджет begin/step/terminal резервируется до изменения файлов. Copy policy обязательна только для kind copy; существующие mkdir/rename журналы по-прежнему читаются без этого поля. Это не автоматическая миграция неизвестных версий/форматов.

Движок передаёт наблюдённую source identity как precondition. Local backend сравнивает её со statx(AT_EMPTY_PATH) на закреплённом source FD; подмена имени между preflight и open не переключает операцию незаметно. Если caller уже передал expected_source от своего выбора, engine сначала сверяет его с новым preflight; mismatch отказывает до Begin.

Backend возвращает actual published identity, полученную через собственный output FD. После publication engine независимо проверяет target type/size/identity; copy не использует ошибочную проверку равенства source inode и target inode, предназначенную для rename. Несовпадение оставляет pending/step для manual review, а не commit чужого replacement. Receipt сам по себе не доказывает неизменность файла после завершения и не разрешает Undo/delete.

Успех завершает StepDone + durable Commit с logical bytes (включая holes). Published error при directory fsync всегда Uncertain, даже если errno обычно означает pre-commit отказ; SourceChanged — определённый pre-publication Abort. Owned task завершает журнал после Drop caller. Нормальное завершение использует существующий bounded drain. Файлы неизвестного исхода не удаляются.

Policy сохранена для анализа; автоматический resume по ней ещё не реализован. Transfer method доступен runtime receipt, но пока не записывается отдельным событием. Per-parent locks пока сериализуют соседние jobs; это не batch/fairness/performance acceptance. Полная metadata policy, прогресс и пользовательский сценарий copy/paste остаются открытыми.


## Extended metadata snapshot и libacl

`copy_metadata.rs` считывает requested metadata по открытому source FD до создания output inode: flistxattr/fgetxattr и access ACL через libacl. Набор хранится в owned snapshot, переносится на безымянный output до финального fchmod и futimens/fsync/linkat. Optional fchown выполняется раньше xattr/ACL и финального режима, поэтому chown не снимает уже выставленные специальные биты. ACL применяется перед прочими xattr; повторный source size/mtime/ctime check после применения не допускает публикацию известного изменившегося snapshot. Это не транзакционный snapshot произвольно меняющихся атрибутов.

Ограничения xattr: list до 64 КиБ, value до 64 КиБ, сумма values до 4 МиБ, до 2048 entries; размер проверяется перед value allocation. До трёх попыток при ERANGE, без бесконечного retry на изменяющемся источнике. Значения — binary Vec, имена сохраняют raw bytes, пустые значения не превращаются в отсутствие. Проверяется cancellation. Исчезнувший атрибут и исчерпанный retry при изменении источника дают SourceChanged без publication. Значения не включаются в журнал/диагностику.

Копируются видимые `user.*`, `security.*`, `trusted.*`. [flistxattr](https://man7.org/linux/man-pages/man2/listxattr.2.html) может не показывать недоступные вызывающему атрибуты: полного перечисления скрытых namespace без прав не обещаем. Неизвестные namespace требуют отдельного API и вызывают Unsupported. `system.posix_acl_access/default` никогда не копируются как сырые xattr; отдельный preserve_acl управляет access ACL. Directory/default ACL replication ещё не реализована.

ACL — opaque RAII allocation из `acl_get_fd`, проверка `acl_valid`, применение `acl_set_fd`, освобождение `acl_free`. Собственного бинарного ACL codec нет. Сохраняются named entries и MASK без acl_calc_mask/нормализации. Минимальная source ACL заменяет унаследованную extended ACL назначения, а не оставляет лишний named access. Preserve_acl требует preserve_mode; противоречивая политика отвергается до I/O. Вызовы опираются на [acl_get_fd(3)](https://man7.org/linux/man-pages/man3/acl_get_fd.3.html) и [acl_set_fd(3)](https://man7.org/linux/man-pages/man3/acl_set_fd.3.html).

CopyPolicy сохраняет preserve_acl и preserve_owner отдельно; отсутствующие поля в прежних copy records читаются как false. Тогда эти capability ещё не существовали, старый запрос preserve_xattrs ранее вообще отвергался. Никакой автоматический resume старого намерения не выполняется. Commit warnings также расширены полями owner_denied/special_bits_cleared с serde-default для чтения прежних записей.

По умолчанию metadata preservation строгое: ошибка до publication освобождает unnamed output; ENOTSUP переводится в явный Unsupported. Ownership refusal (`EPERM`/`EACCES`) и удаление SUID/SGID при несовпадении владельца являются явно типизированными предупреждениями. Явный allow_metadata_warnings разрешает перечисленные ниже виды xattr-деградации. Security/trusted attrs пытаются установиться только в рамках существующих прав процесса: полная CAPS/SELinux policy, семантическая проверка capabilities и матрица FS остаются открытыми. Это не готовый default cp-a и не повод объявлять REQ-OPS-024 закрытым.

Сборка проверяет libacl ≥2.3 через pkg-config, библиотека линкуется динамически; проверенная версия окружения 2.4.0. Новых crates для ACL/бинарного парсера нет, уже используемый pkg-config добавлен в build dependencies local backend. Установка системных пакетов не выполнялась.


## Ограниченная деградация и сохранённые предупреждения

`allow_metadata_warnings` по умолчанию false (включая старые journal policies). При true разрешены только: недоступность non-ACL xattrs (ENOTSUP), отказ в чтении/установке `security.selinux` по правам, отказ по правам для `security.capability`. Остальные attribute failures, EIO/ENOSPC/EINVAL, budget limits, cancellation и SourceChanged не превращаются в warning. ACL остаётся строгой: неудачная замена может оставить нежелательный inherited access, поэтому разрешение предупреждений не ослабляет эту проверку. Unknown namespaces по-прежнему требуют dedicated API.

Пять типизированных warning flags дедуплицируют повторные отказы до одного сообщения категории на операцию, без списка значений/имён атрибутов: xattrs, SELinux, capabilities, ownership и снятые special bits. Другие поддерживаемые xattr продолжают применяться после разрешённого отказа. Native data transfer и publication не охвачены обработчиком metadata degradation. Runtime CopyReceipt сохраняет flags; Commit записывает optional structured MetadataWarnings. Empty warnings не записываются. Journal validation требует copy policy с явным allow_metadata_warnings и preserve_xattrs; backend не может молча выдать loss под strict intent — terminal не принимается, результат Uncertain.

RecoveryReport теперь содержит отдельный warnings список committed copies (op/source/target/completed/logical bytes/flags), newest commit first. Эти записи не становятся pending, не требуют Reviewed и не блокируют запуск новых mutations. История не очищается просмотром. CLI `journal ... --json` возвращает warnings; графический журнал показывает отдельные карточки «Скопировано с предупреждениями» с конкретными русскими пояснениями. Это manual journal view, не готовая система live progress/уведомлений копирования. Copy/paste UI по-прежнему отсутствует.

Проверки source/target failures в metadata setter — deterministic fault injection, не настоящая FS без xattr/SELinux denial. Реальный copy engine с controlled warning receipt проверяет durable Commit/reopen/report и отказ strict-intent terminal; actual CLI process читает committed warning без изменения байтов. Полная FS/security matrix и предупреждения реальных удалённых backend ещё не приняты.

## Длинные копии и проверка медленной ФС · 21 декабря 2026

Для повторения нужен собранный hics-fm-app. Каждый каталог результатов должен быть новым и находиться на дисковой ФС. Из корня hics-files в окружении с TMPDIR на диске выполнить

```bash
set -eu
binary="$CARGO_TARGET_DIR/debug/hics-fm-app"
work=$(mktemp -d "$TMPDIR/copy-batch.XXXXXXXX")
python3 -B scripts/test-desktop-progress.py "$binary"
bash qa/folder-state/layout.sh "$binary" "$work/actions" notifications
bash qa/folder-state/layout.sh "$binary" "$work/fallback" slow
bash qa/folder-state/layout.sh "$binary" "$work/load" bench
```

Первая команда запускает реальный интерфейс на частной шине, сравнивает байты и проверяет обновления уведомлений. Вторая проверяет действия и замену цели. Третья задерживает fstatfs для открытого каталога назначения на 12 мс. Порог допуска группового дескриптора равен 5 мс. Нужны маркер инъекции задержки, монотонный счётчик с промежуточным результатом и успешная подтверждённая отмена. Если задержка не сработала, общая приёмка отклонит лог. В остальном используются настоящие локальные файлы. Синтетическая медленная ФС не доказывает поведение при отключении физического диска.

Последняя команда — диагностический прогон 5000 × 4096 байт. Профиль Orthodox, выбор всех файлов в левой панели, F5 и клик по кнопке запуска. Поле wall_ms включает путь от нажатия до наблюдения завершения с опросом раз в 20 мс. Содержимое исходников и копий сверяется с порядковым номером. Предохранитель 300 секунд ограничивает зависание пробы. Он не заменяет бюджет интерфейса 250 мс. Успешный код выхода сам по себе не подтверждает REQ-PERF-172. Для REQ-PERF-171 и 201 требуется отдельное измерение движка на референсном стенде с контролем числа вызовов.

При выполнении условий допуска CopyJob передаёт независимые файлы группами. Для остальных объектов сохраняется обычный путь. Без настройки используется strict. Режим normal для подходящих пакетов и его ограничения описаны в [COPY_DURABILITY.md](COPY_DURABILITY.md). Для конфликтов в CopyDialog доступны пропуск и сохранение обеих версий. Политики замены и слияния в этом маршруте требуют отдельной реализации и проверки восстановления старого содержимого.

## Автоматическая передача группы локальных файлов

При копировании между панелями Group проверяет тип ФС и время ответа fstatfs каталога назначения. Candidates передаёт движку до 64 последовательных независимых обычных файлов не более 1 МиБ каждый. Ограничение для крупных объектов сохраняет индивидуальный прогресс. Для каталога нужен открытый дескриптор, для источников проверяются local, отсутствие известных сетевых монтирований, nlink, идентичность и доступ на чтение с эффективными правами. Проверка доступа предварительная. Движок по-прежнему проверяет объект при открытии и публикации.

Один вызов copy_regular_window принимает максимум 256 МиБ, проверяет имена и отсутствие занятых целей до первой мутации. Внутри формируются отдельные квитанции. Завершение предыдущей копии синхронизируется вместе с намерением следующей. На выходе действует обязательная заключительная синхронизация журнала, см. JOURNAL.md. Пустой результат возвращает управление обычному пути. Непустой соответствует ровно обработанному префиксу, включая возможную ошибку. Контроллер сначала разбирает уже полученные результаты, даже при отмене. Повторять префикс нельзя. Оставшиеся файлы проходят обычные проверки места и конфликтов. Счётчики copyWindows и windowItems отражают непустые вызовы и обработанные элементы, включая ошибочные. Пока вызов выполняется, счётчик завершённых файлов может обновляться рывками.

Проверки script:grouped-copy и script:slow-copy используют одинаковый набор из 401 файла. На быстром поддерживаемом диске первая требует 7 вызовов, при задержке fstatfs 12 мс вторая требует нуля групповых элементов. Обе сверяют Undo по диску. Это проверка выбора пути, не норматив скорости.

### Ограничения NFS при сохранении метаданных (REQ-META-127)

На EPERM/EACCES при fchown или записи допустимо пропускаемого xattr движок проверяет тип ФС по открытому получателю. Для NFS вместе с причиной потери метаданных сохраняется nfs_server_denied. Старые журналы читаются с false. В подробностях отчёта nfsServerDenied добавляет ограничение сервера. Поиск по NFS находит такие строки. Конкретную политику экспорта по errno установить нельзя. Строгий отказ остаётся ошибкой.

Воспроизведение из hics-files на Arch с KVM и установленным гостевым ядром:

    HICS_FM_TEST_GUEST_RELEASE=7.4.0-3-cachyos HICS_NFS_SQUASH=1 bash scripts/test-mounted-network.sh

Гость экспортирует каталог по loopback с root_squash. Проверяются байты и владелец через серверную ФС, оба флага предупреждения, неизменность запрещённого xattr. Отдельная проба REPORT вызывает форматирование на синтетических строках, без полного пути от монтирования до Qt.

Стадия `script:nfs-squash` проверяет клиент NFSv4.2 и сервер ext4 в
одном госте без внешнего сетевого интерфейса. В Qt через свойства файла
меняются метка, поле, рейтинг и комментарий. При каждом отказе проверяются
код 8, видимость и точный текст причины на русском. Четыре кадра сохраняются
отдельно. После каждой попытки сервер заново читает четыре исходных атрибута
и контрольный user.other. Два запуска CLI обязаны вернуть разные идентификаторы
операций и одну причину отказа. Строгая копия проверяется отдельно для
user.hics-test, user.xdg.tags и user.hics.comment.

Для редактирования POSIX ACL важен именно отказ записи. Неподдерживаемая
операция и отказ чтения не доказывают ограничение сервера. При EPERM или
EACCES после set/remove применяется та же классификация по дескриптору,
что при копировании. В свойствах сохраняется различие с локальным отказом
в доступе. Проверка ACL использует расширение NFSv3 в том же госте.
Привилегированный редактор владельца исключает NFS ещё до изменения прав
через trustedMount. При копировании владельца действует другой помощник.

## 28 декабря · Предварительная проверка группового Undo

В e0dafa19 и 8893f8ea журнал проверяет лимит от 1 до 10 000 объектов
до разбиения группы. Публичный вход уже проверял число объектов. В самом
журнале проверка лимита на последней части могла оказаться слишком поздней.
При обходе URI теперь учитывается отмена до передачи группы в журнал.
Общее множество целей обнаруживает дубликат и между частями. Порядок
записей задаёт исходный вектор. Перед первой записью проверяется объём
всех сериализованных строк с учётом экранирования и перевода строки.

Для REQ-OPS-132 и PERF-172 запускать
`cargo test --locked --offline -p hics-fm-ops --lib multipart_undo_`.
Нужны два результата. Для 10 001 разных целей журнал должен остаться
пустым. При повторе цели или переполнении в хвосте не должно быть префикса,
а допустимая группа после открытия журнала должна совпасть с исходной.
Барьер синхронизации не ослаблен. Тесты очереди не заменяют измерение
5000 файлов и прогоны на FAT и NTFS. [Методика](audits/PERF-facb53ec.md).

### Упорядоченная публикация подготовленных файлов F5

После записи намерений и полного обновления исходных идентичностей
copy_regular_window может запросить VfsBackend::stage_window. По умолчанию
бэкенд отказывается без мутаций. Локальный путь рассчитан на 32–256 файлов
не более 64 КиБ каждый. Он исключает строгий режим, портал, прямую запись
и отдельный наблюдатель прогресса одного файла. Сохраняется групповой
прогресс F5. При отсутствии четырёх свободных допусков используется прежний
путь. Одновременно процесс допускает одну четвёрку исполнителей. Каждый
держит собственное разрешение локального пула до выхода, включая зависшее
наблюдение имени. Ожидание публикации не занимает рабочий поток Tokio.

Спекулятивная подготовка ограничена анонимным O_TMPFILE. Отказ ФС от
анонимного файла возвращает обычную обработку. Реальные ошибки ввода-вывода
передаются движку. Первая обработка запроса из очереди внутри engine.run
разрешает публикацию одного объекта под блокировками каталогов. Заново
проверяются маршрут, идентичность источника по имени, содержимое открытого
объекта и каталог назначения. После разрешения повтор мутации запрещён.
Сохраняются отдельный таймаут наблюдения имени и исходная фиксация
StepDone/Commit. Следующий запрос получает разрешение только после успеха
предыдущего. Отказ закрывает каналы остатка и отменяет подготовку, в том
числе ожидающую снятия паузы. Видимый префикс обрабатывает обычный барьер
журнала. Измерения приведены в BATCH_COPY_MEASUREMENTS.md, серия f5506.

В расширенном окне normal диспетчер Qt запускает только предварительные
проверки readable_copy_window попарно. У каждой остаются максимум 64 файла,
исходный дедлайн и общий семафор PROBES на два допуска. Результаты соединяются
в порядке выбора независимо от времени завершения. При отказе любой пробы
всё окно возвращается обычному маршруту до передачи в движок. Одиночная
проба, включая строгий режим, выполняется последовательно. Журналирование,
повторная проверка каждого файла и публикация следуют после общего допуска.

В ограниченном окне normal поток подготовки удерживает LocalRoot до
выхода из своей очереди. Это дескриптор корня процесса, полученный через
openat2 с O_PATH и O_DIRECTORY. При неудаче остаётся обычное открытие
корня для каждой проверки. Ни каталог источника, ни разрешённый ранее
маршрут не заменяют новую проверку. До подготовки и после получения
разрешения на публикацию route_at заново проверяет таблицу монтирований,
проходит все компоненты от корня с BENEATH, NO_MAGICLINKS и NO_SYMLINKS
и проверяет монтирование по каждому полученному дескриптору. Сверка
источника, проверка каталога непосредственно перед linkat и чтение
опубликованного имени сохраняются.
