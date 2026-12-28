# Отчёт о последнем Copy To задании

Предварительный список в CopyDialog по-прежнему показывает первые 200 результатов с detail до 512 Unicode characters, чтобы не переносить большие массивы в QML. Worker теперь сохраняет **все полученные результаты**, с исходным detail и canonical source URI, отдельно от preview. Selected-source transport ограничивает задание 10 000 источников/4 MiB; списки отчёта ограничены этой же областью задания. Это не streaming history и не подтверждение бюджетов RAM/latency для худшего случая.

Последний завершённый отчёт остаётся в Rust Arc<Value> при закрытии CopyDialog и reset перед новым выбором. Phase-6 ожидание space confirmation не заменяет завершённый отчёт. Новый terminal result заменяет предыдущий in-memory report; он может быть success, partial/cancelled, stopped или validation failure. Встроенный просмотр результатов описан ниже. Доступ: кнопка «Отчёт» в завершённом CopyDialog, а после его закрытия — «Журнал операций» → «Отчёт о последнем копировании». Отдельный HICS dialog показывает outcome, copied/failed/warnings/unprocessed и terminal cause. Счётчики и result panel закреплены вне прокручиваемых пояснений; status/path области ограничены по высоте и прокручиваются при необходимости, footer всегда содержит «Показать в папке»/«Закрыть». Переключение popup ждёт закрытия предыдущего; keyboard/modal guards включают report dialog. Это **последний** отчёт окна, не полноценная история всех заданий.

Сохранение только по явному нажатию «Сохранить полный отчёт», не автоматически. Все файловые операции выполняются в spawn_blocking; Qt получает лишь summary/status/URI. Сохраняется `$XDG_STATE_HOME/hics-fm/reports/last-copy-report.json`, с fallback через существующий resolver HOME/.local/state. Кнопка «Показать в папке» открывает каталог средствами FolderModel; JSON затем доступен как обычный файл. Path/URI можно выделить и скопировать мышью/клавиатурой. Автоматической отправки, clipboard overwrite или системного log dump нет.

## Формат v1

- format=hics-copy-report, version=1.
- requestedTarget — исходная пользовательская строка назначения (не обещание canonical URI); слишком большой невалидный запрос не сохраняется целиком.
- requestedSources — проверенные canonical URI из зафиксированного запроса, без inode/birth/mount transport metadata.
- summary — counters/phase/cause, unprocessed=total−processed и previewTruncated. Здесь нет preview rows и неоднозначного truncated flag.
- results — ordered records каждого обработанного элемента: source uri, escaped one-line name для чтения, status и полный переданный контроллеру detail.
- Для подтверждённого Commit: operationId, точный targetUri после KeepBoth/не-UTF-8 rename, logicalBytes и structured metadataWarnings.
- Для известного Uncertain: uncertain=true и operationId. Отсутствие operationId у обычной ошибки **не доказывает**, что Begin не был записан: существующий backend-error API не всегда возвращает op ID.
- resultsComplete означает совпадение числа result records с processed. Это не утверждение, что обработаны все requestedSources: отмена/stop оставляют unprocessed и исходный список запроса.

Byte counts остаются decimal strings; URI сохраняет raw bytes через percent encoding. Отчёт — диагностика, не permission/capability/Undo/replay token и не замена authoritative journal. Detail не обрезается дополнительно для файла, но контроллер/backend/journal уже могут отдавать bounded причины; report не обещает полный stack trace/сырой kernel log.

## Запись и ограничения

Использован существующий tempfile crate (теперь runtime dependency): NamedTempFile в том же private directory, mode 0600, BufWriter, JSON serialization, flush+file sync, atomic persist в фиксированный application-owned slot. До publication ошибка сохраняет предыдущий отчёт; symlink final slot заменяется как entry, не ведёт к перезаписи его target. После publication ошибка directory sync сообщает «записан, устойчивость не подтверждена», а не ложный rollback. Directory должен быть direct/private без group/other permission bits (новый создаётся 0700); небезопасная leaf symlink/permissions дают видимый отказ с возможностью retry.

