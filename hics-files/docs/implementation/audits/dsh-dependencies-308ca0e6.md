# REQ-ENG-147 / REQ-ENG-149 · RustSec и deny (DSH-проход)

## Норматив и исходные данные

- `docs/spec/29-engineering-guidelines.md` §9.2: `cargo deny check` на каждый PR
  по всем четырём секциям (`REQ-ENG-147`); каждый `RUSTSEC` advisory либо
  исправлен, либо явно принят в `deny.toml` с датой и планом (`REQ-ENG-149`).
- SHA-256 `Cargo.lock`:
  `1336fc326b3c2a822d991cdad1c0aba19719f4d5934d78939fb564eb9381c7a3`.
  Он совпадает с локальными `docs/qa/deny-20261228.json` и
  `docs/qa/audit-20261228.json`; база RustSec `9cf119a0`.
- `cargo deny --workspace --all-features` (все четыре секции): advisories —
  19 ошибок; bans/licenses/sources — 0 ошибок (bans имеет 2 предупреждения).
- `cargo audit` по тому же lock: 18 уязвимостей и 10 предупреждений
  (8 unmaintained, 2 unsound), всего 28 записей. Разница с deny — 9
  дополнительных записей, перечисленных ниже.

## Атомарные условия

- REQ-147: `cargo deny` проходит по advisories/bans/licenses/sources — FAIL на
  текущем lock: 19 ошибок advisories; остальные три секции проходят.
- REQ-149: каждый RUSTSEC advisory исправлен или явно принят с датой и планом —
  FAIL: `ignore = []`, 19 открытых ошибок deny (и дополнительные 9 записей
  cargo-audit); без MSRV/замен закрытие невозможно.
- Изменение Cargo.lock/Cargo.toml/MSRV/deny.toml запрещено без согласования —
  соблюдено.

## 19 ошибок advisories

| ID | Пакет | Версия | Тип | Характер цепочки | Исправлено | Минимальный Rust | Решение |
|---|---|---|---|---:|---|---:|---|
| RUSTSEC-2026-0543 | chrono | 0.4.46 | unmaintained | прямая в archive/cli/qt | нет | — | замена/архитектурное решение |
| RUSTSEC-2026-0387 | crypto-bigint | 0.7.0-rc.28 | vuln | транзитивная через russh → internal-russh-forked-ssh-key → elliptic-curve → ecdsa | >=0.7.6 | 1.87 | обновление после MSRV |
| RUSTSEC-2026-0385 | ctutils | 0.4.2 | vuln | транзитивная через crypto-bigint | >=0.4.4 | 1.87 | обновление после MSRV |
| RUSTSEC-2026-0620 | curve25519-dalek | 5.0.0-pre.6 | vuln | транзитивная через russh/ed25519-dalek | >=5.1.0 | 1.85, но зафиксирована текущим russh | обновление russh/ed25519-dalek |
| RUSTSEC-2026-0459 | libsqlite3-sys | 0.30.1 | vuln | транзитивная через rusqlite → meta | >=0.39.0 | 1.88 (libsqlite3-sys); rusqlite >=0.41 — 1.89 | обновление rusqlite до >=0.41 |
| RUSTSEC-2026-0492 | russh | 0.60.3 | vuln | прямая в storage | >=0.63.1 | 1.85 (но новые зависимости — 1.87+) | обновление russh |
| RUSTSEC-2026-0493 | russh | 0.60.3 | vuln | прямая в storage | >=0.61.1 | 1.89 для полного набора | обновление russh |
| RUSTSEC-2026-0494 | russh | 0.60.3 | vuln | прямая в storage | >=0.61.0 | 1.89 для полного набора | обновление russh |
| RUSTSEC-2026-0495 | russh | 0.60.3 | vuln | прямая в storage | >=0.65.0 | 1.89 | обновление russh |
| RUSTSEC-2026-0245 | sevenz-rust | 0.6.1 | vuln | прямая в archive | нет | — | замена/архитектурное решение |
| RUSTSEC-2026-0246 | sevenz-rust | 0.6.1 | unmaintained | прямая в archive | нет | — | замена/архитектурное решение |
| RUSTSEC-2026-0009 | time | 0.3.44 | vuln | прямая в ops | >=0.3.47 | 1.88 | обновление после MSRV |
| RUSTSEC-2026-0724 | zbus | 5.5.0 | vuln | прямая в backend-gvfs/cli/qt | ^5.19.1 или >=6.9.0 | 1.87 / 1.89 | обновление после MSRV |
| RUSTSEC-2026-0367 | zip | 2.4.2 | vuln | прямая в archive/search | >=9.0.0 | 1.88 | обновление после MSRV |
| RUSTSEC-2026-0368 | zip | 2.4.2 | vuln | прямая в archive/search | >=9.0.0 | 1.88 | обновление после MSRV |
| RUSTSEC-2026-0369 | zip | 2.4.2 | vuln | прямая в archive/search | >=9.0.0 | 1.88 | обновление после MSRV |
| RUSTSEC-2026-0429 | zip | 2.4.2 | vuln | прямая в archive/search | >=9.0.0 | 1.88 | обновление после MSRV |
| RUSTSEC-2026-0545 | zip | 2.4.2 | vuln | прямая в archive/search | >=9.0.0 | 1.88 | обновление после MSRV |
| RUSTSEC-2026-0548 | zip | 2.4.2 | vuln | прямая в archive/search | >=9.0.5 | 1.88 | обновление после MSRV |

