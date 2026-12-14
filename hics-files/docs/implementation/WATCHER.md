# Наблюдение за открытым локальным каталогом

Реализован local shallow/dirty inotify observer. Внешние изменения теперь вызывают existing stable refresh, не navigation reload. Это начальная часть требований §9 `06-vfs.md`; adaptive directory polling теперь описан в POLLING.md; recursive/network и полная watcher архитектура ещё не завершены.

## Контракт и ресурсы

`hics-fm-vfs::Watcher` отделён от `VfsBackend`: файловый backend не обязан реализовывать observation. `WatchMode` содержит Shallow/DirtyOnly/Recursive; LocalBackend поддерживает первые два через Rescan hints. Recursive возвращает Unsupported, без молчаливого неполного обхода. `WatchSubscription` — owned pull stream: `next_event` возвращает Rescan/Overflow/Unmounted или terminal None; Drop закрывает дескриптор и возвращает budget permit. Возможность WATCH представлена методом VfsBackend::watcher(). Значение None исключает регистрацию, observe возвращает Unsupported. Qt использует observe. При регистрации LocalBackend оборачивает поток в RegisteredWatch. watch_id() уникален внутри процесса и сохраняется при переходе на polling. Проверка scripts/test-watch-log.sh сравнивает debug и info. Управление подпиской остаётся через сам объект и Drop. Для изменения глубины нужна новая регистрация. Сопоставление cookie перемещений остаётся открытым.

Registration — существующий bounded blocking pool: inotify_add_watch может обращаться к файловой системе и не вызывается на Qt/runtime thread. Ожидание готовности — Tokio AsyncFd с nonblocking+CLOEXEC fd, readiness очищается try_io только при WouldBlock. Никакого отдельного постоянно ожидающего blocking worker/thread на каталог. Включён штатный Tokio net/reactor feature; Cargo.lock добавляет mio/socket2 и их target dependencies, Rust 1.85 сохраняется. Runtime builders app/CLI используют enable_all.

Один inotify instance на подписку, process limit 32 через semaphore, try-admission без неограниченной очереди. Resource errors/budget exhaustion теперь переключают на polling; permission/неустранимые ошибки видны пользователю, F5 доступен. Это **не** полный системный watch budget/shared recursive engine; точные fallback правила в POLLING.md. Постоянный user buffer 64 KiB на подписку, parser без aligned struct casts, имена/пути не преобразуются lossy. Observer отдает только dirty hints, raw child names не используются для mutation.

Mask включает create/delete/modify/attrib/close-write/move-from/move-to/self-delete/self-move, IN_ONLYDIR и обязательный IN_EXCL_UNLINK. Fanotify/privileged APIs не используются. Deadline/cancellation проверяются при ожидании; завершение наблюдения не требует UI-thread join. Raw fd и permits lifetime-owned, producer task у backend stream отсутствует.

## Коалесценция и потеря событий

Первое обычное событие открывает фиксированное монотонное окно 200 ms. Новые события не продлевают его бесконечно. Один Rescan hint выдаётся по окончании окна; deadline/cancellation имеют приоритет, чтение ограничено 64 KiB за poll branch. Это dirty reconciliation: пара create/delete внутри окна ещё не схлопывается в ноль точных событий, полный read всё равно возможен.

IN_Q_OVERFLOW выдаёт Overflow немедленно; потребитель запрашивает полный read без listing cache. Instance содержит один каталог, поэтому это вся его область invalidation. Если тот же read содержит terminal event, Overflow сохраняется первым, terminal hint — следующим. Unknown wd/truncated header/name дают явную ошибку вместо повреждённого обхода.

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
HICS_FM_SMOKE_WATCH=1 python3 scripts/gui-smoke.py --output /tmp/watch-list.png
HICS_FM_SMOKE_WATCH=1 HICS_FM_SMOKE_REFRESH_GRID=1 HICS_FM_SMOKE_NARROW=1 HICS_FM_REDUCED_MOTION=1 python3 scripts/gui-smoke.py --output /tmp/watch-grid.png
```

Overflow проверен injected binary records в настоящем decoder; **не** real kernel queue overflow и не полный end-to-end fault injection. System sysctl не менялись. Полный kernel resource exhaustion fault injection, recursive trees/new child watches, rename-cookie following, event algebra/order, large burst/fairness, backend without WATCH compile test, all mount/network/suspend/reconnect cases остаются открытыми. Native clipboard gate по-прежнему непройден; Paste не реализован.

Первичные основания: [inotify(7)](https://man7.org/linux/man-pages/man7/inotify.7.html), [Tokio 1.44.2 AsyncFd source](https://github.com/tokio-rs/tokio/blob/tokio-1.44.2/tokio/src/io/async_fd.rs) (также прочитан установленный source точной версии). Watches — inode-based, поэтому pathname replacement/rebinding не считается решённым одним descriptor. Вся спецификация из 1865 требований и VIS supplement сохраняется.