Экспорт ограничен 64 MiB serialized JSON; превышение — явный отказ без публикации усечённого файла и без замены предыдущего. In-memory report сохраняется для retry. Полноценный streaming export больших отчётов/рост за пределы текущего selection budget остаётся требованием. Ancestor path containment/FD capability против same-user parent replacement, cross-process export coordination и остаточные temp files после process crash не объявлены решёнными. Один fixed slot ограничивает опубликованное дисковое хранение; это не многопользовательская история.

save busy предотвращает concurrent exports этого CopyJob. Captured Arc сохраняет snapshot на время записи. Callback сверяет report serial, поэтому экспорт старого отчёта не прикрепляет старый URI/status к уже завершившемуся новому заданию. Сам export не меняет undo journal и не объявлен отменяемой file operation. Закрытие report dialog не отменяет явно запрошенную atomic запись; workers не захватывают QObject. Полная shutdown/crash/hardware matrix этой операции остаётся открытой.

## Проверки

Rust: 500 записей против preview limit 200, long detail, raw non-UTF-8/LF URI, partial requested/processed counts; actual KeepBoth target URI/op ID сопоставляются с Begin; persistence всех records, mode 0600, final-symlink target sentinel preservation, private-directory refusal, 64 MiB budget failure с сохранностью old report/no leftover temp.

GUI fixture COPY_JOB+COPY_RENAME+COPY_REPORT выполняет реальные копии и после закрытия CopyDialog открывает report через журнал. Проверяет видимый отказ в deliberately nonprivate fixture directory, исправляет permissions **только private fixture**, повторяет сохранение, валидирует полный JSON/counters/URI/op correlation переход «Показать в папке» через настоящий FolderModel и сохранение report state после reset. Кадры error/success — настоящий QML root. Это не filesystem throughput/a11y acceptance.

Открыто: история всех заданий, расширенные фильтры, произвольный destination/portal export, copy-errors shortcut всей выборки, streaming storage/RAM/latency limits, cross-process coordination и полный locale/Orca/hardware/crash matrix. REQ-OPS-142 остаётся partial; вся спецификация и VIS сохраняют исходный объём.


## Постраничный просмотр в приложении

«Результаты» переключает окно в ListView с максимум 25 records на странице. «Проблемы» включает error/warning/cancelled и ещё не обработанные объекты. Index хранит только ссылки-индексы в immutable Arc archive; всё содержимое отчёта не копируется для каждого фильтра. Необработанные URI находятся разностью requestedSources и обработанных source URI, получают явный status=unprocessed и нейтральную причину; они не объявляются ошибкой самого файла. Порядок: фактические результаты, затем оставшиеся запросы в исходном порядке.

Страница сериализуется по запросу на Rust runtime, без filesystem I/O; Qt получает один JSON page. В контроллере максимум один активный запрос и один coalesced latest pending. Checked page serial и report serial не позволяют старому ответу заменить новую страницу/фильтр/новый отчёт. Изменение summary перезапрашивает страницу через Qt.callLater, без imperative reentry в Rust setter. Скрытый viewer освобождает QML page model/delegates; complete archive остаётся в Rust.

Row показывает escaped name, outcome и двухстрочную причину с elision. «Подробности» раскрывают весь переданный detail, source/actual target URI, operation ID, logical byte count и объяснения metadata warnings в readonly selectable TextArea. Перенос — word boundary с fallback для длинных URI. Nested detail area имеет bounded height/scroll; точный текст можно выделить мышью и скопировать клавиатурой. Export всегда сохраняет original full archive, а не текущий фильтр/страницу. Layout использует HICS Frame/surface/font/radius/Button tokens; существующий reduced-motion popup сохраняется.

Pure Rust tests: page за исходным preview200 (URI225), 25-record bound, последний raw/LF unprocessed object, полный long detail, problems membership для warning/cancelled/uncertain, пустой report и invalid indices. GUI fixture со 103 исходными объектами выполняет настоящие copies/KeepBoth, next page, быстрые all/problems requests с latest selection, problems/detail expansion, full103 export и show-folder. Private probe ищет delegate controls по visual tree: QObject parent tree не включает все ListView delegates. Первый probe отказал на этом lookup, а не на работе кнопки; исправленный сценарий проверяет actual mouse events.

