# Обновление открытого каталога без сброса view

`FolderModel.refresh()` заменяет прежний navigation/reload путь у F5 и кнопки «Обновить». CopyJob сообщает затронутый directory после подтверждённых копий и потенциально неопределённого результата; Root запрашивает refresh, только если открыт этот destination. Это также работает для частично завершённого/отменённого копирования с commits. URI сравниваются побайтово с нормализацией trailing separators, без lossy display conversions.

## Асинхронный путь

- Один активный refresh на модель, повторные запросы схлопываются в один pending flag. Read start ждёт окончания loading/sorting/namespace mutation/projection; flush вызывается по существующим state signals; завершившийся refresh сам запускает объединённый pending запрос, в том числе без FileView host в destination picker. Polling нет.
- DirGeneration увеличивается на каждый реальный read; refresh_serial отдельно защищает поздние callbacks. Навигация/Drop отменяют refresh. Старые запросы не публикуют данные в новый каталог.
- Новый снимок полностью читается и сортируется вне Qt thread, пока старые строки остаются видимыми. Для refresh `ListOptions.stat_sync=Refresh`, stat_all=true; backend metadata_at запрашивает full statx с FORCE_SYNC. Initial name-only listing остаётся lazy/Cached. Это запрос синхронизации, не доказанная гарантия конкретного NFS поведения.
- Worker строит raw-name map, назначает новые monotonic IDs и план remove/insert/reorder. Повторяющиеся имена, некорректный старый снимок и исчерпание IDs отвергаются до публикации.
- Qt thread применяет прежние cache patch/reorder APIs под projecting guard. Rust entries/visible/by_id/selection согласованы до последующих property notifications; cache data() не вызывает Rust/диск. В нормальных проверенных случаях resetModel отсутствует. Internal projection invariant failure имеет явный recovery reload, не оставляет заведомо разные row mappings.
- Ошибка чтения не очищает старый снимок: показывается причина, повторный F5 может восстановить view. Refresh не добавляет navigation history entries и не сбрасывает введённый адрес.

## Идентичность: реальная граница

Для одинаковых raw name/type сохраняется ID, если известные dev/inode/birth/mount наблюдения не противоречат друг другу. Отсутствующее optional birth/mount поле не считается доказательством замены. Изменившийся известный объект получает новый ID. При новом имени ID может сохраниться только по однозначному полному физическому наблюдению (см. ниже); остальные новые имена получают новый ID. Удалённый ID не переиспользуется в текущем view. Выделение/anchor/lead reconciled только с оставшимися видимыми IDs; замена не наследует выделение автоматически.

**Начальный lazy name-only snapshot provisional.** При отсутствии исходных физических атрибутов сопоставление по имени не доказывает, что под этим путём всё ещё тот же inode. После полного refresh наблюдения становятся сильнее; это всё равно не pinned descriptor/capability и не защита от последующей namespace race. Parent-directory identity/replacement, полный cookie-aware rename protocol, aliases/bind mounts и полный source/parent capability contract ещё требуют реализации. Captured source observation для rename теперь передаётся в engine/backend (RENAME_PRECONDITIONS.md), но это не атомарная source predicate. Нельзя объявлять это завершённым identity/security контрактом всего ТЗ.

## Состояние интерфейса

