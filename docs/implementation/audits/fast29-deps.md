# REQ-ENG-147 и REQ-ENG-149 • проверка обновлений на 3f7640ae

Оба требования остаются partial. SHA-256 Cargo.lock
`1336fc326b3c2a822d991cdad1c0aba19719f4d5934d78939fb564eb9381c7a3`
совпадает с [audit](../../qa/audit-20261228.json) и [deny](../../qa/deny-20261228.json).
Это сохранённый снимок RustSec 9cf119a0, без нового сканирования.
В нём deny сообщает 19 ошибок advisories, audit — 18 уязвимостей и 10 предупреждений.

## Что удалось разрешить офлайн

Для каждой строки в отдельной копии манифестов с исходным Cargo.lock
заменить только диапазон russh в crates/hics-fm-storage/Cargo.toml
с ~0.60.3 на указанный и выполнить соответствующую команду.

| Диапазон | Команда | Выбор Cargo сверх Rust 1.85 |
| --- | --- | --- |
| ~0.61.2 | `cargo +1.85.0 update --offline -p russh --precise 0.61.2` | crypto-bigint 0.7.12 и ctutils 0.4.9 требуют 1.87 |
| ~0.63.1 | `cargo +1.85.0 update --offline -p russh --precise 0.63.1` | те же, также ecdsa 0.17.1, elliptic-curve 0.14.3 и p521 0.14.1 требуют 1.87 |

Обе команды завершились с кодом 0. Это уточняет [предыдущий вывод](../SUPPLY_CHAIN.md)
о недоступности 0.63.1 в кэше. Оба кандидата требуют crypto-bigint ^0.7.3,
в локальных архивах диапазону соответствует только 0.7.12.
По диапазонам снимка 0.63.1 устраняет RUSTSEC-2026-0492, 0493 и 0494,
выбирает curve25519-dalek 5.1.0 для 0620, но для 0495 нужен russh ≥0.65.0.
Младший кандидат оставляет 0492 и выбирает curve25519-dalek 5.0.0-rc.0.
Ни один граф не перенесён в продукт.

## Сверка всех 28 записей на 04b3333d

Все 19 ID из deny есть в audit. Только audit показал девять записей,
отмеченных звёздочкой. В таблице приведены номера RUSTSEC с годом.
Пороги взяты из findings отчёта audit. Минимальный Rust для пороговых
версий проверен по rust_version локального индекса crates.io. Запись
индекса не гарантирует наличия архива для сборки офлайн.

| Пакет из Cargo.lock | Бюллетени | Исправление и препятствие |
| --- | --- | --- |
| crypto-bigint 0.7.0-rc.28 | 2026-0387 | ≥0.7.6 требует Rust 1.87. russh 0.60.3 фиксирует точную rc.28. |
| ctutils 0.4.2 | 2026-0385 | ≥0.4.4. И порог, и доступная 0.4.9 требуют 1.87. |
| curve25519-dalek 5.0.0-pre.6 | 2026-0620 | 5.1.0 доступна на 1.85, но russh 0.60.3 и ed25519-dalek 3.0.0-pre.6 независимо фиксируют =5.0.0-pre.6. |
| libsqlite3-sys 0.30.1 | 2026-0459 | ≥0.39.0 требует 1.88. rusqlite 0.32.1 требует ^0.30.1, в кэше максимум 0.36.0 для sys. |
| lru 0.12.5 | 2026-0002*, 2026-0253* | Пороги 0.16.3 и 0.18.2 соответственно. Единственный доступный tantivy 0.22.1 требует ^0.12.0, есть только lru 0.12.5. |
| rsa 0.10.0-rc.16 | 2023-0071* | ≥0.10.0. В графе через internal-russh-forked-ssh-key. Стабильного архива 0.10 нет, rc.16 ниже порога. |
| russh 0.60.3 | 2026-0492, 2026-0493, 2026-0494, 2026-0495 | Пороги 0.63.1, 0.61.1, 0.61.0, 0.65.0 соответственно. Последняя требует 1.89. Для первых трёх см. разрешение выше. |
| sevenz-rust 0.6.1 | 2026-0245, 2026-0246 | Нет исправления для уязвимости и предупреждения о прекращении поддержки. В backend-archive используются обычная и тестовая зависимости. |
| time 0.3.44 | 2026-0009 | ≥0.3.47. Диапазон ~0.3.44 в ops допускает обновление, но порог и доступная 0.3.55 требуют 1.88. |
| zbus 5.5.0 | 2026-0724 | ^5.19.1 либо ≥6.9.0, соответственно Rust 1.87 и 1.89. В backend-gvfs, cli и qt задано ~5.5.0, в кэше только 5.5.0. |
| zip 2.4.2 | 2026-0367, 2026-0368, 2026-0369, 2026-0429, 2026-0545, 2026-0548 | Первые пять требуют ≥9.0.0, последний ≥9.0.5. Оба порога объявляют 1.88. В backend-archive и search задано ~2.4.2, максимум в кэше 8.6.0. |