Это просмотр **последнего** completed Copy To snapshot. Нет persistent all-job UI history, произвольных filters/sort, полной keyboard/Orca/large-text/RTL matrix и аппаратного доказательства latency/RAM для worst-case records. Page count ограничивает количество объектов, не обещает фиксированный byte size/время layout каждого record. Произвольный JSON import ещё не добавлен; загрузка фиксированного сохранённого slot описана ниже.


## Текстовый поиск в полном snapshot

Поле в режиме «Результаты» ищет буквальную подстроку по всему последнему отчёту, включая страницы за preview200. Используется существующая ICU-подготовка NFC → full case fold → NFC: Straße соответствует STRASSE, составной и разложенный акцент совпадают. Поля проверяются отдельно, совпадение между концом одного поля и началом другого невозможно. Поиск совмещается с переключателем «Проблемы»; порядок результатов сохраняется.

Проверяются имя, operationId, source/target canonical URI, decoded path только для валидного UTF-8 и detail. Raw bytes остаются доступны через percent-encoded URI и escaped name без lossy-преобразования. Для действительно установленных structured metadataWarnings дополнительно доступны токены SELinux, capabilities и xattr. Необработанные записи ищутся по URI, имени и причине. Это поиск по отчёту, не поиск файлов на диске.

Ввод немедленный; 150 ms debounce откладывает только запрос. Enter запускает его сразу. IME preedit не запускает поиск; после commit действует debounce. Ctrl+F фокусирует поле в открытом режиме результатов. Escape сначала сбрасывает IME composition, затем непустой запрос; с пустым полем остаётся стандартное закрытие popup. «Очистить» доступно мышью. Пока запрос ожидается, прежние строки не выдаются за новые результаты; ошибки показываются явно.

Worker проверяет cancellation перед строками и полями. Новый запрос, скрытие viewer, замена отчёта и уничтожение CopyJob отменяют устаревшую работу; один active/один latest pending и serial guards сохраняются. Одноэлементный кэш хранит индексы последнего folded query + problems scope, поэтому переход страницы не повторяет сканирование; новый snapshot получает отдельный кэш. Кэш не хранит копию текстовых полей.

Запрос и type-ahead сохраняют лимит 16 KiB UTF-8/64 Ki UTF-16 units результата. Для полей отчёта выделен отдельный ICU entry point с бюджетом 64 MiB UTF-8/256 Mi UTF-16 units промежуточного результата: причины длиннее 16 KiB теперь доступны без усечения и без изменения правил Unicode. Превышение бюджета даёт явную ошибку. UI maximumLength=16384 ограничивает UTF-16 units запроса, backend byte limit остаётся authoritative. Нормализация целого поля и сериализация страницы выполняются в spawn_blocking, не на Qt или async executor worker. Отмена проверяется до и после поля, но не прерывает один ICU-вызов посередине. Streaming-нормализация, ограниченный peak RAM и worst-case latency остаются открытыми: поднятый предел не является доказательством этих бюджетов. Экспорт JSON остаётся полным и не зависит от запроса.

Добавлены Rust-проверки Unicode/URI/raw bytes, active-only warnings, compound problems, unprocessed, cancellation, записи299, отсутствия cross-field match, явного size refusal и cache pagination/scope. Actual GUI fixture103 проверяет поиск REPORT-0099.TXT, competing latest requests, no-match и очистку настоящей кнопкой, затем полный export/error/retry/show-folder/reset. Это Qt/offscreen input-method injection, не приёмка native IBus/Fcitx или Orca.


## Загрузка сохранённого отчёта после перезапуска

В журнале операций доступна кнопка «Загрузить сохранённый отчёт», пока в окне нет текущего отчёта. Читается только фиксированный last-copy-report.json в application state/reports; наличие файла не вызывает автоматический старт операций или восстановление copy queue. После загрузки доступны прежние results/pages/problems/search/details и «Показать в папке». Статус явно сообщает, что snapshot сохранён ранее и может относиться к предыдущему запуску. Это последний **явно сохранённый** отчёт, который может быть старше последнего копирования.

