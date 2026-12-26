# Наблюдение за открытым локальным каталогом

Открытая панель следит за своим каталогом в режиме DirtyOnly. Изменения поступают в очередь обновления без повторной навигации. Для явного наблюдения за деревом служат VFS и команда CLI. Опрос описан в [POLLING.md](POLLING.md).

## Контракт и ресурсы

`hics-fm-vfs::Watcher` отделён от `VfsBackend`: файловый backend не обязан реализовывать observation. `WatchMode` содержит Shallow/DirtyOnly/Recursive; LocalBackend поддерживает все три режима. `WatchSubscription` — owned pull stream: `next_event` возвращает Rescan/Overflow/Unmounted или terminal None; Drop закрывает дескриптор и возвращает budget permit. Возможность WATCH представлена методом VfsBackend::watcher(). Значение None исключает регистрацию, observe возвращает Unsupported. Qt использует observe. При регистрации LocalBackend оборачивает поток в RegisteredWatch. watch_id() уникален внутри процесса и сохраняется при переходе на polling. Проверка scripts/test-watch-log.sh сравнивает debug и info. Управление подпиской остаётся через сам объект и Drop. Для изменения глубины нужна новая регистрация. Сопоставление cookie перемещений остаётся открытым.

Registration — существующий bounded blocking pool: inotify_add_watch может обращаться к файловой системе и не вызывается на Qt/runtime thread. Ожидание готовности — Tokio AsyncFd с nonblocking+CLOEXEC fd, readiness очищается try_io только при WouldBlock. Никакого отдельного постоянно ожидающего blocking worker/thread на каталог. Включён штатный Tokio net/reactor feature; Cargo.lock добавляет mio/socket2 и их target dependencies, Rust 1.85 сохраняется. Runtime builders app/CLI используют enable_all.

На уровне LocalBackend действуют два общих лимита в процессе. Число экземпляров inotify ограничено `min(max_user_instances / 2, 64)`. При системном лимите не ниже 100 пул вмещает 50 фоновых подписок без вынужденного перехода на опрос, если достаточно меток и ядро принимает регистрацию. Суммарное число меток ограничено min(max_user_watches / 2, 65536), включая обычные подписки. При малом системном лимите нормативная строка REQ-VFS-061 приоритетнее примера с нижней границей 1024. Лимит считывается при первом резервировании. Если ядро отказывает раньше, используется опрос. Метки и экземпляры освобождаются вместе с дескриптором. Отдельный наблюдатель XDG не входит в этот пул.

Mask включает create/delete/modify/attrib/close-write/move-from/move-to/self-delete/self-move, IN_ONLYDIR и обязательный IN_EXCL_UNLINK. Fanotify/privileged APIs не используются. Deadline/cancellation проверяются при ожидании; завершение наблюдения не требует UI-thread join. Raw fd и permits lifetime-owned, producer task у backend stream отсутствует.

## Коалесценция и потеря событий

Первое обычное событие открывает фиксированное монотонное окно 200 ms. Новые события не продлевают его бесконечно. Один Rescan hint выдаётся по окончании окна; deadline/cancellation имеют приоритет, чтение ограничено 64 KiB за poll branch. Это dirty reconciliation: пара create/delete внутри окна ещё не схлопывается в ноль точных событий, полный read всё равно возможен.

При IN_Q_OVERFLOW сначала приходит Overflow. Следующий вызов next_event возвращает полный Rescan либо сигнал об утрате самого каталога. Qt обрабатывает итоговый сигнал один раз. Для дерева старая очередь закрывается, весь набор меток и план опроса строятся заново до выдачи Rescan. Идентификатор подписки сохраняется. Получатель перечитывает данные всего корня. Частичных изменений по именам после потери событий нет.

IN_MOVE_SELF/DELETE_SELF/IGNORED/UNMOUNT завершают native inode subscription: каталог мог поменять адрес/исчезнуть. Adaptive wrapper теперь переводит исходный URI на polling, сохраняя typed event. Qt запрашивает read и сохраняет старый snapshot при ошибке. Наблюдение не продолжает тайком следовать старому inode по неверному display path. Возврат Missing→Present теперь обнаруживает polling без F5; parent-watch/rebind/mount orchestration ещё не завершены.

## Qt/QML

Navigation-owned watch_serial/cancellation отделены от DirGeneration: каждый refresh увеличивает read generation, но не уничтожает subscription. Навигация, Drop и stopWatching отменяют старую подписку; поздний callback проверяет token и serial. При регистрации запрашивается дополнительный fresh read: старт наблюдения и initial listing могут гоняться, ни один startup interval не объявляется гарантированно покрытым одним lazy снимком.

Producer ожидает acknowledgment каждого Qt callback, одновременно queued не более одного callback на подписку. Callback вызывает existing refresh queue (один active + один coalesced pending). Только Qt thread изменяет projection/model. Selection/cursor/EntryId+pixel anchor/draft protections прежнего REFRESH.md сохраняются. Full statx read остается дорогим для больших каталогов: deadline/batching/performance policy всей спецификации ещё требует работы.