Остальные семь записей относятся к прекращению поддержки. В снимке
для каждой отсутствует исправленная версия. По обратным связям Cargo.lock
замена должна охватить следующих потребителей.

| Пакет | Бюллетень | Потребители |
| --- | --- | --- |
| chrono 0.4.46 | 2026-0543 | backend-archive, cli, qt, nt-time, object_store, russh-sftp, russh-util, suppaftp |
| humantime 2.4.0 | 2026-0542* | object_store |
| instant 0.1.13 | 2024-0384* | measure_time |
| ttf-parser 0.25.1 | 2026-0192* | lopdf |
| zbus_names 4.3.1 | 2026-0371* | zbus, zbus_macros |
| zvariant 5.9.2 | 2026-0370* | zbus, zbus_macros, zbus_names |
| zvariant_derive 5.9.2 | 2026-0372* | zvariant |

По §§4.1 и 9.3 главы 29 обновление MSRV требует отдельного PR мейнтейнера.
REQ-ENG-152 требует полный набор тестов и бенчмарков для major-обновлений. Пока
сохранены функции SFTP, текущие манифесты, lock и пустой ignore.

## Проверки

Четыре теста прошли. Новый тест проверяет, что локальная проверка contracts
отклоняет как строку с ID, так и таблицу с причиной MSRV. Оба изменения
вносятся только в память. Это проверка политики, она не закрывает advisory.

```sh
PYTHONPATH=scripts python3 -B -m unittest test-supply.Supply.test_advisory_exclusions test-supply.Supply.test_dependencies test-supply-scan.ScanTests.test_denials test-supply-scan.ScanTests.test_advisory_warning
git diff --check
```

### Дополнительная проверка на базе fc5b11f9

Выполнены три теста, все прошли. Расширенный test_union проверяет
синтетический случай с двумя ID у одной версии пакета. Общая находка
обоих сканеров сохраняет оба источника. Отдельное предупреждение unsound
из audit сохраняет собственный порог исправления. Повтор того же
предупреждения в одном отчёте отклоняется. test_audit и test_policy
проверяют ограничения настроек и недопустимость фильтрации.

```sh
PYTHONPATH=scripts python3 -B -m unittest test-supply-scan.ScanTests.test_union test-supply-scan.ScanTests.test_audit test-supply-scan.ScanTests.test_policy
git diff --check
```

### Проверка локальной зависимости вне сводок на fe710e87

В обоих массивах findings отсутствует suppaftp. Сверка Cargo.toml
и Cargo.lock подтвердила подмену crates.io на vendor/suppaftp 6.3.0
без поля source в lock. Для ENG-149 отдельно сохраняется проверка
RUSTSEC-2026-0271 из [описания патча](../../../vendor/suppaftp/HICS.md).
Она не меняет число записей в сводках сканеров.

В исходниках sync_ftp/mod.rs:847 и async_ftp/mod.rs:936 вызов
control_line с передачей ошибки предшествует write_all. В command.rs:110
проверяется окончание CRLF и отсутствие CR и LF внутри команды.
Проверка кода не доказывает результат на сокете. В тесте ftp_control
после отказов должны остаться только USER guest, RNFR old, CWD с допустимым
именем и NOOP. Тест охватывает синхронный клиент продукта. Асинхронный
клиент на сокете не проверен. Выполнение требует сборки и loopback,
поэтому включено в заявку ниже.

### Единая заявка интегратору

На интеграционном SHA из hics-files использовать установленный cargo-deny
0.22.3 и cargo-audit 0.23.0. DB указывает на локальный checkout RustSec,
используемый deny, OUT — новый приватный каталог на диске. Проверить
совпадение баз до сверки. Команды сохраняют диагностику обоих сканеров
при ненулевых кодах. Для сверки нужны исходные отчёты, архивные сводки
docs/qa имеют другой формат.

