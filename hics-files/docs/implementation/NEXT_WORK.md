# Очередь разработки

Приоритет задают последняя задача пользователя и риск потери данных. Проверяй состояние по Git и реестру. Удаляй из очереди принятый пункт со ссылкой на итоговую запись. Заблокированный пункт сохраняй с условием возврата и выбирай независимый следующий шаг.

[Контекстные команды и вставка](sessions/20261220T232206Z.md) приняты для локальных путей. Продолжить соседние функциональные требования главы 13 по ошибкам и конфликтам. Проверить открытые ID по реестру. Не переносить замеры локального стенда на сетевые операции.

[Действия при наведении и средняя кнопка](sessions/20261220T224727Z.md) приняты. Для следующего блока указателя рассмотреть SEL-920…924 (контекстные меню), SEL-907/909 (вставка и конфликты), SEL-973/975/979 (защита от случайной замены и итоги). Не засчитывать общую скорость открытия по результату маленькой фикстуры. План интеграции с Wayland ниже остаётся в очереди.

[Открыть с…](sessions/20261220T214639Z.md) принято для одного локального файла. [FileManager1](sessions/20261220T221432Z.md) принят для локальных URI. Дальше — связанный блок активации и порталов. Проверить INT-025/120/121 на настоящем Wayland с валидным, отсутствующим и просроченным токенами. Отдельно остаются API-041 (другие схемы), API-021 (сетевые схемы выбора) и API-126 (релизная история). В минимум десять функциональных требований за проход не включать инфраструктуру.

## 1. Завершить повторную приёмку b4a811b

Блок завершён: все 20 ID `met`; 15 acceptance-протоколов подтверждены (`--verify` PASS), 5 старых met — `agent_work --reviewed` по решению пользователя. `REQ-META-060` закрыт нормативным исключением для O_PATH|O_NOFOLLOW (spec §6.3, architecture §3.8.1, 6 регрессий), `REQ-OPS-133` принят по нормативу ≤100 ms (96 ms; 380 ms навигации и ~11/с в ограничениях). Реестр: 1154 met, 9 partial, 715 unassessed. Следующий блок — по очереди ниже.


## 2. Закрытый блок partial (18–19 декабря 2026)

Все 9 partial закрыты: `REQ-OPS-004`, `REQ-OPS-020`, `REQ-OPS-041`, `REQ-SEL-001`, `REQ-TEST-006`, `REQ-UX-023`, `REQ-VFS-071`, `REQ-TEST-002` и остальные из плана. Проверенный срез `236aa0f`: 1163 `met`, 0 `partial`, 715 `unassessed`. Журнал — `sessions/20261218T114245Z.md`; протоколы OPS-020/UX-023 — в `docs/implementation/acceptance/`.

Остаточные границы закрытых требований: top-level archive→local поток и ESTALE→`Uncertain` (OPS-020); private Qt v2 runtime, stock Qt 6.9 unsupported, упаковка и универсальность композиторов (UX-023). Они записаны в `KNOWN_ISSUES.md` и не блокируют новые независимые блоки.

## 2а. Перенесённые из kbd-a11y (unassessed)

`REQ-KBD-093` — палитра должна покрывать все действия (type-ahead next/prev, accessibility settings) и иметь тест полноты.
`REQ-KBD-094` — нужен поведенческий тест выхода Tab/F6/Escape из каждой области и диалога, а не статическая матрица.
`REQ-A11Y-001` — клавиатурное панорамирование zoom-галереи (стрелки сейчас заняты выбором).
`REQ-A11Y-029` — продуктовая light-тема/валидация реальной light-палитры, а не только синтетический фикстур.
`REQ-A11Y-033` — реальная проверка рендера/geom при 200% (no clipping).
`REQ-A11Y-034` — чтение портала `org.freedesktop.appearance` (`enable-animations`) с fallback `a11y.reduce_motion`.
Условие возврата: закрыть каждый ID отдельным узким блоком с матрицей, probes, acceptance и аудитом; не смешивать с уже принятым 20-ID блоком.

## 2б. Перенесённые из invariants (unassessed)