Исправленные версии и `rust-version` сверены по локальному индексу crates.io
(`~/.cargo/registry/index/.../.cache`), без сетевого обновления. Данные
показывают, что ни одно исправление уязвимостей не совместимо с MSRV 1.85:
минимально нужен 1.87; для полного набора `russh` — 1.89, для
`rusqlite/libsqlite3-sys` — 1.89.

## Дополнительные записи cargo-audit (вне 19 ошибок deny)

- `RUSTSEC-2026-0542` humantime 2.4.0 (unmaintained) — через object_store →
  storage.
- `RUSTSEC-2024-0384` instant 0.1.13 (unmaintained) — через measure_time →
  tantivy → search.
- `RUSTSEC-2026-0002` и `RUSTSEC-2026-0253` lru 0.12.5 (unsound) — через
  tantivy → search.
- `RUSTSEC-2026-0192` ttf-parser 0.25.1 (unmaintained) — через vendored
  lopdf → search.
- `RUSTSEC-2026-0371` zbus_names, `RUSTSEC-2026-0370` zvariant,
  `RUSTSEC-2026-0372` zvariant_derive (unmaintained) — через zbus.
- `RUSTSEC-2023-0071` rsa 0.10.0-rc.16: запись есть в `Cargo.lock`, но
  `cargo tree -i rsa --all-features` не показывает активной цепочки для
  текущих features (нужен независимый разбор перед закрытием).

## Что не делалось и почему

`Cargo.lock`, `Cargo.toml`, `deny.toml`, `rust-toolchain.toml` не изменялись;
`ignore` не добавлялся; `cargo update` не запускался; MSRV не менялся.
Требуется решение владельца/Codex о повышении MSRV и о замене `chrono` и
`sevenz-rust` (исправленных выпусков у них нет).

## Предлагаемый план (отдельный патч после решения)

1. Поднять MSRV до 1.89 отдельным коммитом (только `rust-toolchain.toml` и
   необходимые исправления, как требует §9.3); либо, если 1.89 неприемлем,
   зафиксировать, что ни один advisory нельзя закрыть без увеличения MSRV.
2. В отдельной рабочей копии изменить ограничения:
   - `crates/hics-fm-storage/Cargo.toml`: `russh ~0.60.3` → `~0.65.0`;
   - `crates/hics-fm-ops/Cargo.toml`: `time ~0.3.44` → `~0.3.47`;
   - `crates/hics-fm-backend-archive/Cargo.toml` и
     `crates/hics-fm-search/Cargo.toml`: `zip ~2.4.2` → `~9.0.5`;
   - `crates/hics-fm-backend-gvfs/Cargo.toml`, `crates/hics-fm-cli/Cargo.toml`,
     `crates/hics-fm-qt/Cargo.toml`: `zbus ~5.5.0` → `~5.19.1`;
   - `crates/hics-fm-meta/Cargo.toml`: `rusqlite ~0.32.1` → `~0.41.0`;
   - транзитивные `crypto-bigint >=0.7.6`, `ctutils >=0.4.4`,
     `curve25519-dalek >=5.1.0` — через новый `russh`, проверить lock.
3. Для `chrono` и `sevenz-rust` выбрать замену (или зафиксировать отдельное
   решение владельца); без этого полный ENG-149 невозможен.
4. Обновить `deny.toml` (bans/skip-причины, привязанные к старым версиям) и
   пересобрать lock; запустить `cargo deny` по всем секциям и `cargo audit`;
   пересчитать тесты/API после обновлений. Всё это — в изолированной копии,
   не в общем checkout.

Предлагаемый статус: **BLOCKED_EXTERNAL / PARTIAL** (ENG-147, ENG-149).
Без решения по MSRV и замены двух библиотек закрытие было бы ложным.

Черновой manifest-патч (не применён и не проверен сборкой) приложен как
`dsh-dependencies-308ca0e6-proposed-manifests.diff`; он включает повышение
MSRV до 1.89 и обновление перечисленных прямых зависимостей. `Cargo.lock`,
`deny.toml`, тесты и код под API-изменения в него не входят — их нужно
получить и проверить в отдельной рабочей копии после решения владельца.
