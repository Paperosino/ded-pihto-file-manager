# Явный retained-source intent в журнале

Новые retirement операции записывают `op.begin` версии 2 с явным
`"retirement":"retained_source"`. Остальные поля Begin и прежний
`kind:"rename"` сохранены. Обычные события остаются v1; v2 также допускает
типизированные anchor/restore события, описанные ниже. Версия относится к записи,
а не ко всему сегменту.

```json
{"v":2,"retirement":"retained_source","op":"01ARZ3NDEKTSV4RRFFQ69G5FAV","ts":"2026-11-28T00:00:00.000Z","k":"op.begin","kind":"rename","source":"file:///original/source","target":"file:///private/payload"}
```

V1 не содержит новых marker/evidence. V2 строго различает Begin retained_source,
StepDone с retained_anchor, коррелированный Begin restore_source с restore_of и
restore_claim, и StepDone с restore_result. Недопустимые сочетания и неизвестная
семантика отклоняются до append без repair; commit restore допускается только для
matching known evidence. Старые reader отклоняют незнакомые v2 формы fail-closed.
Старые записи без anchor читаются, но не получают автоматическое восстановление.

История retained-source выбирается исключительно по явному intent. Имя
`.hics-retained-*/payload` ничего не доказывает. Старые v1 записи не мигрируют,
не переписывают и не повышают до retirement по эвристике. Они доступны в
обычной истории событий и, пока требуют review, в recovery_entries. Это
сознательная граница совместимости: старый формат не позволяет отличить
намеренный retirement от обычного Rename в похожий каталог.
RecoveryEntry для нового intent передаёт `retirement:"retained_source"`, для
обычной/legacy записи поле отсутствует. UI может различать строки без имени
пути и без удаления pending операции из engine recovery/paused состояния.

Плановый target остаётся intended_payload. payload берётся только из
последнего StepDone.created; при неизвестном результате он остаётся null,
даже после Reviewed. Review не скрывает явно типизированную запись.
Историческая запись не даёт прав на unlink/purge или path-based restore.
restored устанавливается только отдельным коррелированным known restore commit;
committed обратный Rename недостаточен. Протокол, ограничения birth/namespace и
работающий пользовательский путь описаны в [RESTORE_SOURCE.md](RESTORE_SOURCE.md).

Выборка истории делает один проход для индекса последних StepDone по op и
один для Begin в исходном порядке; payload заимствуются, строки клонируются
только для возвращаемой страницы (не более 200 элементов).

Read-only inspection использует существующий snapshot: не создаёт отсутствующие
пути, не исправляет torn tail, не меняет байты и permissions. Неизвестная
полная запись вызывает ошибку без обрезания оставшихся данных.

Это реализация сценария MOVE и требований REQ-OPS-940/942/943 из
[спецификации операций](../spec/07-file-operations.md), включая явный reviewed
purge через `purge_source`; автоматического purge и полного crash-recovery нет.
Историческая запись сама по себе по-прежнему не даёт прав на удаление: purge
требует review, коррелированный intent и backend-проверку закреплённых якорей.

Проверки для оркестратора (в этом разделе cargo не запускался):

```sh
cargo test --offline --locked -p hics-fm-ops
cargo fmt --all -- --check
cargo clippy --offline --locked -p hics-fm-ops --all-targets -- -D warnings
```

Тесты покрывают mixed v1/v2 reopen без изменения старого prefix, неверные
комбинации schema/intent, неизвестный marker без repair, lookalike Rename,
known/unknown payload после review, inverse Rename без ложного restored,
read-only snapshot и сохранность torn tail.

Проверено root: отдельный ops-прогон и общий workspace audit прошли; общий аудит
содержит 620 libtest PASS, не 620 тестов одного журнала. GUI-проба v2 на 51 реальном
payload прошла в узком русском окне: реальные клики review, страницы 50/1,
сохранение данных, неизвестный confirmed location и переход по raw URI. Legacy v1
generic recovery navigation также прошла. Это синтетические журналируемые записи,
а не crash/restart физического cross-FS перемещения.
