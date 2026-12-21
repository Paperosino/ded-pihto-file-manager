# Журнал операций: реализованная основа

Код: `crates/hics-fm-ops/src/journal.rs`. Основание: `docs/spec/07-file-operations.md` §5.10 и `04-architecture.md` §3.9. Хранение подключено к созданию папки, одиночному переименованию и regular-file copy через начальный OperationEngine. Undo и полный priority scheduler ещё не реализованы. Начальный диалог ручного review доступен через кнопку «Журнал операций».

## События и состояние

Версия записи — 1, формат — JSONL. Общие поля: `v`, `op` (ULID), `ts` (новый Event формирует UTC RFC3339 с миллисекундами), `k`.

| Событие | Поля | Переход |
|---|---|---|
| `op.begin` | `kind` = `mkdir`/`rename`/`copy`, optional `copy` policy (mandatory для copy), `source`, `target`, optional `observed` source identity | отсутствует → Pending |
| `step.done` | `step`, `created`, `tmp`, optional `observed` target identity | Pending → Pending |
| `op.commit` | `items`, `bytes`, optional structured `warnings` | Pending → Committed |
| `op.abort` | `reason` | Pending → Aborted |
| `op.reviewed` | — | unresolved Pending/Aborted with steps → Reviewed |

Повторный begin, событие без begin, повторный terminal и не возрастающие номера шагов отклоняются до записи. URI проверяются через существующий local Uri; percent-encoded URI сохраняют не-UTF-8 байты. Номер шага относится к своей операции, записи разных операций могут чередоваться. Abort не доказывает rollback: побочные эффекты могли уже произойти.

