# Адаптивный polling-fallback открытого каталога

Продолжение WATCHER.md и §9.4 `06-vfs.md`. Таблица ниже относится к локальным каталогам. На распознанных сетевых монтированиях Active и Visible используют 5 с, Background — 30 с. Опрос неподписанных веток дерева описан в [WATCHER.md](WATCHER.md).

## Выбор механизма и переходы

LocalBackend выбирает polling при исчерпании лимита экземпляров inotify в процессе (`min(max_user_instances / 2, 64)`), а также ENOSPC/EMFILE/ENFILE/ENOMEM/ENOSYS/EOPNOTSUPP во время native registration. PermissionDenied, cancellation и timeout не маскируются успешным наблюдением. Для диагностики можно явно выбрать `HICS_FM_WATCH_MODE=poll`; это не симуляция events — выполняются настоящие metadata probes.

Native subscription обёрнута adaptive lifetime owner. IN_MOVE_SELF/DELETE_SELF/IGNORED/UNMOUNT сохраняют свой typed event, но закрывают старый fd/permit и переводят наблюдение на polling исходного URI. Recoverable native resource errors/неожиданное завершение native stream также переходят на polling с Rescan hint. Старый inode не продолжает тайком обслуживать новый display path. Политика активности/последнего доступа переносится в новый observer. Pending transition/event хранится в owner между receive futures: activity-driven cancellation во время регистрации не превращает stream в ложный terminal None. Если регистрация fallback сама не удалась, Qt показывает реальную ошибку, F5 остаётся доступен.

Polling при временном NotFound сохраняет Missing fingerprint и продолжает ждать. Missing→Present/Present→Missing вызывает Rescan. Восстановление исходного path обнаруживается автоматически; ручной F5 для этого больше не обязателен. Нативная подписка автоматически обратно не восстанавливается: после fallback остаётся polling до новой navigation/registration. Полное parent-watch/rebind, mount events и retry/backoff ещё не завершены.

`WatchSubscription.mechanism()` сообщает текущий Inotify/Polling, а не только механизм начальной регистрации. Qt обновляет watchMechanism; idle status/destination picker показывают «автообновление опросом» существующими HICS fonts/colors. HICS_FM_LOG=debug печатает механизм при старте и переходе без имени файла/секретов. Номер выдаёт RegisteredWatch один раз на весь срок подписки. Локальный Qt serial отбрасывает устаревшие callback и в лог не попадает.

## Политика времени

VFS PollPolicy использует std::time::Instant:

| Состояние | Интервал |
|---|---|
| Active: окно в фокусе | 1 s |
| Visible: видно без фокуса | 5 s |
| Background: скрыто/минимизировано | 30 s |
| Suspended/неактивность ≥ 600 s вне Active | ∞ |

Окно передаёт активность обеим панелям, колонкам и диалогу копирования. Переход в Active считается обращением. WatchInputObserver передаёт нажатия, прокрутку, касания, ввод IME и горячие клавиши через корень QML. touchWatcher сбрасывает простой, включая вторую панель, активную и видимые колонки, открытый диалог копирования. Скрытые колонки в кэше сохраняют паузу. Повторная доставка на каждый QQuickItem и движение указателя не запускают обход.

Изменение активности передаётся одним watch-channel latest-value сообщением с access counter. Observer task выбирает cancellation/activity/event, отменяет старое ожидание безопасно и применяет новую политику. Backend хранит next_due между вызовами: частый ввод не откладывает очередной probe. Missed ticks не догоняются серией запросов. При idle pause нет активного polling timer; доступ/смена состояния будит task через channel. Native inotify delivery ещё не адаптирует тяжёлый refresh под background — это отдельная открытая работа.

## Наблюдение и честные ограничения

Probe — existing LocalBackend.stat(Follow, Cached/DONT_SYNC) в bounded blocking pool. Deadline каждого probe ≤ 5 s и не позже deadline подписки. Выполняется descriptor-relative lookup; это не обещание ровно одного syscall на тик. Blocked syscall нельзя насильно прервать существующим cancellation token.

