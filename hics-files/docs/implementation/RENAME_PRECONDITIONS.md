# Проверка выбранного источника перед переименованием

Развивает REQ-VFS-037/057 и существующий journaled rename. Это captured observation + fresh checks; не атомарный compare-by-inode namespace protocol. Полные capabilities/parent identity и вся race/security matrix ещё открыты.

## Сквозной путь

1. prepareRename сохраняет raw name/URI/EntryId и optional LocalIdentity показанного source в immutable RenameTarget. Метаданные не читаются синхронно на Qt thread. No-op Enter остаётся без IO/операции.
2. При изменении имени renameEntry требует сохранённую LocalIdentity; при её отсутствии оставляет draft и инструкцию cancel→F5→выбрать заново. Непроверенная запись не получает разрешение переименовать текущий occupant имени. Автоматическое async pinning при открытии редактора ещё требуется.
3. Namespace request передаёт `(source URI, captured identity)` в process-shared OperationEngine. Mutation::Rename содержит expected_source. UI всегда передаёт Some; низкоуровневые engine callers могут не иметь более раннего snapshot, тогда admission использует freshly observed source.
4. Engine после очередей/своих parent locks выполняет свежий no-follow stat. Captured expectation проверяется **до Begin**. Мismatch → SourceChanged, без записей операции/namespace mutation. Journal file при lazy engine init может быть создан пустым; это не запись Begin.
5. После durable Begin backend вызывается с RenameFlags::NoReplaceChecked и fresh admission identity. Отсутствие нужной identity/unsupported checked policy не деградирует в unguarded engine rename.
6. LocalBackend удерживает parent descriptors, открывает source через O_PATH|O_NOFOLLOW|CLOEXEC без открытия содержимого и сравнивает AT_EMPTY_PATH statx pinned inode с ожиданием. Затем fresh no-follow stat имени в закреплённом source parent должен совпасть с pinned observation. Проверка/deadline/cancellation предшествуют renameat2(RENAME_NOREPLACE).
7. Обнаруженное несовпадение здесь → SourceChanged → Begin+Abort, без Step/Commit. Backend source pin живёт до выхода из syscall scope. Один shared namespace::opened helper используется copy и rename; open flags/ownership copy не менялись.
8. После успешного syscall cancellation не скрывает результат. Engine по-прежнему получает fresh target observation; дополнительно сравнивает полную fresh local identity, включая известный mount. Несоответствие/невозможная observation требуют Uncertain/recovery, а не ложного Abort «ничего не произошло». Сам syscall не откатывается этим кодом.

UI SourceChanged сохраняет draft/focus и показывает plain Russian explanation в существующем HICS NewFolderEditor/Theme.error. Сообщение «Переименование не выполнялось» используется для typed pre-commit SourceChanged. Для Uncertain остаётся отдельное сообщение «Файлы могли измениться». Операции не подменяются успешным toast.

## Поля ожидания

LocalIdentity::matches_observation — однонаправленный predicate. Device major/minor и inode должны совпасть. Известные expected birth/mount должны присутствовать и совпасть; unknown expected optional поля могут укрепиться свежими данными. Это отличается от более слабого provisional view reconciliation и не использует display name/путь как доказательство физической идентичности.

mtime/size не являются rename identity: запись содержимого того же inode сама по себе не запрещает переименование. Inode-only expectation без birth может не обнаружить reuse до native pin; отсутствие сильных полей не выдаётся за полную защиту. После admission backend получает более сильное freshly observed expectation.

## Что этим не решено

Linux renameat2 имеет атомарный RENAME_NOREPLACE для **назначения**, но не принимает expected source inode. Проверка имени и rename — два syscall: внешний writer всё ещё может заменить source после последнего stat. O_PATH удерживает inode и предотвращает его освобождение на время backend scope, но не блокирует namespace writers. Нельзя называть это race-free conditional source rename. Post-observation помогает не объявлять обнаруженное несоответствие Commit, но не гарантирует отсутствие уже произошедшего изменения/автоматический rollback.

Нет source fd lifetime от момента выбора/открытия редактора до engine admission, parent identity/volume generation preconditions от UI, openat2 containment всего parent walk, directory-entry cookie identity, alias/hardlink outside-view resolution, полного cross-backend opaque identity API и всех adversarial rename interleavings. Parent descriptor pinning защищает уже открытый каталог, а не доказывает неизменность pathname до его открытия. Journal observed ObjectIdentity сохраняет dev/inode/birth, но ещё не весь captured source/parent/mount capability contract.

Raw VFS RenameFlags::NoReplace остаётся низкоуровневой unguarded-source операцией; engine/UI используют checked form. Не реализованы overwrite/merge/cross-filesystem moves, recursive operations, Undo и автоматический recovery rollback. Все исходные нормативные требования сохраняются.

## Проверки

- VFS identity table: optional strengthening допускается; известные birth/mount не могут исчезнуть, device/inode/birth/mount mismatch отказывается.
- LocalBackend real filesystem: original удерживается под другим именем (distinct inode гарантирован), replacement не переименовывается при stale condition; затем intentional fresh/weak-optional observation корректно переименовывает replacement. Data оригинала и replacement сохраняются.
- Symlink: file-target identity не разрешает переименовать link; link identity разрешает, outside data не меняются.
- Engine до Begin: stale captured source возвращает SourceChanged, файл журнала пуст, pending recovery нет, оба объекта сохранены.
- Controlled engine→backend boundary: fixture меняет source только после проверки durable Begin, реальный backend отказывает; ровно Begin+Abort одного op, без false Step/Commit. Это детерминированный injected interleaving, не естественное воспроизведение редкой гонки и не проверка окна после последнего stat.
- GUI `HICS_FM_SMOKE_RENAME_GUARD=1`: actual QML F2 editor, сохранённое имя/draft, stopWatching перед controlled replacement, затем Enter. Отказ должен прийти по expected-source chain независимо от watcher invalidation. Проверяются draft/focus, оба contents, отсутствие target и mutation journal records. Fixture возвращается в исходное состояние test actor; его direct file changes не выдаются за product operations.
- Normal и 640×480 reduced-motion проходят. Narrow error frame просмотрен: существующие HICS surface/font/radii/colors, текст переносится, кнопки/поле доступны. Это software/offscreen, не native IME/Wayland/AT-SPI/performance acceptance.

```bash
HICS_FM_SMOKE_RENAME_GUARD=1 python3 scripts/gui-smoke.py --output /tmp/rename-guard.png
HICS_FM_SMOKE_RENAME_GUARD=1 HICS_FM_SMOKE_NARROW=1 HICS_FM_REDUCED_MOTION=1 python3 scripts/gui-smoke.py --output /tmp/rename-guard-narrow.png
```

Первичные API: [rename(2)](https://man7.org/linux/man-pages/man2/rename.2.html), [statx(2)](https://man7.org/linux/man-pages/man2/statx.2.html). No-clobber destination и observed source checks — разные гарантии; все требования/VIS supplement и перечисленные незавершённые gates остаются в scope полной реализации.
