# Перемещение и сохраняемое завершение источника

## Состояние интеграции

Подключённый `crates/hics-fm-qt/src/move_tree.rs` выполняет журналируемую копию
дерева, проверку покрытия receipts и содержимого через закреплённые дескрипторы,
затем сохраняет исходное дерево в приватном sibling-каталоге для ручной проверки.
Backend и ops зарегистрированы и проверены сборкой/тестами. Успешный claim остаётся
частичным результатом: автоматического purge и безопасного restore пока нет.
REQ-OPS-041 не завершено. Наличие работающего интерфейса истории не заменяет
реальный GUI cross-FS acceptance.

## Почему прежнее удаление было опасно

Проверка количества copy receipts не подтверждает ни соответствие каждому шагу,
ни текущее содержимое источника. Проверка `is_dir()` допускает другой каталог с тем
же путём. Последующий `remove_dir_all` удаляет также добавленные после копирования
файлы. Повторный `stat` перед этим вызовом оставляет гонку проверки и удаления.
Закреплённый FD сам по себе не делает `unlinkat` условным по inode.

Прежние `move_entry.rs::remove_file_entry` / `unlinkat` и `rmdir` после проверки
удалены отдельным срезом: backend возвращает `SourceRetained`, сохраняя источник.
GUI выполняет checked rename через журналируемый engine; при EXDEV каталоги идут
через tree/retirement, одиночный файл — через журналируемую CopyFile без удаления
источника. Счётчик завершённых move не увеличивается, batch останавливается с
частичным отчётом. Подробности и пределы: [MOVE_ENTRY_SAFETY.md](MOVE_ENTRY_SAFETY.md).
Безопасный claim/restore одиночных файлов и crash-матрица всё ещё требуют работы.

## Новый протокол: копия + сохраняемый источник

Ни один новый модуль не удаляет пользовательские данные. Даже проверенный результат
называется `RetainedVerified`, а не завершённым безвозвратным перемещением.

1. Caller передаёт исходную выбранную `LocalIdentity` и общий `OpContext` с отменой.
   Fresh `NoFollow/FORCE_SYNC` наблюдение обязано соответствовать этому выбору.
2. Существующий ограниченный planner и `OperationEngine.copy_tree` копируют дерево.
   Сохраняются фактические per-step receipts; ошибка не означает отката назначения.
3. `retirement_coverage` сопоставляет порядок/тип каждого шага, точный target URI,
   уникальные operation ID, опубликованные идентичности, финализацию каталогов,
   размеры файлов и hardlink topology. Одного количества receipts недостаточно.
4. Backend закрепляет исходный и скопированный корни. Все дочерние компоненты
   открываются относительно FD с `O_NOFOLLOW`; обычные файлы — также `O_NONBLOCK`.
   Проверяются идентичности, полные множества raw-имён каждого каталога, размеры,
   байтовое совпадение файлов и буквальные значения симлинков. Изменение metadata
   во время чтения отменяет проверку. Симлинки не ведут обход наружу; FIFO не читается.
5. Перед захватом источника ops пишет и синхронизирует review-required journal intent
   `Rename(original, quarantine/payload)`. До успешной записи источник не изменяется.
6. Backend создаёт уникальный sibling `.hics-retained-<id>` с правами `0700`, закрепляет
   его FD, записывает `recovery.txt` с canonical URI источника, назначения и payload
   (`0600`, fsync). Захват делается `renameat2(RENAME_NOREPLACE)` через закреплённые
   descriptors исходного parent и quarantine.
7. После захвата root проверяется снова. Проверка содержимого/entry sets повторяется.
   При неожиданном объекте или изменении выполняется попытка no-clobber восстановления
   исходного имени. Занятое имя никогда не заменяется. Если восстановить нельзя,
   объект остаётся в quarantine с явным partial/recovery результатом.
8. Фактическое наблюдение записывается `StepDone` и fsync. Review marker остаётся
   незавершённым до явной проверки человеком; engine приостанавливает новые мутации.
   Пропавший GUI awaiter отменяет работу, но owned supervisor сохраняет permits до
   записи фактического результата; `drain` должен дождаться этой фазы.

`LocalIdentity` не ослабляется: известные birth/mount значения не превращаются в
URI-only fallback. При отсутствии доказательства остаются данные и неопределённый
результат, а не «успешно».

## Результат и восстановление

`MoveTreeOutcome` всегда является **частичным результатом, требующим review**:

- `RetainedVerified`: копия проверена в момент чтения, источник сохранён в quarantine;
- `RestoredChanged`: изменённый/неожиданный захваченный объект возвращён без overwrite;
- `RetainedChanged`: данные сохранены; требуется ручная проверка указанного места.

`MoveTreeFailure` содержит phase, source, target, признак возможных изменений
назначения, optional recovery ID/path и техническую причину. Caller не увеличивает
счётчик полностью завершённых move и не показывает success toast для retained.
После возможного claim требуется обновить исходную папку независимо от done counter.

Recovery использует существующий journal: отдельный marker `Begin`/`StepDone`,
без фиктивного `Commit`. Существующий диалог умеет показать source/target и явное
подтверждение проверки. `retained_source_reviews(offset, limit)` сохраняет видимую историю также
**после review**, чтобы подтверждение не прятало retained данные навсегда.
`restore_retained_source(op, context)` — отдельное явное действие после review:
сейчас fail-closed и всегда отказывает без изменения данных. Generic `Mutation::Rename`
не является безопасным restore. Для реализации нужен отдельный backend primitive:
закрепить оба parent FD, доказать их сохранённые идентичности из manifest, проверить
фактический payload, сделать descriptor-relative `RENAME_NOREPLACE`, затем проверить
захваченный объект и явно сообщить неопределённость. Path-check перед generic rename
этой гарантии не даёт. Никакого purge при replay/review нет.

