# «Копировать в каталог»: интерфейс и текущие границы

Команда «Копировать в…» доступна на панели и в контекстном меню выделения. Это реальная операция через тот же process-shared OperationEngine, что mkdir/rename; clipboard/Paste она не заменяет и нативную clipboard interoperability не объявляет принятой.

## Пользовательский сценарий

1. Выделить файлы и открыть команду. Фиксируется ordered snapshot выбранных видимых raw URI и observed LocalIdentity, не display names. Подробности и границы — COPY_SOURCE_SNAPSHOT.md.
2. Выбрать существующий каталог мышью в отдельном browser, кнопками вверх/home, либо ввести абсолютный путь/file URI и нажать «Копировать». Неподтверждённый текст пути используется именно как введённая цель; поздний ответ listing не стирает новый draft.
   В browser доступна команда «Создать папку здесь». Она создаёт реальный каталог через тот же durable mkdir engine и после подтверждения/relisting входит в него. Имя вводится с поддержкой IME; Enter подтверждает, Escape отменяет ввод, сохраняя открытым диалог копирования. Ошибки имени/прав/конфликтов остаются рядом с полем. Во время создания навигация и Copy недоступны. Неподтверждённый draft пути сначала нужно открыть кнопкой «Перейти»: папка создаётся только в фактически открытом каталоге. Закрытие диалога не удаляет уже созданную папку.
3. Preflight и передача выполняются вне UI thread. После stat источников запрашивается filesystem space назначения; для regular files и файлов внутри подготовленных деревьев считается сумма логических размеров с округлением каждого файла до allocation fragment (повторные hardlink names внутри дерева дают консервативную избыточную оценку). Доступное пользователю место и оценка показываются точными десятичными строками u128. При недостатке, неизвестном размере либо ошибке запроса запись ещё не начинается: требуется отдельное «Продолжить». Навигация/адрес в этом состоянии заблокированы; повторный запуск вновь проверяет источники и ФС, а подтверждение действует только на эту попытку. Read-only mount и потеря доступа/исчезновение/замена каталога обычным файлом останавливают batch без возможности такого override. Отмена/закрытие на предупреждении не запускает file mutations. Виден текущий этап, текущий source URI, обработанные/скопированные/неудачные элементы, metadata warnings и точные логические байты завершённых копий. Байты передаются в QML десятичной строкой (сумма u128). Это не скорость IO и не оценка процентов внутри одного большого файла.
4. Cancel/Escape/закрытие отменяют незавершённую работу кооперативно. Завершённые копии не удаляются. Неопределённый/ошибочный журнал останавливает остальные элементы с указанием необходимости проверки.
5. Результат различает завершение с ошибками, отмену и остановку; неуспех не показывается как успешная копия. Уже существующая цель сохраняется. По умолчанию она даёт ошибку элемента; включённое «Сохранять оба» подбирает свободное имя по схеме «имя (2).расширение». Остальные обычные файлы продолжаются. Выбор политики фиксируется на запуск; во время работы и ожидания подтверждения места он недоступен.

Клавиатурные команды основного вида блокируются в modal dialog; Escape возвращает фокус виду. Контекстное меню не перехватывает фокус у открываемого диалога. Используются те же Theme palette/Google Sans Flex/Material Symbols/поверхности/отступы/скругления и opacity transition с fastEffectsCurve, что в текущих диалогах оболочки; reduced motion убирает длительность.

## Архитектура и целостность

`model.rs::selected_uris_json` проходит выбранные stable IDs через row_by_id и сортирует по текущему виду, не сканирует все видимые строки. Snapshot ограничен 10 000 URI / 4 МиБ. `CopyJob` (Rust CXX-Qt QObject) хранит serial/cancellation; async задачи передают values и QtThread queue, не захватывают QObject. Drop отменяет запрос. Новое задание не стартует, пока прежнее busy; поздние progress callbacks проверяют serial/busy. Данные progress коалесцируются примерно по 100 мс, outstanding UI callback не более одного; phase/terminal transitions публикуются отдельно без искусственного ожидания.

До первой mutation statx preflight проверяет source types и physical identities. Повторяющиеся `(dev major, dev minor, ino)` в выделении распознаются как hardlink group и отклоняются, а не разворачиваются в независимые копии. Каждый file copy передаёт expected_source observation движку. Это наблюдение на этапе preflight, не snapshot inode в момент выделения и не общий snapshot всех file contents.