Fingerprint содержит kind/dev/inode/mount/birth/mtime/ctime/size с сохранением optional полей; NotFound — отдельное Missing. Смена fingerprint вызывает полный authoritative stable refresh. Никакого обхода детей/рекурсивного размера/диска в Qt thread. Это detection hint, не pinned capability и не разрешение на destructive operation.

**Directory-only polling может пропустить изменение содержимого дочернего файла, если parent fingerprint не изменился.** Последовательные операции с одинаковым итоговым fingerprint, coarse timestamps/атрибутный кэш сети также могут скрыть изменения. Полный content/child-metadata freshness контракт этим не доказан. Не заявляются NFS/SMB/SFTP/DAV freshness, per-mount intervals, полный event algebra/rename-cookie following, whole-desktop idle detection. Используются только реальные доступные backend observations.

## Проверки

- Pure monotonic policy: 1/5/30/∞, граница 599/600 s, touch/resume, переходы Visible/Background/Active. Не десятиминутный native wall-clock прогон.
- Real metadata stream: raw-byte/LF parent, namespace change, Missing→Present после rename return, explicit suspension/quiet wait, cancellation.
- Тест резервирует все 64 разрешения отдельного пула, проверяет переход следующей подписки на polling, обнаружение внешнего создания файла и возврат всех разрешений. errno policy отдельно проверяет ENOSPC/resource errors и не принимает EACCES/cancel. Системные sysctl/лимиты не менялись; настоящий kernel ENOSPC fault injection ещё не выполнен.
- Controlled receive-drop test удерживает все metadata admission slots, начинает переход, удаляет receive future и проверяет сохранение pending event и последующее завершение регистрации без потери наблюдения. Это детерминированная state-machine проверка, не естественное воспроизведение редкого kernel бага.
- Native delete test проверяет смену механизма на Polling и автоматическое обнаружение recreated path.
- GUI `HICS_FM_SMOKE_POLL=1` использует настоящий принудительно выбранный polling, assert mechanism, pause→keyboard input observer→resume, external namespace mutations без refresh/F5, selection/cursor/persistent index/pixel anchor, rename draft/replacement refusal, исчезновение и автоматический возврат view. Для background refresh во время draft test actor меняет namespace parent: child-only content detection не подменяется успешным тестом.
- Это software/offscreen acceptance. Poll GUI принудительно задаёт Active для предсказуемого 1 s интервала; реальный фокус/видимость всех платформ не объявлены принятыми. Native/a11y/power/performance matrix остаётся открытой.

```bash
HICS_FM_SMOKE_POLL=1 python3 scripts/gui-smoke.py --binary "$CARGO_TARGET_DIR/debug/hics-fm-app" --output /var/tmp/dpfm/poll-list.png
HICS_FM_SMOKE_POLL=1 HICS_FM_SMOKE_REFRESH_GRID=1 HICS_FM_SMOKE_NARROW=1 HICS_FM_REDUCED_MOTION=1 python3 scripts/gui-smoke.py --binary "$CARGO_TARGET_DIR/debug/hics-fm-app" --output /var/tmp/dpfm/poll-grid.png
```

В проверке опроса интервал сброса префикса поиска временно увеличен с 1 до 10 с до первого обновления. Иначе истечение префикса совпадает с очередным опросом, и проверка не может отличить сброс по таймеру от потери состояния списка. На этапе 5 интервал восстанавливается. Штатные интервалы опроса остаются неизменными. Проверка ошибки замены сравнивает текст с переводом кода rename_draft_stale в выбранной локали.

Первичные основания: [inotify(7)](https://man7.org/linux/man-pages/man7/inotify.7.html), [statx(2)](https://man7.org/linux/man-pages/man2/statx.2.html). Все 1865 требований и VIS supplement сохраняются; перечисленные проверки не означают завершения всей спецификации.