`REQ-OPS-132` — настоящий батчевый copy-контракт (`BatchRequest`/`BatchItem`), а не per-file цикл с fd reuse; нужен замер ≤120 ms.
`REQ-UX-003` — отмена/прогресс для чтения, сортировки и обновления каталога (сейчас только текст статуса).
`REQ-UX-022` — воспроизводимые артефакты: remap/trim paths, SOURCE_DATE_EPOCH или two-build сравнение.
`REQ-UX-026` — полный license inventory зависимостей; у vendored suppaftp отсутствует LICENSE-APACHE.
`REQ-UI-032` — после copy/move вставки выделять вставленные цели (anchor/lead/selection).
`REQ-VIEW-113` — первый кадр не должен ждать полный statx/MIME (сейчас `stat_all=true` и collect before publish).
`REQ-NAV-108` — CLI `--open` и `archive://` в address dispatch.
`REQ-TEST-083` — убрать фиксированные host-координаты в `host-interprogram-dnd.py`.


## 2в. Перенесённые из security/VFS

`REQ-SEC-020` (fd-relative все операции), `REQ-SEC-022` (canonicalize вне display), `REQ-SEC-023` (trash check-then-create), `REQ-SEC-026` (move ancestry dev/ino), `REQ-SEC-100` (posix_spawn), `REQ-SEC-103` (Terminal=true argv), `REQ-SEC-140` (runtime explicit-only remote network proof), `REQ-SEC-142` (journal dir 0700), `REQ-VFS-004` (capabilities contract), `REQ-VFS-101` (canonical Uri/path APIs), `REQ-VFS-103` (VfsError i18n). Условие возврата — конкретный source/runtime фикс и аудит.

## 3. Следующий крупный блок unassessed

Выбрать 25–35 связных `unassessed` по владельцам API и риску (кандидаты: оставшиеся OPS/UX/ARC, затем ARCV/VFS/SEARCH/ENG), начать журнал через `agent_work.py start`, вести через HICS Team (engine/ui/tests/audit), для каждого `met` — матрица, probes, единая приёмка и протокол. Не ослаблять проверки ради счётчика и не выдавать локальный стенд за внешний CI.

## 3. После этого

Пересчитай остаток. Группируй по владельцам API и общим критериям. При равном риске выбирай блок, который разблокирует больше пользовательских сценариев и допускает независимую проверку. Не выбирай пункт только из-за простоты перевода в met.


## 4. Governance leftovers (19 декабря 2026)

[FilePicker](FILE_PICKER.md) — REQ-API-020 и 023 приняты. [REQ-API-021](sessions/20261220T185516Z.md) — MTP, GVfs SFTP и FTP проверены. Далее прямой GVfs FTPS, SMB и другие провайдеры без FUSE, подключение без готовой сессии, SaveFile, фильтры и REQ-API-022.

## 5. Проверенный срез 20 декабря 2026

Приняты `REQ-SEC-084` (1212 met) и `REQ-SEC-023` (1213 met); реестр 1213 met,
0 partial, 665 unassessed (64.6%). Оба блока прошли HICS Team, независимый
аудит, verify и единую приёмку; журналы — `sessions/20261220T004027Z.md` и
`sessions/20261220T021640Z.md`.

Подтверждённые блокеры для следующих проходов:

- `REQ-SEC-142`: нет `history.sqlite`; pre-existing `0755` parent отвергается;
- `REQ-API-126`: сравнение инвентаря по тегам внедрено. До выпуска 0.1.0 сверить полный список CLI, UI, QML, D-Bus и публичных API, проверить отчёты по docs/RELEASE_CHECKLIST.md;
- `REQ-TEST-083`: `test-wayland.py`, `native-filename-clipboard-smoke.py`,
  `native-background-input-smoke.py` ещё зависят от фиксированных координат;
- `REQ-ENG-045`/`ENG-016`/`ENG-043`: неполные naming/ordering проверки и
  реальные нарушения (QML-сигналы не в past tense, env вне `HICS_FM_*`);
- `REQ-SEC-002`: document extractor без bwrap и слишком широкий `/usr`;
- `REQ-OPS-082`: tree/copy undo падает на каталогах, >10k целей без undo;
- `REQ-SEC-082`: частичные zeroize-обёртки, внешние копии не обнуляются.

Завершён [REQ-API-014](sessions/20261220T141436Z.md). Завершён [REQ-API-013](sessions/20261220T143755Z.md). Завершён [REQ-API-010](sessions/20261220T145431Z.md).

Завершён [REQ-API-015](sessions/20261220T151746Z.md). Условия отмены и границы API — [HANDLE_LIFETIMES.md](HANDLE_LIFETIMES.md).
