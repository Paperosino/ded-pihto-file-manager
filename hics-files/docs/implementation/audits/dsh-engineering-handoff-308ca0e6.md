# Передача DSH: ENG-016, клавиатура, зависимости, миграция

## Исходные точки

- Рабочая ветка: `feat/dsh-engineering-acceptance`, исходный SHA
  `308ca0e63eb3a17d5f06567e6f6d65d2bed77364`.
- Прочитанный main на старте: `55f94392f02d837ac181d56d7515a87b43092f83`.
  Во время прохода main продвинулся до
  `ebc091301b106b1665c41307728c2b38bb4a8f01`; коммит `ebc09130` меняет только
  панель корзины Qt, файлы клавиатуры, аннотаций, колонок и восемь крейтов DSH
  не изменены. В main оставались незакоммиченные правки Codex в
  `crates/hics-fm-backend-local`; они не трогались.
- Восемь выделенных крейтов (`hics-fm-storage`, `hics-fm-backend-archive`,
  `hics-fm-core`, `hics-fm-search`, `hics-fm-meta`, `hics-fm-backend-gvfs`,
  `hics-fm-cli`, `hics-fm-testkit`) по общим файлам совпадали с main на старте
  и не изменились в `ebc09130`. В main дополнительно есть
  `crates/hics-fm-core/benches` и `crates/hics-fm-search/src/scope`; они не
  переносились и не затрагивались.
- На CDP/машине параллельно работал Codex: его общая `qa.lock` была занята
  тяжёлыми запусками, поэтому подтверждающий этап `agent_team.py verify`
  (cargo clippy/build/acceptance) не выполнялся в этом проходе.
- Волна HICS Team: `eng016-order-01`, каталог состояния
  `~/Prog/hics-team-o9x1xcz2`. Кандидат после collect:
  `7cb1cb8b013df28a2cf711ec146a3772095faa65` (ветка `feat/hics-eng016-order-01-candidate`).
  После collect волна независимо проаудирована (`VERDICT pass`) и
  запаркована: тяжёлый `verify` не выполнялся и ожидает интегратора.
  Состояние волны и worktree сохранены:
  `~/Prog/hics-team-o9x1xcz2`.

## Что сделано

### REQ-ENG-016

- Измерено: 196 файлов восьми крейтов, `classified=2256`, `skipped=163`,
  `affected=77`, `inversions=178`. По крейтам: storage 57, backend-archive 44,
  core 36, search 22, meta 11, backend-gvfs 5, cli 2, testkit 1.
- Устранены все 178 обратных переходов: после правок
  `files=196 classified=2256 skipped=163 affected=0 inversions=0`.
- Изменено 77 файлов (72 не-тестовых + 5 тестовых). Порядок групп:
  `use` → `const/static` → типы/трейты → `impl` → свободные функции →
  `#[cfg(test)] mod tests`. Перенесены целые top-level элементы с атрибутами,
  документацией и связанными комментариями; публичный API, видимость и
  поведение не менялись.
- Добавлен детерминированный инструмент `scripts/rust-order-reorder.py` и
  тест `scripts/test-rust-order-reorder.py` (8 проверок). Он использует
  лексический разбор верхнего уровня, сохраняет порядок `macro_rules!` и
  макро-вызовов как жёсткие барьеры, не пересекает их и проверяется
  существующим `syn`-анализатором `qa/rust-contracts` на контрольном дереве.
- Единственный остаточный случай внутри восьми крейтов —
  `crates/hics-fm-storage/src/metrics.rs`: после `tokio::task_local!` есть
  `struct` после функций. Вручную перенесены четыре функции `leaving`, `emit`,
  `scheme`, `kind` (они не ссылаются на определённый макросом элемент
  `CURRENT`) на позицию после макроса; макрос остаётся до `impl Sample`.
  Это документированный случай, не автоматическое исключение инструмента.
- Проверки: `rust-order report` — 0 инверсий; `rustfmt --check` — 0 отличий;
  для всех 77 файлов совпадает мультимножество непустых строк до/после;
  инструмент проверил синтаксический разбор и сохранение элементов.
- Остаток вне восьми крейтов на текущем main: 339 обратных переходов в 149
  файлах (qt 121/49, backend-local 102/50, vfs 66/23, ops 50/27). Подробный
  перечень — в `dsh-eng016-308ca0e6-remaining.md`.
- Итог по REQ-ENG-016: **PARTIAL** (весь workspace ещё не упорядочен; восемь
  крейтов DSH приведены к 0).

### REQ-KBD-001 и REQ-KBD-131

