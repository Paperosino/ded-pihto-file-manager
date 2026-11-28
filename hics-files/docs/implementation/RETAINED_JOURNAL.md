# Явный retained-source intent в журнале

Новые retirement операции записывают `op.begin` версии 2 с явным
`"retirement":"retained_source"`. Остальные поля Begin и прежний
`kind:"rename"` сохранены; StepDone, Reviewed и обычные операции остаются
записями версии 1. Версия относится к записи, а не ко всему сегменту.

```json
{"v":2,"retirement":"retained_source","op":"01ARZ3NDEKTSV4RRFFQ69G5FAV","ts":"2026-11-28T00:00:00.000Z","k":"op.begin","kind":"rename","source":"file:///original/source","target":"file:///private/payload"}
```

Допускаются только две комбинации: v1 без retirement marker и v2 Begin Rename
с marker retained_source. Неизвестная версия/marker, marker на другом типе
операции или событии и v2 без marker отклоняются до записи. Старый reader,
принимающий только v1, также откажет в открытии нового сегмента, а не начнёт
интерпретировать retirement как обычный rename.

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
restored пока всегда false: даже committed обратный Rename не устанавливает
связь с конкретным retirement и не доказывает состояние объекта. Для этого
нужен отдельный типизированный descriptor-anchored restore протокол.

Выборка истории делает один проход для индекса последних StepDone по op и
один для Begin в исходном порядке; payload заимствуются, строки клонируются
только для возвращаемой страницы (не более 200 элементов).

Read-only inspection использует существующий snapshot: не создаёт отсутствующие
пути, не исправляет torn tail, не меняет байты и permissions. Неизвестная
полная запись вызывает ошибку без обрезания оставшихся данных.

Это частичная реализация сценария MOVE и требований REQ-OPS-940/942/943 из
[спецификации операций](../spec/07-file-operations.md), не реализация purge,
автоматического восстановления или полного crash-recovery.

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