Идентификаторы используют [ulid 1.2.1](https://docs.rs/ulid/1.2.1/ulid/struct.Ulid.html), `from_parts`, OS entropy через уже имеющийся getrandom 0.3.4. Не обещается монотонность при переводе системных часов. Default features ulid отключены; canonical serde adapter использует parser/formatter библиотеки. Штатная ulid serde feature без std не собирается в этой закреплённой версии, поэтому она не включена; сторонние исходники не патчились и rand не добавлялся. Прямая serde dependency активировала существующий workspace pin 1.0.219: Cargo.lock приведён к нему вместо прежнего transitive 1.0.229.

## Границы записи

Begin/Commit/Abort/Reviewed делают `write_all` и `File::sync_all` перед успешным возвратом. StepDone записывается без отдельного sync; ближайшая граница синхронизирует предшествующие шаги. Новый файл создаётся через pinned parent FD, `openat(O_CREAT|O_EXCL)` и mode 0600 с учётом umask; каталог синхронизируется после появления файла и при каждом повторном открытии (включая повтор после ошибки первого directory sync). Синхронизация файла отдельно не гарантирует сохранение directory entry — нужен также sync каталога ([fsync(2)](https://man7.org/linux/man-pages/man2/fsync.2.html)). Caller обязан предоставить существующий parent; создание и долговечность его предков — ответственность будущей интеграции.

Любая ошибка write или sync переводит экземпляр writer в Poisoned. Последующие append запрещены. Ошибка после записи commit может означать неопределённую долговечность; нельзя трактовать её как «файловая операция не происходила» или автоматически делать rollback.

`Journal` — блокирующий API. Open/replay/append/sync нельзя вызывать в UI/render thread. Async admission, отмена и ownership реализованы начальным OperationEngine (`engine.rs`); Journal I/O выполняется через spawn_blocking, не на Qt thread.

## Повреждение и восстановление

Replay реконструирует Pending/Committed/Aborted/Reviewed и последовательность валидных событий. Незавершённый хвост без newline сохраняется побайтно; writer блокирует append с TornTail. Даже синтаксически полный JSON без newline не считается записанной границей. Целая повреждённая строка, неподдерживаемая версия/вид события и невалидный переход закрывают writer с ошибкой. Ничего автоматически не отрезается и не «исправляется».

Recovery пока не удаляет пользовательские или временные файлы. Сам факт `created`/`tmp` в записи не является доказательством владения объектом. До cleanup/undo необходимы identity/provenance checks, поддержка неопределённого исхода syscall и отдельный reconciliation workflow. Нельзя удалять произвольный путь только потому, что он перечислен в журнале.

## Защита и пределы

Один nonblocking exclusive flock на открытый файл действует до закрытия FD. Это advisory lock с семантикой open-file description; особенности NFS/CIFS требуют отдельной проверки ([flock(2)](https://man7.org/linux/man-pages/man2/flock.2.html)). Private parent должен принадлежать текущему euid и не разрешать group/other write. Final parent и файл не следуют symlink. Файл обязан быть regular, owned by euid, без group/other access и с nlink=1; FIFO/device не становятся writer. O_NONBLOCK исключает ожидание открытия FIFO; O_NOCTTY не позволяет открыть controlling terminal.

Пределы сегмента составляют 64 МиБ, 64 КиБ на запись, 100 000 событий и 500 операций. При резервировании новой операции журнал вытесняет независимые завершённые операции без предупреждений старше 30 дней. При достижении 500 операций он освобождает место за счёт самой ранней подходящей завершённой операции. История незавершённых операций, отказов с выполненными шагами, групповых отмен, сохранённых исходников и предупреждений не вытесняется. Если подходящих записей нет или исчерпан лимит байтов либо событий, возвращается Capacity. Срок проверяется при резервировании, фонового удаления при простое нет.

## Проверено и не проверено

Реальная временная ФС: reopen/replay состояний; каждый байтовый префикс оборванного commit; отказ без изменения существующих байтов; lock contention; небезопасные mode/hardlink/symlink/parent; неверные переходы/пределы/версия. Write failure инъецируется read-only FD, boundary sync failure после успешного write — pipe FD. Проверяется Poisoned и отсутствие ложного success.

Это не испытание отключением питания, не kill -9 тест полного приложения и не матрица всех ФС. Системный sync API вызван и проверены ошибки; аппаратная долговечность не измерялась. Создание/rename приложения используют journal. GUI smoke читает реальный файл после выхода процесса и проверяет begin/step/terminal, source/target observations и отсутствие pending. Остальные ещё не реализованные виды mutations этим покрытием не объявляются готовыми.

## Начальный OperationEngine и Qt-интеграция

`OperationEngine::execute(Mutation, OpContext)` поддерживает mkdir и NoReplace rename. Допускаются до 64 outstanding requests и 4 running jobs. Перед mutation берётся per-parent очередь; ключ пока canonical URI string, а не persistent filesystem identity, поэтому aliases/different symlink routes не объединяются. Registry использует Weak и очищает неиспользуемые записи. FIFO admission — основа, не обещание полного priority/fairness/per-backend/byte-credit scheduler.

После source stat (для rename) writer резервирует три события и worst-case байтовый бюджет begin/step/terminal, включая identity и ограниченную причину abort. Резерв исключён из доступного места других writers; нельзя заполнить журнал чужими events между begin и commit. Begin синхронизируется до namespace syscall. При успехе выполняется NoFollow observation независимым post-commit контекстом, затем step.done/commit. Rename сверяет before/after observed identity. Metadata/query/log failure после commit становится Uncertain и оставляет журнал для reconciliation; это не «отменено». Неопределённые backend errors, например EIO, также не превращаются в ложный Abort. Known native pre-commit cancellation/deadline и определённые local refusal errno завершаются Abort; семантика неизвестных/удалённых FS требует отдельной capability/error matrix.

`observed` — dev major/minor, inode и optional birth timestamp. Это доказательство наблюдения, не универсальное доказательство владения: внешняя подмена между syscall и stat остаётся возможной; UI snapshot source inode пока не привязан к авторизации rename. Undo/cleanup нельзя строить только на строке URI или одном таком наблюдении. Глобальный CacheInvalidator для всех моделей ещё отсутствует: текущий UI перечитывает свой parent после подтверждённого результата.

Выполнение после admission принадлежит движку. Drop caller отменяет pre-commit контекст, но не бросает задачу после изменения ФС: task дописывает реальный terminal result. При нормальном выходе Qt уничтожает модели, отменяет их контексты, затем main дожидается engine drain в общем бюджете 2 секунды и ограничивает shutdown runtime оставшимся временем. Это configured grace, не измеренная SLA для зависшего kernel I/O и не реализованный SIGTERM/session protocol.

Процесс разделяет один lazily opened engine. Путь: `$XDG_STATE_HOME/hics-fm/undo.jsonl`, fallback `$HOME/.local/state/hics-fm/undo.jsonl`; создаются private parents. Инициализация происходит при первом изменении, а не при старте просмотра. Pending/torn/corrupt history блокирует новое изменение, сохраняя данные; UI показывает причину в поле. Второй независимый process не получает writer lock и не меняет ФС. Single-instance IPC/multi-process operation broker пока отсутствуют.

Перед заменой журнал сверяет исходные JSONL-записи с памятью и сохраняет оставшиеся строки без повторной сериализации. Временный файл создаётся в том же открытом каталоге через /proc/self/fd, блокируется до публикации и синхронизируется. После атомарной замены синхронизируется каталог. Ошибка последней синхронизации блокирует запись до повторного открытия. Проверка имени после flock исключает позднее открытие старого inode. Протокол предполагает соблюдение advisory lock другими писателями. Не удаляйте журнал для обхода Capacity.

Tests engine: реальные mkdir/rename/conflict; durable begin виден backend до syscall; отказ caller после commit всё равно заканчивается commit; failure observation и EIO после реального изменения дают Pending/Uncertain; restart не игнорирует Pending; capacity/pre-cancel/pre-deadline не меняют ФС; четыре running jobs и 60 queued requests дают Busy для следующего; dropped queued requests не создают files. GUI pending/corrupt fixtures доказывают отказ до mutation с неизменными journal bytes. Полный аппаратный power-loss/kill -9/session shutdown и все FS не проверены.


## Явное подтверждение неопределённого результата

`hics-fm-cli journal /absolute/path/undo.jsonl --json` возвращает pending entries и offset оборванного хвоста. Просмотр открывает существующий файл O_RDONLY с shared nonblocking flock, проверяет безопасность пути/файла и не создаёт журнал или каталоги. Query работает с owner-only mode 0400; блокировка активным writer возвращает ошибку. Отчёт содержит source/target, время, наблюдённые identities и число завершённых шагов, но не выполняет stat перечисленных объектов.

После самостоятельной проверки пользователь может явно вызвать `hics-fm-cli journal /absolute/path/undo.jsonl --json --ack-reviewed ULID`. Только выбранная unresolved запись получает durable `op.reviewed`; прежние байты не переписываются. Это подтверждение ознакомления, а не проверенный Commit, rollback или основание для Undo. Повторное подтверждение Reviewed не добавляет событие. Committed, обычный Abort без шагов и неизвестный ID не принимаются. Corrupt/torn журнал не ремонтируется и не допускает подтверждение.

Async API движка `recovery_entries` / `acknowledge_reviewed` использует общую ограниченную admission queue. Подтверждение ждёт освобождения всех running slots и снимает pause только после последней unresolved записи. Отмена до записи не меняет журнал; начавшийся durable append завершается независимо от Drop caller. Графический `RecoveryDialog` подключён через отдельный async `RecoveryModel`. Просмотр не создаёт журнал; выбранный ID подтверждается вторым нажатием после пояснения. Диалог использует HICS palette/font/radii/effects transitions, закрывается снаружи и по Escape, возвращает фокус и блокирует shortcuts навигации окна. Это ручной review, не автоматическая проверка файлов или rollback.

Проверки: readonly descriptor отказывает append/sync; реальные CLI subprocess query/ack; отсутствие создания missing log и ремонта corrupt/torn; сохранение prefix, файлов и symlink; два uncertain actual mkdir, частичное подтверждение с сохранением pause и полное снятие pause; последующая реальная GUI mutation после CLI ack. Это не проверка содержимого неопределённых объектов и не power-loss испытание.


## Копирование через движок

Begin copy записывает source observation и полную explicit policy (`CopyPolicy`), Commit — фактический logical byte count. Runtime receipt дополнительно несёт опубликованную backend FD identity; post-stat target обязан совпасть по type/size/identity, тогда как source/target inode при copy должны быть разными. Source preflight identity передаётся backend как precondition; legacy mkdir/rename форматы остаются читаемыми. Подробности и ограничения — [COPY.md](COPY.md). Policy не включает непереносимый mount ID: observed source dev/ino/birth хранятся отдельно; автоматический resume/Undo из этих наблюдений не разрешён.

CopyPolicy дополнена отдельным preserve_acl (serde default false для предыдущих записей). Requested xattrs и POSIX access ACL теперь переносятся локальным backend; это не меняет commit/recovery границы. Остальные ограничения см. COPY.md.


Commit copy может содержать до трёх deduplicated metadata warning flags. Они допустимы только при explicit copy policy allow_metadata_warnings + preserve_xattrs и nonempty flags. Completed warning entries доступны отдельным списком report.warnings в CLI/GUI; состояние остаётся Committed, Reviewed к нему не применяется. Старые records без flags читаются без деградации. Limits/reservation включают fixed-size warning object в существующий terminal budget, дополнительных events на каждый атрибут нет.

## Создание пустого файла

`create_file` — отдельный kind, source=null, policy `create_file` хранит mode,
expected_parent/expected_mount и strict_durability. Begin записывается до
O_EXCL, затем StepDone и Commit(items=1,bytes=0). Policy обязательна только для
этого kind; прежние записи без поля читаются как раньше. В Rust optional policy
упакована в Box для ограничения размера enum, JSON от этого не меняется.

Backend возвращает identity созданного FD; поздний stat target должен совпасть
по type/size=0/identity. Ошибка после публикации — Published/Uncertain, а не
обещание отсутствия файла. Begin-only и step-durable crash windows требуют
review без удаления, автоматического повтора или присвоения чужого объекта.
Receipt.created_file — наблюдение для UI, не разрешение удаления/Undo.
Undo этой операции пока не реализован. См. [CREATE_FILE_2026_11_30.md](CREATE_FILE_2026_11_30.md).

## Групповая отмена больших копий · REQ-OPS-082

При успешном завершении копирования CopyJob собирает URI и идентичность только созданных объектов. Маленькая группа по-прежнему записывается единым событием `copy.batch`. Если список не помещается с запасом на заголовок, движок делит его по размеру сериализованных элементов на последовательные `copy.part` с общим идентификатором, номером от нуля и общим числом частей. Лимиты остались прежними, 64 КиБ на строку, 64 МиБ на сегмент и до 10 000 целей группы. Прежде чем писать, проверяем бюджет событий и байтов. Последняя часть синхронизирует всю последовательность. Неполная группа в конце не даёт разрешения на удаление. Перестановка, пропущенная начальная часть и дубли целей отвергаются. Чтение старого формата сохранено. Старым бинарникам новый тип события неизвестен, обратную совместимость при откате приложения не обещаем.

Перед первым удалением движок в рабочем потоке повторно проверяет все цели без перехода по финальной ссылке. Глубокие пути удаляются первыми. Обычная операция DeletePermanent по-прежнему отказывается удалять каталог. Для пустого каталога отдельный вызов rmdir_checked повторно проверяет тип и идентичность и использует unlinkat с AT_REMOVEDIR. Рекурсивного удаления по имени нет. Посторонний файл внутри не удаляется. Групповая отмена не атомарна. Ошибка после начала отмены может оставить часть объектов удалёнными. На Linux сохраняется окно между последней проверкой имени и unlinkat. Переиспользование того же inode с изменившимся содержимым не отслеживается по хешу. При ошибке отчёт сообщает об остановке, а при невозможности сохранить группу предупреждает об отсутствии отмены.

При переполнении истории из 500 операций раньше для каждой ротации повторно декодировались все строки JSON. Писатель хранит снимок точных байтов до 2 МиБ и при ротации сравнивает его с прочитанным журналом. При несовпадении отказывается заменять файл. Для более крупных сегментов сохранена прежняя проверка декодированием. Перезапись оставшихся строк и барьеры долговечности сохранены. Это не реализация группового ввода-вывода или режима normal.

Проверки включают тесты модуля engine::copy_batch_undo, retention_refuses_same_length_external_edit и реальный сценарий `bash qa/folder-state/layout.sh "$CARGO_TARGET_DIR/debug/hics-fm-app" "$D/new-notifications" notifications` на частной шине. Вариант undo сравнивает 401 файл до подтверждения и обе папки после. Вариант replaced меняет объект после показа подтверждения и проверяет отказ и сохранность обоих файлов. Длинные пробы gui-smoke.py проверяют каждую сохранённую пару устройства и inode по содержимому назначения даже для файлов, операции которых уже вытеснены из истории.

## Ротация при групповом копировании

prepare_copy_slots заранее освобождает до 64 мест только при точном соответствии всех операций заполненного журнала упорядоченным ID текущего задания и чистым тройкам Begin/Step/Commit. Совпадения числа записей недостаточно. Для удаления префикса сверяются исходные байты, оставшийся суффикс переносится без повторной сериализации. Смешанные истории используют штатную ротацию.

Если окно остановлено досрочно, на диске временно может остаться меньше 500 пофайловых операций. Контроллер хранит квитанции до записи общей группы Undo. При аварийном завершении до этой записи полное восстановление группы не гарантируется. Предварительная ротация не отменяет синхронизацию каждой операции.