- Сопоставлены актуальные файлы main (`qa/keyboard/acceptance.py`,
  `equivalence.py`, `extended.sh`, `grouping.cpp`, `keymap.py`,
  `navigation-keys.cpp`, `split.cpp`, QML). Статическая приёмка main:
  `acceptance.py` — 114 PASS, 0 FAIL/GAP; `equivalence.py` — 67 QML-файлов,
  73 `UNCOVERED`, 0 `exception_gaps`, 144 `standard_control_unverified`,
  итог `NOT PROVEN`. В `tests/keyboard/EXCEPTIONS.md` 29 строк §13.
- В `qa/keyboard/surfaces.cpp` и `qa/keyboard/surfaces.sh` добавлены
  клавиатурные сценарии 17–22; все они проверяют конечный файловый/UI-результат
  и отрицательный контроль:
  - 17: Alt+Enter → Properties → Edit metadata → Add tag → `keyboard-tag`;
    проверен xattr `user.xdg.tags`, закрытие диалогов и возврат фокуса.
  - 18: создание пользовательского поля `custom=5` через клавиатуру; проверен
    xattr `user.hics.fields`.
  - 19: недопустимый тег `bad,tag` отклонён; проверено, что xattr не изменился
    относительно состояния до запуска, и фокус вернулся.
  - 20: Details (`Ctrl+2`), палитра команд `propertyColumn`, выбор колонки
    `tags`, примениние; проверено per-folder сохранение `propertyId` при
    переходе между папками `child` и `second`.
  - 21: недоступная закладка `file:///work/missing` остаётся в списке; при
    Enter показана явная ошибка, каталог не изменён, `bookmarks.toml` сохранён.
  - 22: архив `archive:///work/home/sample.zip!/` открыт с клавиатуры
    (`Ctrl+L`, URI, Enter), закреплён через `Ctrl+D` и подтверждение имени;
    проверен URI в `bookmarks.toml`.
- Регрессия: сценарии 12–16 прошли; полный `qa/keyboard/surfaces.sh`
  (12–22) — PASS; существующий `qa/shortcut-remap/run.sh` (KBD-133) —
  `PASS GUI shortcut conflict and live hidden remap` и
  `PASS GUI persisted hidden remap and retired default`.
- Проверки выполнены на существующем бинарнике
  `/var/tmp/dpfm/target-base/debug/hics-fm-app` SHA-256
  `d1327d11c7a0b5777c38dfc6bfae8df2800459c44e0066fddbb4294116c5d7c3` (сборка 28.12.2026 23:16 МСК); файлы QML, аннотаций,
  колонок и мест не меняются в main после `55f94392` до `ebc09130`.
  Это проверка текущего продукта и тестов, а не сборка нового кандидата:
  пересборка и полный GUI-прогон остаются интегратору.
- Итог: **PARTIAL**. Новые сценарии снимают часть пробелов §8.2.1–2 и
  §8.2.5 (VIEW-102/108, SRC-102, ARCV-171, META-141/142), но полная матрица
  эквивалентов (73 статических `UNCOVERED`, 144 непроверенных стандартных
  контролов), 29 исключений §13, остальные §8.2.3/4/6, NET-163, KBD-133,
  API-123, INT-191/192 и §8.2.7 остаются открытыми. Требования не переводились
  в `met`.

### REQ-ENG-147 и REQ-ENG-149

- Локальные доказательства актуальны: SHA-256 `Cargo.lock`
  `1336fc326b3c2a822d991cdad1c0aba19719f4d5934d78939fb564eb9381c7a3`
  совпадает с `docs/qa/deny-20261228.json` и `audit-20261228.json`; база
  RustSec `9cf119a0`. `cargo deny` (все четыре секции) даёт 19 ошибок
  advisories и 0 в bans/licenses/sources; `cargo audit` — 18 уязвимостей и
  10 предупреждений (8 unmaintained, 2 unsound).
- Полный разбор, цепочки, исправленные версии и минимальный Rust — в
  `dsh-dependencies-308ca0e6.md`.
- Ключевой блокер: ни одно исправление уязвимостей не совместимо с MSRV 1.85.
  Минимальные исправленные версии требуют Rust 1.87–1.89:
  `zbus 5.19.1` / `russh 0.63.1` (1.85 только частично, но их зависимости
  `crypto-bigint`/`ctutils` требуют 1.87), `time 0.3.47` и `zip 9.0.5` (1.88),
  `russh 0.65.0`, `rusqlite 0.41.0`/`libsqlite3-sys 0.39.0` (1.89).
  `chrono` и `sevenz-rust` не имеют исправленных выпусков и требуют замены
  или отдельного архитектурного решения.