Для regular files запрашиваются reflink/sparse, rwx mode, times, visible non-ACL xattrs и POSIX access ACL через libacl; включены documented metadata warnings и strict durability. Применяются уже существующие source-change checks, anonymous temp + no-clobber publication, fsync и durable per-file ULID/Begin/Step/Commit либо Abort/Uncertain. Никакой новой shell/CLI copy реализации нет. Общий shutdown drain сохраняется. См. COPY.md/JOURNAL.md о реальных backend гарантиях.

UI batch здесь — последовательный adapter над отдельными file operations, не batch fast path §5.4, не одна транзакция и не один undo/resume record. Работает общий admission scheduler, не отдельный executor. Неподтверждённый результат останавливает остаток; автоматического удаления/отката нет. После fatal ошибки детали показываются и при заполненном лимите строк.

Пауза проверки выбранных корней и текущего transfer доступна отдельной кнопкой; подтверждение наступает на безопасной границе, отмена будит ожидание. Recursive scanning/global scheduler/crash resume не закрыты. Подробности — COPY_PAUSE.md.

Прогресс текущего файла: bounded latest-value native observation, логические bytes, EMA/ETA текущего файла и отдельная finalizing фаза; подробности и ограничения — COPY_PROGRESS.md. Успех по-прежнему подтверждается только engine receipt.

## Ограничения, которые остаются требованиями

Не поддержаны в этом UI: рекурсия, копирование symlinks/special files, воспроизведение hardlink groups, полная cp-a policy/special bits, quota/inode-aware preflight и резервирование места, общий Ask conflict dialog/overwrite/per-item decisions/merge/resume, общий pause/resume manager и Undo, parallel priority/byte-credit scheduler, batch-level EMA/ETA/taskbar status, полноценный job manager и streaming больших выборок. Destination должен быть существующим direct directory; конечный symlink отклоняется. Source URI с lexical `..` отклоняется core validator до операции.

Показываются первые **200 результатов**, общий счёт включает все обработанные элементы. Все результаты последнего задания сохраняются отдельно от preview и явно экспортируются в private JSON (COPY_REPORTS.md); последний отчёт имеет постраничный viewer/фильтр проблем, но полноценная история всех заданий ещё не сделана. Максимум 10 000 источников не означает, что текущий ограниченный journal segment примет столько операций; его limits могут остановить batch раньше, сохраняя предыдущие результаты. Формы проверены только на имеющихся normal/narrow fixtures; native IME/a11y/large-selection latency/hardware FS matrix остаются открытыми.

При начале batch фиксируется LocalIdentity каталога назначения. Каждый native copy проверяет её на открытом parent FD до создания O_TMPFILE; DestinationChanged останавливает остаток batch, сохраняя завершённые копии. Это observation precondition, а не долговечная pinned target capability всей batch: окно между выбором в browser и началом batch, inode reuse и переименование уже открытого каталога остаются отдельными требованиями. Результаты каждого file copy подтверждает существующий engine, а не UI.

## Проверки

Три Rust tests: actual data/mode/raw non-UTF-8+LF copy с сохранением conflict target/source и durable commits; hardlink-group refusal и cancellation до первой mutation; request byte limits/URI validation/dedup.

```bash
HICS_FM_SMOKE_COPY_JOB=1 python3 scripts/gui-smoke.py --output /tmp/copy-ui.png
HICS_FM_SMOKE_COPY_JOB=1 HICS_FM_SMOKE_NARROW=1 HICS_FM_REDUCED_MOTION=1 python3 scripts/gui-smoke.py --output /tmp/copy-narrow.png
```

Actual Qt pointer events открывают toolbar command, выбирают папку и запускают копирование. Повтор проверяет conflict refusal без overwrite. Fixture после процесса сверяет bytes/source и journal identities/terminals. Narrow case проверяет реальное wheel scrolling; Escape и focus return проверяются после report frame. Это частный software/offscreen HOME и не native filesystem performance acceptance.

Проверка создания назначения: `HICS_FM_SMOKE_COPY_JOB=1 HICS_FM_SMOKE_COPY_MKDIR=1 python3 scripts/gui-smoke.py --output /tmp/copy-mkdir.png`. Probe открывает команду мышью, проверяет отказ имени `..` без journal mutation, Escape отменяет только draft, проверяет реальный конфликт с существующим файлом (байты сохраняются, durable Abort), исправляет имя в том же поле через IME commit на Unicode-имя, Enter создаёт каталог; затем проверяются переход, actual file copies/conflicts и durable mkdir/copy terminal records. Offscreen IME commit не является native IME acceptance.


## Проверка места: источники и пределы гарантии

