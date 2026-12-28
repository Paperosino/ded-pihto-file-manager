# Проверка карты привилегий для ветки ownership

Проверены входы на 9a60edbd76241f427cc25859242eff0bafdf7226. Команда
`python3 -B scripts/check-security-tests.py` завершилась с ошибкой
`privilege map mismatch`. Между 10a85cf2 и 9a60edbd изменения проверяющего
скрипта, acceptance_contract.py, qa/security/privilege-map.json, реестра и
матриц SEC отсутствуют. Все семь ID ветки имеют исходный статус unassessed.
Это аудит состава проверок, без переприёмки исторических требований.

## Почему 96 пропусков и одна лишняя запись

Вход security_probes() содержит 195 уникальных имён (149 Rust, 35 script,
11 GUI), включая 14 явно перечисленных исторических требований без матриц.
В security_inventory() 100 непривилегированных имён и пустой список
привилегированных запусков. Пересечение содержит 99 имён.

В ebff428c тесты переехали в модули tests, а карта получила новые имена.
Два старых имени сохранились в REQ-SEC-022.json на строках 31 и 42.
Действующий resolve_stages() эти два переезда не учитывает.

| Тест | Фактический модуль | Последствие |
|---|---|---|
| device_alias_uses_path_handle | crates/hics-fm-vfs/src/mounts/volume.rs:145, mounts::volume::tests | Старое имя в ожидаемом списке, новое ошибочно считается лишним |
| recorded_parent_follows_descriptor_not_old_name | crates/hics-fm-backend-local/src/trash.rs:1411, trash::tests::info_bounds | Новое имя уже ожидается через REQ-SEC-020.json:105 и присутствует в карте, старое считается отдельным пропуском |

После ebff428c изменились матрицы SEC-001, 007, 020, 021 и 141. Карта с
этого коммита не менялась. Диагностическое сопоставление двух полных имён
оставляет **94 отсутствующие проверки и ноль лишних** из 194 уникальных.
Среди них 85 Rust (backend-local 31, backend-archive 17, qt 15, storage 13,
search 6, ops 2, vfs 1), GUI GALLERY и QUICKVIEW, а также семь script
(archive-edit, descriptor-trace, document-child, font-preview, media-preview,
preview-raster, thumbnail-isolation).

## Воспроизведение исходной разницы на 9a60edbd без запуска проб

Из hics-files на исходной версии 9a60edbd под непривилегированным пользователем. Скрипт только читает
файлы и печатает разницу. Он не меняет карту, не делает вывод о безопасности
отдельных проб и не заменяет штатную проверку.

```bash
PYTHONPATH=scripts python3 -B - <<'PY'
import collections, hashlib, os, runpy
assert os.geteuid() != 0
d = runpy.run_path("scripts/check-security-tests.py")
expected, actual = d["security_probes"](), d["security_inventory"]()
print(len(expected), len(actual), len(expected - actual), len(actual - expected))
aliases = {
    "rust:hics-fm-vfs:mounts::volume::device_alias_uses_path_handle":
        "rust:hics-fm-vfs:mounts::volume::tests::device_alias_uses_path_handle",
    "rust:hics-fm-backend-local:trash::info_bounds_tests::recorded_parent_follows_descriptor_not_old_name":
        "rust:hics-fm-backend-local:trash::tests::info_bounds::recorded_parent_follows_descriptor_not_old_name",
}
current = {aliases.get(x, x) for x in expected}
missing = current - actual
print(len(current), len(missing), len(actual - current))
print(collections.Counter(x.split(":")[0] for x in missing))
print(hashlib.sha256(("\n".join(sorted(missing)) + "\n").encode()).hexdigest())
print(*sorted(missing), sep="\n")
PY
```

SHA-256 списка из 94 строк с завершающим LF равен
`345aa7752b6566db1bd352209159cfb33f870041184507a2ad1cb9b6c3aa8e07`.

Дополнительно проверены команды 35 script через acceptance.commands,
command_files и check_no_privileged_commands. У каждой нашёлся проектный
скрипт, прямых запрещённых вызовов по штатному шаблону нет. root_marker
не нашёл пометок в crates/**/*.rs. Эти статические проверки не подтверждают
режимы запуска вложенных программ и существование точных имён в бинарнике.

## Исправление на ветке

После диагностики три независимых среза проверили по исходникам все 94 имени.

* [31 проверка локального провайдера](OWNERSHIP-INVENTORY-LOCAL.md).
* [39 проверок архивов, хранилищ, поиска, операций и VFS](OWNERSHIP-INVENTORY-STORAGE.md).
* [24 проверки Qt, скриптов и графических сценариев](OWNERSHIP-INVENTORY-UI.md).

По исходникам им достаточно обычного UID хоста. В двух случаях нужны
пользовательские пространства имён с изолированным монтированием, в том
числе UID 0 внутри userns. Это не разрешение на запуск с полномочиями
в исходном пространстве имён. При недоступности userns проверка должна
оставаться заблокированной. Условия запуска, включая native-sftp и 7z,
разобраны в таблицах. Таблицы отражают статическое ревью, а не прогон
194 проверок или повторную оценку прежних met.

Карта дополнена 94 именами из этих таблиц. Список до добавления проверен
по указанному выше SHA-256. Из исходных 100 записей не удалено ни одной.
В check-security-tests.py два точных соответствия применяются только для
неизменённых байтов матрицы REQ-SEC-022 с SHA-256
`3ae5c0ceeb44f25ce50d3f46eb950c226734b9223488612ed92c5019bae02c5b`.
Сама матрица и правила восстановления исторических протоколов не менялись.
Любая правка матрицы отключает эти соответствия. Сравнение множеств
сохраняет строгое равенство. Тесты проверяют и изменённый байт, и появление
нового имени за пределами карты.

Из hics-files в окружении с дисковым TMPDIR:

```bash
python3 -B scripts/check-security-tests.py
python3 -B scripts/test-oracles.py -k security
```

Получено 194 уникальных записи, 148 Rust, 35 script, 11 GUI, privileged=0.
Все три теста прошли. KVM с настоящей авторизацией существует отдельно от
обычной карты. Такой запуск требует выделенного job, поскольку внутри
гостя задействованы привилегированные операции. При добавлении матриц
SEC-061–063 потребуется отдельная проверка условий CI.