Чтение/JSON parsing/валидация/indexing идут в spawn_blocking. UI показывает чтение; повторная кнопка отключена. Отсутствие slot — нейтральное сообщение, malformed JSON/неподдерживаемая версия/небезопасные permissions/несогласованные counters — видимая ошибка с возможностью повторного нажатия. Ошибка не исправляет и не удаляет файл. Новое копирование увеличивает task serial: поздняя загрузка не заменяет его результат. Загрузка при busy/saving/имеющемся отчёте не запускается. Snapshot copy progress не подменяется историческими данными.

Directory открывается O_DIRECTORY|O_NOFOLLOW, проверяются owner=euid и private mode. Leaf открывается относительно удерживаемого directory fd через openat с O_NOFOLLOW|O_NONBLOCK|O_CLOEXEC; далее fstat проверяет regular file, владельца и отсутствие group/other access. FIFO не зависает при open. Чтение ограничено64MiB+1 с проверкой metadata size и фактических bytes, поэтому рост файла не обходит лимит. Ancestor directories могут быть symlink; это не openat2 RESOLVE_BENEATH containment. Файл может быть изменён другим процессом того же пользователя; формат не удостоверяет происхождение и никогда не является authoritative journal/Undo token.

Принимается v1/hics-copy-report/resultsComplete=true; <=10000 distinct canonical local source URI, results subset без повторов, известные статусы, string name/detail, корректные target URI/optional typed operation metadata/warning flags. Summary counters сверяются с фактическими rows, unprocessed и исходной выборкой; phase допускается только terminal3/4/5. В QML передаётся заново собранная короткая summary, а не произвольный объект файла. Необработанные записи остаются отличимы от failed/cancelled. Unknown optional fields сохраняются в diagnostic archive, но не управляют операциями.

Остаются открытыми: автоматическая долговременная история всех заданий, выбор произвольного отчёта, миграции новых версий, streaming parse/peak RAM/latency, mid-read concurrent same-user mutation и full locale/a11y/crash matrix.


### Ограниченная сводка и повтор загрузки

Загружаемая summary.error передаётся в QML максимум4096 Unicode scalar values плюс явная строка «Полная причина сохранена в JSON-отчёте». errorTruncated отмечает сокращение. Даже при шестикратном JSON escaping управляющих символов вся короткая summary остаётся меньше30KiB; исходный archive.summary.error не меняется и сохраняется при повторном экспорте. Это отдельный GUI transport budget, не усечение diagnostic archive. Полный page byte/large-detail layout budget остаётся открытым.

GUI harness дополнительно запускает новый процесс с deliberately malformed private fixture. Проверяются видимая ошибка, отсутствие hasReport/summary/URI, восстановленная доступность кнопки; сохраняется error frame. Затем только private fixture восстанавливается из сохранённых bytes, actual click повторяет загрузку в том же процессе, и results успешно отображаются. Authoritative journal остаётся byte-identical; production reader ничего не исправляет автоматически.

### REQ-META-127 · проверка отказа смены владельца на NFS

В гостевом запуске 1b0c2335 отказ записи атрибута при root_squash
подтверждён до этапа копирования. Затем копирование вернуло ENOENT.
В образ не попадал hics-fm-helper, путь к нему указывал на каталог
сборки хоста. Кроме того, режим --copy-owner отвергает uid 0.

В сценарии HICS_NFS_SQUASH=1 в гостевой образ включена сборка помощника
с HICS_COPY_ONLY. Первый клиент проверяет фактический отказ root_squash
на исходном атрибуте. Второй процесс запускается с uid и gid 65534,
проверяет owner_denied и nfs_server_denied при копировании. Гостевой
родитель независимо проверяет имя, байты, владельца и группу результата
и отсутствие временных объектов. Затем выполняется строгая проверка
каталогов. Нужны оба маркера успеха и подтверждение завершения гостя.
До повторного запуска результат остаётся открытым.