- `Cargo.lock`, `Cargo.toml`, `deny.toml` и MSRV не изменялись; ignore не
  добавлялся. Предложенные правки manifest-файлов и порядок проверки — в
  отчёте по зависимостям.
- Итог: **BLOCKED_EXTERNAL / PARTIAL** до решения владельца о MSRV и замене
  двух библиотек; ENG-149 нельзя закрывать без повторного полного `deny/audit`.

### REQ-ENG-162

- Проверены `scripts/config-migration.py` и
  `scripts/test-config-migration.py`: снимок профиля с провенансом,
  отказ от того же/будущего MAJOR, проверка SHA снимка, запуск `--diagnose`
  и `--places --json`, проверка неизменности файлов после чтения.
- В тестовую часть добавлены проверки: повреждённая конфигурация
  отклоняется без изменения снимка; повторная проверка идемпотентна и
  сохраняет неизвестные/пользовательские значения; невалидная и будущая
  версия manifest отклоняются; снимок без ожидаемых конфигурационных файлов
  отклоняется. Все 5 тестов проходят (в рабочей копии).
- Реального предыдущего MAJOR-выпуска нет: версия 0.1.0, тегов нет, CHANGELOG
  содержит только Unreleased. Фиктивный релиз и тег не создавались.
- Итог: **BLOCKED_EXTERNAL / PARTIAL** до появления реального профиля
  предыдущего MAJOR; проверяемая часть готова.

## Коммиты

Кандидат волны (коммиты после collect):
```
40c05e474926a745c3f1cf6211849eeb6674be37  test(ci): eng016-order-01 tests slice
3064d5f50b56b1db5df1cf2ee8428b809b075ee9  feat(ops): eng016-order-01 engine slice
3ebff7c228c6e8f5ebd5168e8584ef48a3c90e52  ci: integrate tests slice
7cb1cb8b013df28a2cf711ec146a3772095faa65  ci: integrate engine slice
```

Коммиты ведущего в рабочей ветке:
```
bbf563f152af99e3f6d47ccabb453ac9878b41cc  chore(ci): add safe Rust top-level order helper
59058b795d1125db532afdd01d978bdc3fc43222  test(ci): cover keyboard metadata, columns, favorites and archives
8ddfcd3e6bf05ff54c3dbef447df345c7ff9d18c  test(ci): harden previous-major migration gate
```

Коммит с этой документацией — отдельный; финальный HEAD ветки указан в
итоговой передаче.

## Тяжёлые проверки для интегратора

1. Кандидат `7cb1cb8b013df28a2cf711ec146a3772095faa65` перенести в main
   выборочно (четыре коммита выше) или применить diff. Штатный
   `agent_team.py verify` в этом проходе не выполнялся; волна запаркована,
   поэтому команда `verify` для неё уже недоступна. Эквивалентные проверки
   выполнить в рабочей копии интегратора под свободным `qa.lock`:
   `cargo fmt --all -- --check`,
   `cargo clippy --workspace --locked --offline --all-targets -- -D warnings`,
   `cargo build --offline --locked -p hics-fm-app -p hics-fm-cli`,
   `python3 -B scripts/acceptance.py --verify --base 308ca0e6`.
   Независимый аудит кандидата уже выполнен (`VERDICT pass`) и записан в
   состоянии волны; он не заменяет тяжёлые проверки.
2. После переноса в main — штатная приёмка
   `python3 -B scripts/acceptance.py` и полный `cargo fmt/clippy/test`.
3. Для клавиатуры пересобрать `hics-fm-app` из перенесённого кода и повторить
   `bash qa/keyboard/surfaces.sh APP OUT` (12–22) и
   `bash qa/shortcut-remap/run.sh APP OUT`.
4. Для зависимостей — после решения по MSRV: `cargo update` только в
   отдельной рабочей копии, затем
   `cargo deny --locked --offline --workspace --all-features --format json
   check advisories bans licenses sources` и
   `cargo audit -d <local db> --json --file Cargo.lock`; сверить bans.

## Остаточные риски

- Инструмент порядка — лексический разбор верхнего уровня, не полный
  синтаксический анализатор; он проверен на 196 файлах и `syn`-анализаторе,
  но его нужно применять с существующим `rust-order` и `rustfmt`, особенно
  при макро-барьерах.
- Кандидат ENG-016 не проходил cargo build/clippy/test; проверена только
  синтаксическая перестановка, `rustfmt` и `syn`-инвентарь.
- Клавиатурные сценарии проверены на существующем бинарнике и текущем QML
  main; требуется повтор на пересобранном кандидате.
- В main параллельно продолжает работу Codex; перед переносом сверить
  `git diff` и повторить `rust-order` на актуальном main.
