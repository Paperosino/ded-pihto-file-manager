# Снимок выделенных источников для «Копировать в…»

При открытии диалога теперь фиксируются canonical raw URI **и наблюдавшаяся LocalIdentity** каждого выбранного видимого entry. Main selection, watcher updates и выбор назначения больше не превращают запрос в «скопировать того, кто сейчас занимает это имя». Это observation precondition, не source fd/capability и не снимок содержимого файла.

## Transport и границы

FolderModel.selectedSourcesJson — отдельный API. selectedUrisJson и стандартные clipboard formats остаются URI-only и не выдаются за проверенные copy snapshots. Root вызывает новый API один раз в showFor, CopyDialog сохраняет QString value, а каждое Start/Continue передаёт тот же snapshot.

Внутренний ephemeral JSON — массив records с полями uri и identity. URI выводится из raw EntryName, без display name. Identity содержит deviceMajor/deviceMinor (u32), inode/mount (u64 decimal strings) и birth {sec: i64 decimal string, nsec: integer < 10^9}. Optional mount/birth и отсутствующая целиком identity представлены null. Большие числа не теряют точность в JavaScript: UI читает только длину массива, не переписывает identity numbers через Number.

Codec проверяет набор полей после JSON parsing, типы/ranges, count/bytes, canonical URI policy и конфликтующие observations одного URI. Равные records deduplicated в исходном порядке. Bare URI arrays не принимаются как проверенный источник и не получают автоматического upgrade до текущего occupant. Missing identity не wildcard: это отказ элемента при preflight. Несовместимые records одного URI отклоняют весь request. Формат внутренний, не versioned public IPC/clipboard/persistence API; parser не является permission/authentication boundary.

Лимиты: ≤10 000 input records и ≤4 MiB всего serialized snapshot, включая identity. UI дополнительно ограничивает суммарные URI bytes до encoding; encoder проверяет budget до append каждого record. Это transport ceiling, не обещание ≤4 MiB resident RAM. Selection serialization всё ещё bounded synchronous Qt work; large-selection latency/async capture и delayed rendering по всей спецификации остаются открытыми. Неверная/слишком большая выборка отключает Start и показывает понятную причину; частичный silently truncated selection не исполняется.

## Проверки источника

CopyJob.parse_request возвращает Vec<Source>, а не Vec<Uri>. run_batch не имеет URI-only fallback. Для каждого источника fresh no-follow stat должен удовлетворить captured identity с existing LocalIdentity::matches_observation: dev/inode равны, известные birth/mount не исчезают/не меняются, неизвестные optional fields могут strengthen.

Непроверенный или изменившийся source даёт per-item error без OperationEngine.execute для этого элемента. Если отказали все sources, batch заканчивается с ошибками до space query/confirmation; требование подтвердить место не скрывает identity failure. Последняя metadata cancellation проверяется перед этим shortcut и остаётся Cancelled, а не Failed selection. В смешанной batch допустимые sources продолжаются, invalid sources не создают mutation records.

После принятого preflight stronger fresh identity передаётся в CopyFileOptions.expected_source; engine и native O_PATH source pin выполняют прежние повторные проверки перед публикацией. «Продолжить» при недостатке места заново проверяет исходный snapshot и не обходит source condition. Already committed files не удаляются при последующем отказе/отмене.

Report использует существующие HICS controls, palette/font/radii/opacity/reduced-motion policy. Source mismatch объясняется по-русски; summary различает «Завершено с ошибками», failed/copy counts и сохранённые результаты, вместо ложного success. UI не показывает внутренние device/inode numbers пользователю как обычную настройку.

## Что ещё не доказано/не реализовано

Нет FD lifetime от выделения/открытия диалога до native copy, parent/volume generation capabilities, durable target-directory pin на всю batch, opaque identity для всех backend types и полного adversarial filesystem matrix. Inode reuse при отсутствии birth, parent/path rebinding, hardlinks вне snapshots и mount changes не становятся решёнными от JSON record. Content changes того же inode до старта не запрещены этим identity predicate: это не immutable content/version snapshot. При внешнем rename source path может стать недоступным; implicit retarget по новому URI не делается, нужен новый выбор.

Рекурсивная copy/links/hardlink-group preservation, overwrite/merge/resume/Undo, journal rotation, large-selection performance, native IME/a11y и все FS/protocol gates исходного ТЗ остаются в scope. External clipboard URI-only offer не может автоматически считаться trusted captured identity; Paste и native clipboard interoperability этим не реализованы.

## Проверки

- Codec roundtrip raw invalid-UTF-8/LF URI, u64::MAX inode/mount и i64::MIN birth; missing identity сохраняется явно. Repeated identical URI dedup, contradictory identity rejected.
- Malformed types/ranges/fields/URI traversal, URI-only input, >10 000 records, >4 MiB input и metadata-inclusive encoder overflow rejected. Path-validation tests используют валидные snapshot records, чтобы не проходить из-за нерелевантной ошибки schema.
- Real batch: original удерживается под другим именем, replacement имеет distinct inode. Stale snapshot отказывается и при allow_low_space false/true, без space warning, target и mutation records. Missing identity также отказывается. В смешанном запросе valid source копируется, stale source нет; journal содержит только Begin/Step/Commit valid source.
- Controlled backend cancel во время последнего source stat даёт phase Cancelled с нулевыми failed/processed и без target/journal records. Это boundary injection, не естественный редкий kernel bug.
- GUI HICS_FM_SMOKE_COPY_GUARD=1: actual selection→Copy dialog→target chooser, затем main watcher stopped, main selection изменён и исходный путь заменён. Тот же frozen string остаётся в dialog; mouse Start должен показать identity error именно file2, а не копировать replacement или текущее новое выделение. Both contents/no output/no mutation records проверяются, затем fixture возвращается к исходному состоянию test actor.
- Normal/narrow reduced-motion frames: error report прокручен до результата и просмотрен, summary 1/1, copied 0, failed 1, поле данных/кнопки в доступной области. Software/offscreen acceptance; не native platform/AT-SPI/latency proof.

```bash
HICS_FM_SMOKE_COPY_GUARD=1 python3 scripts/gui-smoke.py --output /tmp/copy-source-guard.png
HICS_FM_SMOKE_COPY_GUARD=1 HICS_FM_SMOKE_NARROW=1 HICS_FM_REDUCED_MOTION=1 python3 scripts/gui-smoke.py --output /tmp/copy-source-guard-narrow.png
```

Механизм admission/native checks дополнительно описан в RENAME_PRECONDITIONS.md и COPY_UI.md. Все 1865 нормативных требований и VIS supplement сохраняются.

## Проверка назначения на открытом FD

CopyJob фиксирует LocalIdentity существующего direct directory при начале run_batch; отсутствие identity запрещает запуск. То же expected_target_parent передаётся всем файлам и KeepBoth попыткам. LocalBackend сравнивает known fields через matches_observation со statx открытого O_PATH parent FD до создания O_TMPFILE. Этот FD далее используется для публикации, поэтому повторное разрешение пути не перенаправляет публикацию после проверки. DestinationChanged означает отказ до публикации, журнал закрывает операцию Abort, не Uncertain; UI останавливает остаток задания без отката завершённых файлов.

Это не pin от момента выбора назначения и не persistent capability для всей batch. Переименование уже открытого каталога может оставить результат в переименованном исходном каталоге; последующая проверка engine по URI может обнаружить неопределённый результат. Проверка не доказывает защиту от inode reuse, всех mount aliases или изменения содержимого каталога. Runtime condition не сериализуется в CopyPolicy и не разрешает replay/recovery.