До patch FileView запоминает cursor ID и первый видимый `(EntryId, offset)`, после — восстанавливает по новой карте с публичными indexAt/itemAtIndex/forceLayout/positionViewAtIndex APIs. Pixel y служит только fallback при исчезновении anchor. Delegate references не сохраняются через patch. Отложенное восстановление проверяет view/zoom generations. Реальные пути: [Qt ListView](https://doc.qt.io/qt-6/qml-qtquick-listview.html), [Qt GridView](https://doc.qt.io/qt-6/qml-qtquick-gridview.html).

Текущий prefix сохраняется; retained type-ahead result остаётся связан с ID. Отменённый/исчезнувший результат не выдаётся за актуальный ответ. Активный некомпозируемый ввод теперь повторяет запрос после refreshApplied с сохранёнными reverse/include-current параметрами и без продления исходного expiry timer. Полный scheduler intents, все IME/platform cases и native performance acceptance ещё не завершены. Sort/hidden controls на время refresh недоступны, selection/navigation остаются доступны; это ещё не полный scheduler пользовательских intents.

Редактор rename не теряет text/focus при refresh. Если известная source identity исчезла/заменилась, сохранённый rename target инвалидируется, draft остаётся с объяснением; Enter не переименовывает replacement по старому намерению. Это контроль обнаруженного изменения, не atomic compare-by-inode rename guarantee.

Существующие HICS palette/fonts/radii/motion компоненты сохранены. В статусе есть «Обновление каталога…», искусственных задержек ввода/постоянного frame timer не добавлено.

## Что ещё не готово

Теперь внешний shallow inotify observer также вызывает этот путь; см. WATCHER.md. Fanotify, recursive budgets, полная overflow fault-injection матрица и suspend/unmount/network orchestration ещё не завершены. Успешные mkdir/rename теперь также вызывают refresh: результат выбирается через pending_created/directoryCreated, отдельный полный reload не запускается. Pending result содержит поколение чтения на момент commit: уже запущенный старый read не может забрать hint, выбор ждёт следующего снимка. Committed rename очищает свой завершённый target до reconciliation; защита незавершённых drafts от замены source сохраняется. Для нового/переименованного объекта явно выбирается результат и выполняется scroll-to-result; это намеренное пользовательское перемещение, а не восстановление прежнего scroll anchor. Не все nested-directory metadata/size caches инвалидируются owned hint, physical path aliases кроме trailing slash не разрешаются.

План — full snapshot diff, не kernel per-name incremental refresh/батч metadata pipeline. Он пока может требовать O(n) UI cache permutation и substantial two-snapshot memory; нет 100k/1M/native hardware/≤5ms/frame-budget/performance acceptance. Нет сохранения всех contexts при sorting/filtering/persistence, tree/columns modes, полного RTL/a11y/IME и reentrant destruction audit. Часть проверок специально моделирует namespace изменения; она не выдаётся за естественное воспроизведение редкого пользовательского race.

## Проверки

Pure tests: raw names, known replacement, monotonic non-reuse, selection drop, provisional identity, optional identity strengthening, birth conflict, duplicate rejection, overflow и lossless directory keys.

```bash
HICS_FM_SMOKE_REFRESH=1 python3 scripts/gui-smoke.py --output /tmp/refresh-list.png
HICS_FM_SMOKE_REFRESH=1 HICS_FM_SMOKE_REFRESH_GRID=1 \
  HICS_FM_SMOKE_NARROW=1 HICS_FM_REDUCED_MOTION=1 \
  python3 scripts/gui-smoke.py --output /tmp/refresh-grid.png
```

Private fixture имеет 123 исходных rows. Actual QML probe вводит prefix, выбирает файл и scroll position; добавляет имя/удаляет другое, нажимает F5 и делает повторные запросы. Требуются persistent index, cursor/selection/prefix и pixel offset сохранённого anchor, zero resets. Затем проверяются незавершённый rename draft/focus, controlled replacement с distinct inode, invalidated target/selection и отказ Enter без mutation. Переименование самого fixture directory вызывает настоящий read error и возврат: старый snapshot остаётся, recovery refresh возвращает данные. Наконец copy в этот же directory должен автоматически добавить row, не сбросить выбор, и оставить ровно один Begin/Step/Commit. Normal/narrow × list/grid проходят; draft/error frames просмотрены.

Это software/offscreen acceptance. Native Wayland clipboard gate остаётся непройденным, Paste этим не реализован; scope внешнего watcher описан отдельно в WATCHER.md. Все требования исходной спецификации и VIS supplement сохраняются.

Namespace regression commands:

```bash
HICS_FM_SMOKE_MKDIR=1 HICS_FM_SMOKE_RENAME=1 python3 scripts/gui-smoke.py --output /tmp/namespace.png
HICS_FM_SMOKE_MKDIR=1 HICS_FM_SMOKE_MKDIR_HIDDEN=1 HICS_FM_SMOKE_RENAME=1 HICS_FM_SMOKE_NARROW=1 HICS_FM_REDUCED_MOTION=1 python3 scripts/gui-smoke.py --output /tmp/namespace-hidden.png
HICS_FM_SMOKE_COPY_JOB=1 HICS_FM_SMOKE_COPY_MKDIR=1 HICS_FM_SMOKE_COPY_RENAME=1 python3 scripts/gui-smoke.py --output /tmp/namespace-picker.png
```

Namespace probes launch refresh immediately before commit admission, require zero model resets and a valid persistent index for an unrelated row after success. Scheduling is not forced at syscall boundaries; these probes do not prove every possible interleaving. Journal/data/conflict assertions remain active.


## Сохранение EntryId при внешней смене имени

Reconciliation сначала резервирует все совместимые raw-name matches. Затем новое имя может получить прежний ID по dev major/minor + inode + присутствующим birth time и mount ID, если этот ключ встречается ровно по одному разу в обоих полных snapshots и kind не изменился. Один ID никогда не выдаётся двум строкам. Проверяются duplicate old IDs; initial name-only/provisional identity не становится доказательством rename. Рабочие maps строятся вне Qt thread; на каждую уникальную physical key не создаётся отдельный Vec.

Это позволяет сохранить selection/cursor/persistent index при однозначном rename или обмене имён. При неоднозначных hard links внутри snapshots, отсутствующем birth/mount, отличающихся атрибутах либо занятом reserved ID перенос не выполняется. Это сопоставление наблюдений, **не** доказательство истории rename: unlink+hardlink/aliases вне snapshots, inode/mount reuse, восстановление файловой системы и изменившийся parent по-прежнему требуют полных capabilities/cookies/identity guards. nlink всего inode не запрашивается этим matcher; не заявляется обнаружение hard links за пределами view.

Worker строит обновления payload существующих строк. После patch/reorder Rust entries/visible/by_id/selection уже согласованы, затем C++ update_rows меняет cache name/URI/directory, сохраняя selected и id. Весь batch валидируется до публикации; только действительно изменённые contiguous rows получают dataChanged с payload roles. Обычный rename не вызывает reset/remove/reinsert той же identity. Публичное основание уведомления — [Qt QAbstractItemModel::dataChanged](https://doc.qt.io/qt-6/qabstractitemmodel.html#dataChanged); доступность полей и mask — [statx(2)](https://man7.org/linux/man-pages/man2/statx.2.html).

Context menu targetRow пересчитывается по targetIdentity после refreshApplied, а не остаётся закэшированным результатом Q_INVOKABLE. При исчезновении target меню закрывается. При однозначной смене имени меню может остаться открытым, следуя новому row; action не привязывается к старому ordinal.

Незавершённый RenameTarget immutable: если его ID исчез или новый raw name отличается от исходного, target инвалидируется с сохранением draft. Это предотвращает применение к уже известному устаревшему имени; не закрывает гонку между последним наблюдением и syscall. Type-ahead text сохраняется, но matched result для сменившего имя ID сбрасывается с предложением F3. Новый выбор/действие читает актуальный raw URI.

Pure checks добавлены для уникального raw rename/swap, сохранения selection, missing birth, changed birth, ambiguous observed hard links, provisional-ID reservation и duplicate old-ID rejection. C++ cache contract проверяет payload roles, unchanged selected/persistent index, no-op и отказ некорректного batch без частичной записи. GUI refresh fixture теперь дополнительно переименовывает selected item туда/обратно, проверяет постоянный index/ID/selection/cursor, согласованные Rust и Qt URI/name/selectedUris, открытое context menu и zero resets. Остальная replacement/draft/missing-return/copy acceptance сохраняется. Ожидается local fixture с доступными birth/mount observations; это не гарантия для всех файловых систем.

Type-ahead regression дополнительно запускает refresh немедленно после F3/Shift+F3 и Backspace, до публикации queued worker reply. Это проверяет replay текущего текста и направления на новом read generation; завершившийся валидный match не перезапускается без причины, background events не продлевают 1000 ms expiry. IME/editor/focus guards прежние. Отказы и платформенная матрица остаются в пределах прочих открытых gates.