watchError показывается plain text с HICS Theme.error в существующей области ошибок; новые fonts/surfaces/motion policy не вводились. CopyDialog закрывает свою подписку при close, новый showFor/openDirectory регистрирует её заново. Active/Visible/Background/Suspended polling policy подключена к фокусу/видимости/вводу (POLLING.md). Автоматическая пауза тяжёлых native-event rescans при минимизации ещё нужна.

## Проверки и границы доказательств

- Decoder: unaligned raw names, bounded lengths/unknown wd, overflow вместе с ignored, обязательные flags.
- Real kernel integration: raw-byte/LF parent, burst 100 files → один coalesced hint, quiet stream; cancellation, expired deadline, Unsupported recursive, delete/ignored → Polling и обнаружение recreated path.
- `HICS_FM_SMOKE_WATCH=1` переиспользует полноценный refresh acceptance fixture с 123 исходными строками. External create/delete, content-change signal и distinct-inode replacement выполняются test actor через QFile. На этих стадиях не вызываются F5/refresh; ждём real watcher→Qt→read→reconciliation. Проверяются persistent indexes, selection/cursor, prefix, pixel offset, draft/focus и запрет mutation устаревшего source.
- Перемещение fixture HOME вызывает inotify invalidation/read error с сохранённым snapshot. Теперь возврат без F5 проверяет automatic polling recovery; owned Copy и zero normal model resets проверяются далее. Private actor не выдан за отдельный внешней процесс: kernel observation реальное, но actor работает внутри GUI harness.
- List normal и grid 640×480/reduced-motion PASS. Это software/offscreen acceptance; native Wayland/AT-SPI/performance acceptance этим не доказаны.

```bash
HICS_FM_SMOKE_WATCH=1 python3 scripts/gui-smoke.py --binary "$CARGO_TARGET_DIR/debug/hics-fm-app" --output /var/tmp/dpfm/watch-list.png
HICS_FM_SMOKE_WATCH=1 HICS_FM_SMOKE_REFRESH_GRID=1 HICS_FM_SMOKE_NARROW=1 HICS_FM_REDUCED_MOTION=1 python3 scripts/gui-smoke.py --binary "$CARGO_TARGET_DIR/debug/hics-fm-app" --output /var/tmp/dpfm/watch-grid.png
```

## Рекурсивные подписки и приёмка REQ-VFS-061…064

Из каталога сборки можно запустить `hics-fm-cli watch /абсолютный/путь --depth 3 --max-dirs 2000`. Вывод построчный в JSON. Событие ready подтверждает регистрацию. Поля native и polling показывают распределение каталогов, id сохраняется до завершения процесса. Завершение по Ctrl+C. Без --depth наблюдается только открытый каталог.

Глубина 0 включает сам корень. Бюджет меток по умолчанию 2000, ноль принудительно включает опрос. На дерево выделяется одна очередь. Регистрация предшествует чтению потомков. Открытие по компонентам исключает переход по символьным ссылкам дочерних каталогов. Имена остаются байтами. При изменении состава каталогов выполняется повторный обход с тем же бюджетом. Максимум один миллион каталогов на подписку, при превышении возвращается явная ошибка. Вход в недоступную ветку также возвращает ошибку. Отмена проверяется между записями, незавершённая операция хранится в подписке.

При обычном тике проверяются только неподписанные каталоги и идентичность их предков. Содержимое каталогов заново не перечисляется. Опрос обнаруживает изменения пространства имён по размеру, mtime и ctime каталога, но может пропустить запись в существующий дочерний файл. При исчезновении корня сохраняется наблюдение за исходным адресом.

После каждого применения результата Qt выдерживает интервал 200 мс до следующего обновления от наблюдателя. Накопленные сигналы представлены одним флагом. Ввод и явное F5 не ждут таймер. Генерация и токен отмены защищают новую панель от отложенного вызова старой.

- `cargo test --offline --locked -p hics-fm-backend-local --test recursive_watch` проверяет 5000 каталогов, распределение 2000/3000, создание файла при бюджете 2, смену корня, перемещения, symlink, не-UTF-8, глубину, отмену и возобновление.
- `bash scripts/test-watch-overflow.sh` самостоятельно берёт блокировку QA. Одноразовая KVM без сети и общих каталогов запускает собранный CLI. Только внутри гостя max_queued_events установлен в 1. Проверены переполнение для обычного каталога и дерева, восстановление 2 → 5 подписок и новые изменения в обеих ветках до 7 подписок. Лимит max_user_watches=4 даёт 2 метки. Снижение лимита до 1 после регистрации вызывает отказ ядра при повторной регистрации и переход оставшихся веток на опрос. Новая папка в такой ветке обнаружена.
- Реальный поток из 100 изменений, тест счётчика окон в watch_model и сценарии Qt дополняют проверку CLI. Гостевой тест переполняет очередь бэкенда, отдельный GUI-тест проверяет обычное внешнее изменение и восстановление панели.

Первичные основания: [inotify(7)](https://man7.org/linux/man-pages/man7/inotify.7.html), [Tokio 1.44.2 AsyncFd source](https://github.com/tokio-rs/tokio/blob/tokio-1.44.2/tokio/src/io/async_fd.rs) (также прочитан установленный source точной версии). Watches — inode-based, поэтому pathname replacement/rebinding не считается решённым одним descriptor. Вся спецификация из 1865 требований и VIS supplement сохраняется.