```sh
git rev-parse HEAD
git -C "$DB" rev-parse HEAD
sha256sum Cargo.lock deny.toml
deny_rc=0
audit_rc=0
cargo +1.99.0 deny --locked --offline --workspace --all-features --format json check advisories bans licenses sources >"$OUT/deny.jsonl" 2>&1 || deny_rc=$?
CARGO_NET_OFFLINE=true cargo-audit audit --no-fetch --db "$DB" --file Cargo.lock --json >"$OUT/audit.json" 2>"$OUT/audit.log" || audit_rc=$?
printf 'deny=%s audit=%s\n' "$deny_rc" "$audit_rc"
python3 -B scripts/supply_findings.py "$DB" "$OUT/deny.jsonl" "$OUT/audit.json" >"$OUT/findings.json"
```

Отдельно на том же SHA, независимо от кодов сканеров, проверить локальный
патч. При наличии протокола этого теста для того же графа и исходников
сверить его перед повторным запуском.

```sh
cargo +1.85.0 test --locked --offline -j1 -p hics-fm-storage --test ftp_control
```

Локально сканеры отсутствуют в PATH. Новый запуск, сборка, реальный PR
и общая приёмка не выполнены. Для ENG-147 нужны успешные четыре секции
на PR. Для ENG-149 открыты все 28 записей снимка, принятия риска нет.
Положительные тесты обработки отчётов не изменяют эти выводы.

## REQ-ENG-147 и REQ-ENG-149 • ограничения родительских пакетов на 862b2a6c

Для RUSTSEC-2026-0459 Rust 1.88 достаточен по декларации
`libsqlite3-sys 0.39.0`, но не для найденного пути через `hics-fm-meta`.
Это единственный потребитель rusqlite в корневом lock. Его диапазон
`~0.32.1` исключает обе найденные версии rusqlite с `^0.39.0` для sys.
Версии 0.41.0 и 0.41.1 требуют **Rust 1.89.0**. Нужно отдельно проверить
переход API и тесты метаданных. В кэше нет ни этих архивов, ни sys 0.39.0.

Для RUSTSEC-2026-0495 переход с `~0.60.3` на russh 0.65.x тоже требует
Rust 1.89. Версии 0.65.0 и 0.65.1 закрепляют опциональную rsa на
`=0.10.0-rc.18`, а 0.65.2–0.65.4 допускают стабильную `^0.10`.
При проверке RUSTSEC-2023-0071 нужно сверить разрешённый граф через
`cargo tree --locked --offline --workspace --all-features -i rsa`.
Само объявление опциональной зависимости не доказывает её активацию.
Для RUSTSEC-2026-0387 порог crypto-bigint 0.7.6 помечен yanked,
локальная 0.7.12 требует Rust 1.87 и исключена точной фиксацией в russh 0.60.3.

Проверка по локальному sparse-индексу из hics-files без сети и сборки

```bash
python3 -B - <<'PY'
import json
from pathlib import Path
for name, prefix in [('rusqlite', '0.41.'), ('russh', '0.65.'), ('crypto-bigint', '0.7.')]:
    key = f'{name[:2]}/{name[2:4]}/{name}'
    index = next(Path.home().glob('.cargo/registry/index/*/.cache/' + key))
    for raw in index.read_bytes().split(b'\0'):
        if not raw.startswith(b'{'):
            continue
        row = json.loads(raw)
        version = row['vers']
        if not version.startswith(prefix) or (name == 'crypto-bigint' and version not in ('0.7.6', '0.7.12')):
            continue
        cached = any(Path.home().glob(f'.cargo/registry/cache/*/{name}-{version}.crate'))
        print(name, version, row.get('rust_version'), row['yanked'], cached,
              [(d['name'], d['req'], d['optional']) for d in row['deps']
               if d['name'] in ('libsqlite3-sys', 'rsa')])
PY
```

1.89.0 — нижняя граница этих кандидатов. Полный граф не разрешался.
Закреплённый Rust 1.85.0 и lock сохранены. После отдельного обновления MSRV
и получения архивов нужны проверка API, тесты и оба сканера на итоговом SHA.