Требуется подключить список к RecoveryModel/QML. Restore нельзя показывать рабочим действием.
Пока этого нет, recoverable phase не считается законченной пользовательской функцией.
После восстановления пустой private parent/recovery.txt не удаляются автоматически.

## Границы гарантий

Протокол сохраняет данные, а не замораживает ФС. Другой процесс с уже открытым FD
может продолжать запись, а процесс того же UID может вмешиваться в private namespace.
Проверка фиксирует наблюдение, не даёт разрешения на последующий purge. Поэтому
retained данные не удаляются после validate-then-unlink. Родительский namespace,
перемещённый другим процессом, требует ручной проверки пути; операции над источником
остаются descriptor-relative и не переходят по подменённому внешнему alias.

Ресурсы ограничены: 100 000 узлов, 16 MiB суммарных относительных имён, отдельное
перечисление каталога не более 100 000 имён, общий backend pool 8 workers,
фиксированные readback-буферы и проверки отмены между блоками/каталогами. Полный
readback добавляет I/O; пользовательская длительность не измерялась.

## Подключение модулей

1. backend-local/lib.rs: `mod retirement;` и публичные exports
   `RetirementNode, PreparedRetirement, RetirementClaim, RetirementDisposition`.
   Unsafe helper находится в `src/sys/retirement.rs`, подключается узким path module.
2. ops/engine.rs: child module `#[path = "retirement.rs"] mod retirement;`, exports
   `RetirementReview, RetirementExecutionError, RetainedSourceReview, RetainedSourcePage`.
   ops/lib.rs реэкспортирует эти типы, подключает `retirement_coverage` и exports
   `RetirementCoverage, retirement_coverage`.
3. Оркестрация находится в подключённом `move_tree.rs`; сигнатура требует
   `selected: LocalIdentity` и `context: OpContext`, возвращает typed outcome/failure.
4. model.rs захватывает identity вместе с source/target, передаёт общий cancellation,
   отличает completed rename от retained partial, обновляет папку после claim и
   прекращает batch при review-required pause. UI локализует основной текст отдельно
   от технического `detail`, показывает source/target/quarantine и переход к Recovery.
5. Recovery UI сохраняет retained history после acknowledgement и предлагает
   intended и confirmed пути раздельно; restore пока недоступен. Нельзя переводить review в purge.

## Проверки

Интегратор, 28.11.2026: перечисленные backend/ops тесты прошли в составе общего
workspace-прогона (619 libtest PASS; дочерний вывод не считается повторно).
Строгий workspace Clippy прошёл. GUI-пробы обычной и узкой русской компоновки
проверили двухэтапный review, сохранение истории, страницы 50/1, недоступность
перехода при неизвестном payload и переход к подтверждённому raw-byte parent.
Это синтетический журнал с 51 реальным сохранённым payload: проверены неизменность
данных и ровно одна запись acknowledgement. Это **не** actual GUI cross-FS move,
не проверка автоматического restore и не разрешение purge.

Добавлены, но **не запускались автором среза**; сборки и тесты выполняет root:

- backend `retirement_tests.rs`: сохранение всех байтов после claim, root swap точно
  между последней проверкой и rename, занятое исходное имя, новый неплановый файл,
  изменение того же inode, symlink replacement с внешним sentinel, отказ readback,
  отмена до claim, raw-имена/симлинки/hardlinks, parent symlink pivot;
- ops `retirement_coverage_tests.rs`: receipts реальной engine-копии и подложенные
  одинаковые по количеству наборы с duplicate ID, неверным target/inode/порядком,
  потерянной финализацией и неверным размером;
- ops `retirement_tests.rs`: durable review/drop, отсутствие purge после review,
  fail-closed restore даже со свободным исходным именем, сохранение истории, отмена GUI awaiter
  при продолжающейся owned работе/удержании permits.

Ещё необходимы: actual GUI cross-FS copy/retained/review/restore, закрытие окна во всех
фазах, отдельные kill/restart границы журнала, quota/ENOSPC при claim/manifest/fsync,
реальные mount/busy сценарии и матрица ФС. Наличие этих файлов не означает PASS.

## Контракт подтверждённого пути

`RetirementClaim.intended_payload: Uri` и `MoveTreeRecovery.intended_payload` — только
намерение. `payload: Option<Uri>` — наблюдение, полученное через `/proc/self/fd`
закреплённого private parent и свежее доказательство идентичности parent/payload.
Даже confirmed путь не является capability для будущего изменения. При rename parent
путь может отличаться от Begin.target. При невозможности доказательства `None`
остаётся неизвестным; UI не предлагает открыть intended путь как подтверждённые данные.

`run_retirement` принимает worker с результатом `(T, Option<(Uri, LocalIdentity)>)`;
`retained` пишет StepDone.created только из этого confirmed tuple. Нет fallback к
Begin.target. Manifest хранит source-parent и quarantine identity. После восстановления
внутри claim confirmed payload отсутствует. История возвращает `RetainedSourcePage`
с `items` (максимум 200), `total`, `truncated`; каждый item содержит отдельно
`intended_payload: String` и `payload: Option<String>`.