`VfsBackend::filesystem_space` возвращает `FilesystemSpace` или явную ошибку. LocalBackend открывает direct directory с O_PATH/O_DIRECTORY/O_NOFOLLOW/CLOEXEC (включая отказ `link/`), затем вызывает fstatvfs в общей bounded blocking queue. Доступные байты = f_bavail × f_frsize, ёмкость = f_blocks × f_frsize; арифметика u128, нулевой f_frsize отвергается. См. [Linux man-pages statvfs(3)](https://man7.org/linux/man-pages/man3/statvfs.3.html): f_bavail описывает блоки для unprivileged caller, f_frsize — единицу счёта; не все поля осмысленны на каждой ФС.

Это наблюдение, не резервирование: параллельные writers могут израсходовать место позже; отдельные user/project quotas, metadata/xattr/journal/inode limits и реальная CoW/compression/sparse allocation ещё не рассчитываются. Оценка полного data copy может сильно завышать расход sparse/reflink. Поэтому недостаток вызывает объяснённое предупреждение с выбором, а не безусловный запрет. Query failure не маскируется нулём/успехом. Новая проверка пока в GUI adapter, а не во всех CLI/recursive/remote операциях. REQ-OPS-027 остаётся partial.

Отдельный offscreen gate: `HICS_FM_SMOKE_SPACE_WARNING=1 python3 scripts/gui-smoke.py --output /tmp/copy-space.png`. Private fixture увеличивает логическую длину source через truncate выше реально доступного места, не заполняя диск. Probe открывает Copy мышью, требует phase 6 с точными числовыми строками до первого mutation, проверяет блокировку адреса и отменяет диалог; harness сверяет source prefix/size и отсутствие journal events. Это проверка реального statvfs/preflight, не воспроизведение ENOSPC или квоты. Продолжение при low/unknown space и отказ override read-only проверяются отдельным controlled capacity probe с настоящим engine и небольшим файлом.


## «Сохранять оба»: безопасный RenameAll

Checkable Styled ToolbarButton в CopyDialog включает RenameAll для всех regular files текущего запуска; по умолчанию прежний NoReplace/error. Политика доступна мышью/Tab/Space, заморожена во время busy и space confirmation; новое открытие диалога сбрасывает выбор. Она не реализует полный Ask conflict manager §5.8: нет парных метаданных/thumbnail previews, индивидуальных решений, overwrite/merge/resume или списка оставшихся конфликтов.

`EntryName::numbered` работает с raw bytes, выделяет последнее неведущее `.` как начало расширения, сохраняет leading-dot hidden names и возвращает `stem (n).ext`. Номер начинается с 2. Бюджет берётся из native f_namemax при успешном space query, иначе используется консервативный 255-byte fallback. При нехватке бюджета сокращается только stem; валидный UTF-8 не разрезается внутри codepoint. Расширение не обрезается; невозможность вместить suffix/extension/первый символ даёт явную ошибку. Это last-extension policy, не MIME-aware compound archive extension recognition. Source не переименовывается.

Worker проверяет каждое имя через refresh/no-follow stat: файлы, каталоги и ссылки занимают имя одинаково; ошибка кроме NotFound не означает, что оно свободно. Эти probes не записывают фиктивные journal operations и не перечитывают весь directory list. Фактическая публикация всегда остаётся в том же shared engine с atomic no-clobber. Если после probe другой writer занимает имя, только известный pre-publication AlreadyExists вызывает следующую попытку. Uncertain/Worker/Journal/SourceChanged и прочие ошибки не маскируются выбором нового имени. Максимум 10 000 вариантов на source, с cancellation между запросами; rename не обещает per-file progress/latency SLA. Каждая реально запущенная попытка получает свой op_id/terminal, не один batch resume/Undo record.

Успех показывает фактическое новое display name (также при metadata warnings); авторитетный raw target URI записан в journal. Полный error export и UI для копирования raw URI из report ещё не готовы. Owned Copy hint теперь обновляет совпадающий открытый destination через stable refresh (REFRESH.md). Mkdir/rename также используют stable refresh. Shallow внешний observer описан в WATCHER.md; directory polling описан в POLLING.md; recursive/network и все aliases/ancestor metadata ещё нужны. Captured source observations теперь передаются из selection; полноценные destination/source descriptor capabilities и прочие ограничения раздела выше сохраняются.

Проверки: две core unit checks для extension/hidden/raw/LF/long-name/UTF-8 budget и невозможных limits; real CopyJob test с занятыми regular/symlink/directory names и raw source проверяет четвёртый candidate, bytes/links/источник и ровно один journaled copy; controlled stale-stat writer test занимает имя между probe и engine, требует сохранённые чужие bytes, копию под (2), Abort + Commit без pending entries. Это управляемая гонка, не естественное воспроизведение редкого FS race.

GUI: `HICS_FM_SMOKE_COPY_JOB=1 HICS_FM_SMOKE_COPY_RENAME=1 HICS_FM_SMOKE_COPY_MKDIR=1 python3 scripts/gui-smoke.py --output /tmp/copy-rename.png`. После обычной копии и NoReplace refusal probe мышью (в narrow — Space при фокусе на кнопке) включает политику и повторяет copy; occupied directory с именем (2) должен остаться, file2 получает (3), file10 получает (2). Harness сверяет data/source и все journal terminals. Raw fixture дополнительно проверяет suffix на невалидном UTF-8 и LF именах без преобразования в display bytes. Это software/offscreen acceptance, не native concurrent external-FM/FS/performance/a11y matrix.


### Lossless адрес назначения

Общий `model.rs::location_text` больше не превращает невалидный UTF-8 в U+FFFD и не помещает control characters в одно строковое поле адреса. Для нормальных UTF-8 путей сохраняется читаемый абсолютный путь; иначе location содержит canonical percent-encoded file URI. Это исправляет повторное использование отображённого адреса для Copy/openDirectory и сохраняет underlying raw URI. Unit check покрывает invalid byte, LF, tab, URI round-trip и нормальный Unicode/percent path.

Сквозной fixture: `HICS_FM_SMOKE_COPY_JOB=1 HICS_FM_SMOKE_COPY_RENAME=1 HICS_FM_SMOKE_RAW_DESTINATION=1 HICS_FM_SMOKE_RAW_CLIPBOARD=1 python3 scripts/gui-smoke.py --output /tmp/copy-raw-target.png`. Он выбирает мышью каталог с raw `0xff` и LF в basename, требует точный URI в модели, проверяет original copy/refusal/RenameAll и raw suffix targets. Normal и narrow/reduced-motion проверяют data/journal/source preservation. Test-only occupied-directory seed использует native bytes вместо lossy QUrl::toLocalFile. Внутри browser создание нового Unicode имени имеет отдельный существующий fixture; этот fixture проверяет уже существующее raw назначение.

Это не завершает всю raw-name UX: Имена теперь имеют single-line formatter с byte markers/видимыми controls; обратимый rename editor и hex properties добавлены в NAMES.md. Полная Unicode/RTL/grapheme/native accessibility приёмка ещё требуется. Lossless operation paths доказаны для этих fixtures; полная визуальная приёмка таких имён остаётся открытой.


## Рекурсивные папки и буквальные ссылки в «Копировать в…»

CopyJob preflight строит bounded TreePlan для каждого выбранного каталога через borrowed-backend plan_tree_ref; суммарно допускается100000 tree entries/16 MiB source URI. Ошибки подготовки не превращаются в executable partial plans. Размеры regular files внутри планов входят в space estimate до первой мутации. Сценарии паузы/отмены используют прежний OpContext; повторный запуск после space confirmation строит новый план.

Исполнение папки вызывает OperationEngine::copy_tree; отдельная symbolic link — CopySymlink с captured source identity и preflight link times. Внутри одного дерева сохраняются hardlink groups; отдельно выделенные repeated regular-file identities пока отклоняются. Special/unknown entries не пропускаются молча: дерево с ними отвергается executor validation до первой мутации.

Общий no-clobber naming helper обслуживает файлы, ссылки и корни папок. «Сохранять оба» проверяет занятость без follow и использует atomic publication как окончательную проверку. AlreadyExists повторяется только если completed tree steps пусты; после частичного создания дерево не переносится молча под следующее имя. Merge/replace directory conflicts отсутствуют.

Счётчики отчёта по-прежнему считают выбранные источники. Tree result содержит completedSteps (operationId/targetUri), warnings агрегируются по receipts, bytes учитывают подтверждённые data copies, в том числе до partial failure. При ошибке/отмене detail прямо сообщает число успешных шагов и отсутствие автоматического rollback. Частичный результат вызывает обновление назначения даже при copied=0. В export остаётся полный список; validator ограничивает общее число шагов200000 и проверяет их URI/ID.

ReportPages передаёт QML только первые25 steps каждой строки и completedStepCount, без клонирования полного массива. Детали показывают preview и объясняют, где полный JSON; поиск просматривает все сохранённые steps с отменой, не только preview. Это ещё не отдельная пагинация всех tree steps в GUI.

Для дерева UI показывает статус копирования содержимого/metadata без ложного ETA или процента от последнего файла; подробный живой byte/item tree progress ещё открыт. Групповой durable lifecycle/Undo/resume, prepared ancestry performance policy и полная native FS/metadata/race/crash acceptance также открыты. Ограничения primitives и источники — TREE_COPY.md.
