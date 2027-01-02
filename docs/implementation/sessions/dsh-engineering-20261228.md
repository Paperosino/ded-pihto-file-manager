# Проход DSH: инженерные требования, доступность и клавиатурное управление

База Git — 5167a9b9ca55d28ed9ef00a9a8f64e4bca91702a (локальная main, 28.12.2026).
Ветка — `feat/dsh-engineering-acceptance`; перенесённый клон
`/home/paperos/Prog/dpfm-dsh-team/hics-files` (база переноса `1a9461af`).
Старый worktree `dpfm-dsh-engineering` не изменяется.
Реестр на старте — 1878 требований: 1842 met, 31 partial, 5 unassessed.
План — REQ-ENG-147, REQ-ENG-149, REQ-UX-026, REQ-ENG-016, REQ-ENG-162,
REQ-TEST-082, REQ-KBD-001, REQ-KBD-131, REQ-A11Y-042, REQ-INT-123.
Причина малого блока — отдельная параллельная ветка DSH с десятью закреплёнными
требованиями, остальные открытые направления принадлежат ведущему агенту Codex.

## Состояние и следующий безопасный шаг

Статус — в работе.

Ветка: 231733a3 (журнал), f7cd75da (UX-026), edae4497 (ENG-016),
288d32fc (errata §5.3/K-02), 41c3270b (live-gate K/M в acceptance),
f71d364c (системные лицензии и media-зависимости), 70f3e102 (config-migration),
1a9461af (INT-123 native/fallback). В рабочем снимке 28.12.2026 добавлены
Orca-стенд `qa/a11y/orca-live.py` (12/12 PASS), этапы `script:a11y-orca` и
`script:license-install`, исправления фокуса строк и интервала объявлений;
далее — итоговая приёмка A11Y-042/INT-123/TEST-082/UX-026 и локальный коммит.

Основной рабочий каталог `ded-pihto-file-manager` занят ведущим агентом Codex:
там незакоммиченные изменения VFS/монтирования и активный общий журнал
`20261225T182913Z.md`. Эти файлы не трогаться. Изолированный worktree создан от
локальной main на `5167a9b9`; все изменения ведутся только здесь.

Попытка делегирования 28.12.2026: вызов инструмента `team_engine` с cwd
изолированного worktree отклонён guard'ом с текстом «HICS Team: no open
registered wave. Use agent_team.py status/dispatch. No main checkout
fallback.». Причина: `team_guard.mjs` и `agent_team.py` привязаны к
основному checkout `ded-pihto-file-manager` (проверка «lead checkout only»,
требуется чистый основной checkout и открытая волна в его `active.json`);
основной checkout занят незакоммиченными изменениями Codex. Поднимать
вторую волну или второй DSH в этом состоянии запрещено правилами
§32.5–32.6 и TEAM.md. По §32.1 работа ведётся самостоятельно, ограничение
зафиксировано в этом журнале и в отчёте ведущему.

Делегирование через HICS Team в этом проходе недоступно по фактической причине:
загруженный `team_guard.mjs` привязан к основному checkout `ded-pihto-file-manager`,
а `agent_team.py` в изолированном worktree отказывает ("lead checkout only").
Создание волны потребовало бы чистого основного checkout и изменения его состояния,
что запрещено параллельной работой Codex. По AGENTS.md §32.1 и правилам TEAM.md
ведущий работает самостоятельно; попытка делегации зафиксирована в этом журнале.

Внешние ограничения машины на старте: диск 126 ГиБ свободно, доступная память 11 ГиБ,
swap почти полностью занят (23 из 24 ГиБ). Тяжёлые сборки только под `/var/tmp/dpfm/qa.lock`
с ресурсным профилем; `/tmp` и tmpfs не используются.

## План и основания

| ID | Ур. | Норматив | Суть незакрытой части | Первый шаг |
|---|---|---|---|---|
| REQ-ENG-147 | MUST | 29 §9.2 | `cargo deny check` все 4 секции на PR; остаются 18 RustSec | Повторить диагностику, разобрать дерево и исправимые на Rust 1.85 обновления |
| REQ-ENG-149 | MUST | 29 §9.2 | Каждый RUSTSEC исправлен либо явно принят с датой и планом | Проверить все 18, включая ctutils 0.4.2, независимый cargo-audit |
| REQ-UX-026 | MUST | 00 §4 | GPL-3.0-or-later, все зависимости GPL-совместимы | Инвентаризация состава поставки: Rust, Qt, плагины, шрифты, иконки, vendor |
| REQ-ENG-016 | SHOULD | 29 §4.1 | Порядок элементов Rust-файла | Синтаксическая проверка и исправление реальных нарушений |
| REQ-ENG-162 | MUST | 29 §10.4 | Чтение конфига предыдущей MAJOR через миграцию с тестом на реальном файле | Проверить историю выпусков и инфраструктуру миграции |
| REQ-TEST-082 | MUST | 22 §9 | K-01…K-15 и M-01…M-15 обязательны | Разобрать 30 сценариев, K-02/K-06/K-12, прогнать на одной ревизии |
| REQ-KBD-001 | MUST | 14 §2.1 | Ни одна функция не только мышью | Карта действий мыши и клавиатурных эквивалентов по всему UI |
| REQ-KBD-131 | MUST | 01 §8.2 | Любой сценарий §8.2 достижим с клавиатуры | Матрица §8.2 с конечным результатом каждого сценария |
| REQ-A11Y-042 | MUST | 21 §5.3 | 12 шагов без визуального контроля, протокол Orca, релизный чек-лист | Согласовать шаги 3–6, проверить §5.3, включить в чек-лист |
| REQ-INT-123 | SHOULD | 18 §4.7 | `xdg-toplevel-drag` при поддержке композитора, иначе URI DnD | Изучить текущий DnD вкладок и Wayland-интерфейсы |

## Выполнение и независимая перепроверка

| Блок и ID | Решение, файлы и коммит | Что могло пройти ошибочно | Как опровергали | Результат и ограничения |
|---|---|---|---|---|
| UX-026 | f7cd75da: CMake устанавливает LICENSE, тексты шрифтов и вендорных патчей, `THIRD_PARTY_NOTICES.md` (генерируется `scripts/collect-notices.py`); добавлен upstream `LICENSE-APACHE` для suppaftp; `scripts/check-licenses.py` разбирает SPDX-выражения; тесты `test-license-inventory.py`, `test-license-install.py`; документ `LICENSE_INVENTORY.md` | Пропуск текстов лицензий в поставке; несовместимая лицензия среди 588 пакетов; устаревший список системных зависимостей; сломанная установка компонента Licenses | `python3 -B scripts/check-licenses.py` (6 PASS), `test-license-inventory.py` (мутации: запрещённая лицензия, удалённый текст шрифта, удалённое правило CMake, недокументированный пакет), `test-license-install.py` на реальном `cmake --install --component Licenses` в `/var/tmp/dpfm/dsh-eng/cmake-build` | 6 PASS; остаётся подтвердить фактические `ldd` release-бинарников и получить протокол приёмки; матрица и реестр ещё не переведены |
| ENG-016 | edae4497: `qa/eng-016/acceptance.py` (self-tests парсера, strict/report фикстуры, детерминированный инвентарь), подключён этап `script:eng-016`, обновлён аудит `eng016-0901.md` полным перечнем 227 файлов, матрица с двумя условиями | Ложноположительные срабатывания парсера на вложенных элементах/макросах/внешних модулях; выдача инвентаря за соответствие | `qa/eng-016/acceptance.py`: 3 PASS, `files=558 classified=6678 skipped=475 affected=227 inversions=514`; good fixture 0 инверсий, bad fixture 2 инверсии и strict exit 1 | Часть «проверка» PASS; соответствие порядка в workspace FAIL (514 инверсий). Массовая перестановка не выполнялась по прямому ограничению задания; ENG-016 переведён в partial с перечнем остатка |
| Решение владельца 28.12.2026 | Конфликт ТЗ о начальном курсоре (K-02/§5.3 шаг 3 против §3.3/§4/§15) и о выделении (шаги 5–6 §5.3 против §3.3/§3.6). Владелец выбрал: нормативны §3.3/§4/§15 и §3.3/§3.6; сценарии — errata | Неверная трактовка начальной позиции или семантики выделения; подгонка критериев под прохождение | Фактический продукт на 5167a9b9: после входа индекс 0, `↓` → 1; `qa/keyboard/arrival.sh` и `qa/keyboard/speech.sh` прошли на новой сборке (ddff4d6e…) с исправленной последовательностью | Правки внесены: §5.3 шаг 3 (Тест-01, 2 из 42), шаг 4 (Тест-04), шаг 5 (`Ctrl+Shift+Space`, `Ctrl+Space`), K-02 `Down`×4; `qa/keyboard/arrival.cpp`, `ORCA.md`, `tests/ui/hicsatspi/contract.py`, `keys.py`, `scripts/virtual_keys.py`, фикстура dir4; тесты обновлены |

| Проверка K/M и клавиатуры | 288d32fc (errata + тесты), 41c3270b (live-gate в acceptance). На сборке ddff4d6e… прошли: `qa/keyboard/live-gate.sh` (K=15/15 M=15/15, run qa3/live), `qa/keyboard/all.sh` (qa5/keyboard-routes), `qa/keyboard/extended.sh` (qa5/keyboard-extended, Qt rows=87 keys=95), `arrival.sh`, `speech.sh`, `tests/keyboard/{keymap,km,tab_restore}_test.py` 9/12/4 OK | Неверная привязка K-02/K-03/K-05 к фикстуре dir4; проверка km.py без обязательного этапа приёмки; неполный набор мог пройти | km.py на неполном qa2 отклонил missing 7; K-02 ожидание теперь совпадает с нормативной моделью; test-oracles/test-acceptance PASS | TEST-082 переведён в met-кандидат с probes script:keyboard-live/routes/extended; KBD-131/KBD-001 обновлены свежими прогонами, остаются partial по непроверенным веткам §8.2 и полной карте мыши |
| INT-123 | 1a9461af: живой перенос на Wayland в fallback (stock labwc) и native (приватный labwc с xdg_toplevel_drag_manager_v1; trace get_xdg_toplevel_drag/attach/start_drag/drop_performed/dnd_finished/destroy, cancelled=0) | Композиторы стенда не рекламируют протокол; подмена нативного теста offscreen; утечка приватных полей окна | `qa/tab-transfer/live.py` два реальных процесса + `qa/tab-drag/trace.py native|fallback`; сводка int123-20261228.json; общие deps не изменялись | Матрица и реестр переведены в met-кандидат; отмена/отказ/закрытие источника/не-HICS получатель не прогонялись отдельно (граница в аудите) |
| UX-026 | f7cd75da, f71d364c: установка LICENSE/шрифтов/вендоров/THIRD_PARTY_NOTICES, SPDX-разбор 588 пакетов, ldd→pacman по 134 пакетам, PKGBUILD ffmpeg/poppler/libraw и удаление неиспользуемой libarchive | Пропуск лицензий в пакете; несовместимые зависимости; неучтённые системные мультимедиа-библиотеки; граница OFL/CDLA/CUDA OpenCL | check-licenses 6 PASS; test-license-inventory (мутации); реальный cmake --install --component Licenses PASS; test-supply PASS | Матрица и реестр переведены в met-кандидат; границы (OFL, CDLA wasm32, транзитивные кодеки ffmpeg, OpenCL-провайдер) документированы в LICENSE_INVENTORY.md |
| ENG-147/149 | Повторный CI-эквивалентный cargo-deny (--workspace --all-features): advisories 19 ошибок (новая RUSTSEC-2026-0724 zbus 5.5.0 на снимке RustSec 9cf119a0; bans/licenses/sources 0 ошибок). cargo-audit: 18 vulnerabilities + 10 warnings | Старые 18 vs новые 19; отсутствие zbus без --workspace; игнорирование warnings | docs/qa/deny-20261228.json, audit-20261228.json; dry-run кандидатов показал требования Rust 1.87–1.89 (time/ctutils) и недоступность в offline-индексе | Оба остаются partial: исправление требует MSRV ≥1.87–1.89, замены sevenz-rust2/chrono и решения владельца; ignore не добавлялся |
| ENG-162 | 70f3e102: новый scripts/config-migration.py (snapshot с провенансом + verify с отказом до появления предыдущего MAJOR) и test-config-migration.py; аудит дополнен | Выдача схемы 1 за предыдущий MAJOR; подмена файла/закладки | Негативные тесты: текущий 0.1.0 отказ, подмена SHA, одинаковый MAJOR, пропавшая закладка; положительный сценарий 0.1.0→2.0.0 на фикстуре | partial/blocked: git tag пуст, CHANGELOG Unreleased, версия 0.1.0; нужен реальный профиль предыдущего MAJOR |
| ENG-016 | edae4497: qa/eng-016/acceptance.py (3 PASS) + инвентарь 514 инверсий в 227/558 файлах и перечень остатка | Выдача инвентаря за соответствие | Парсерные self-tests и strict/report фикстуры; проверка good/bad | partial: синтаксическая часть PASS, соответствие порядка FAIL; массовая перестановка запрещена заданием |
| A11Y-042 | Рабочий снимок 28.12.2026: `qa/a11y/orca-live.py` с реальной Orca 51.2 и AT-SPI2, записывающий Speech Dispatcher; `FileDelegate.focusedRow` отделяет визуальный курсор от `Accessible.focused`; `AnnounceBridge` разносит вежливые Announcement на 150 мс, завершение быстрого копирования — Timer 200 мс; шаги 3–6 по нормативной модели; `script:a11y-orca` и проверка 12 шагов в `test-oracles.py` | Orca отбрасывала второе объявление <100 мс; каждый промежуточный ↓ давал отдельный Focus-событие и озвучивание; гонка после Enter могла отправить Ctrl+V в адресное поле; End уходил в группу тегов вместо Trash | `qa/a11y/orca-live.py` на сборке `362a07ef…`: 12/12 PASS (`qa13`), QML-ошибок нет; `arrival.sh`, `speech.sh`, `test-accessible-rows.sh` PASS; `test-oracles.py` проверяет пропуск шага/FAIL; протокол — `audits/a11y-042-orca-20261228.md` | Матрица и реестр переведены в met-кандидат; полный `script:virtual-rows` на 720p упирается в прокручиваемый пункт меню «Properties», требуется сверка с базовой сборкой (не условие A11Y-042) |

## Приёмка

Сборка приложения и CLI: `cargo build --offline --locked -p hics-fm-app -p hics-fm-cli`
в отдельном дисковом target `/var/tmp/dpfm/dsh-eng/target`, CARGO_BUILD_JOBS=2,
под `/var/tmp/dpfm/qa.lock`; последняя сборка 28.12.2026 18:08 МСК, SHA-256
hics-fm-app `362a07ef3974e301cd044491f06a647cb3bf1e9a73a7b97a45d1d4013a900053`.

На этой сборке прошли:
- `qa/a11y/orca-live.py` — PASS §5.3 Orca scenario, 12/12 шагов (`qa13`),
  шаг 4 — одно объявление, шаги 8–9 — старт и финиш, шаг 12 — «Корзина. 2 записи».
- `qa/keyboard/arrival.sh` — PASS Qt arrival, first item, coalescing and selection.
- `qa/keyboard/speech.sh` — PASS keyboard speech.
- `scripts/test-accessible-rows.sh` — PASS en/ru rows, toolbar roles, focus,
  filter, rounded metadata, paste announcements, coalesced cursor/folder speech.
- `python3 -B scripts/test-oracles.py`, `test-acceptance.py`, `test-agent-work.py`,
  `test-work-guard.py`, `network_oracle.py`, `test-release-ticket.py`,
  `test-license-inventory.py`, `check-licenses.py` — PASS.
- `scripts/test-virtual-rows.sh` (полный, без `--km`) дошёл до AT-SPI names/
  menu selection, но таймаут на пункте «Properties» из-за прокручиваемого
  контекстного меню при 720p; проверить на базовой сборке перед выводом о регрессии.

Итоговая приёмка 28.12.2026 (run `accept-dsh-20261228-4`, `--fresh`,
`umask 022`, `HICS_FM_TEST_SECOND_FS=/mnt/SSD200`,
`HICS_FM_TEST_ACL_KERNEL=/usr/lib/modules/7.4.0-3-cachyos/vmlinuz`,
`HICS_FM_TEST_GUEST_RELEASE=7.4.0-3-cachyos`, Cargo profile debug=0):
все 24 стадии, capture/audit/product/frames — PASS; 7 кадров (`BATCH`, `KEYS`,
`PASTE_CONFLICT`, `TAB_COMMANDS`, `TAB_DRAG`, `TRASH`, `VIEWS`) осмотрены
лично, `review.json` заполнен, `acceptance.py --finish` выпустил протоколы
`docs/implementation/acceptance/REQ-A11Y-042.json`, `REQ-INT-123.json`,
`REQ-TEST-082.json`, `REQ-UX-026.json` на binary
`362a07ef3974e301cd044491f06a647cb3bf1e9a73a7b97a45d1d4013a900053`.

Во время приёмки обнаружен ложноположительный разбор `REQ-KBD-068` в
`qa/keyboard/acceptance.py`: условный `closePolicy: busy ? Popup.NoAutoClose
: Popup.CloseOnEscape` и явный `Shortcut` Escape отклонялись как
`escape-no-path`. Разбор приведён к семантике `analyze_overlays` (наличие
ветки `CloseOnEscape` или явного Escape-обработчика), добавлен положительный
self-test для условной политики; `python3 -B qa/keyboard/acceptance.py`
даёт `112 PASS, 0 FAIL/GAP`. Это исправление тестового оракула, не ослабление
требования: диалог только с `NoAutoClose` по-прежнему отклоняется.

## Извлечённые уроки

- **Orca и два объявления в одном кадре.** Симптом: после Ctrl+C и быстрого
  копирования 2 файлов Orca не произносила подтверждение/завершение. Воспроизведение:
  `qa/a11y/orca-live.py` держит реальную Orca; в её debug-журнале видно
  `Ignoring object:announcement due to multiple instances in short time`.
  Причина: фильтр Orca отбрасывает второе `object:announcement` одного
  приложения, пришедшее менее чем через 100 мс. Защита: `AnnounceBridge`
  ставит вежливые сообщения в очередь с интервалом 150 мс, assertive-ошибка
  отправляется сразу; завершение копирования дополнительно ждёт финальную
  фазу через Timer 200 мс. Доказательство: 12/12 и отдельные строки старта/
  финиша в `qa13/orca/speech.jsonl`; тесты `arrival.sh`, `speech.sh`,
  `test-accessible-rows.sh` не регрессировали.
- **`Accessible.focused` на каждом FileDelegate.** Симптом: три быстрых ↓
  заставляли Orca прочитать Тест-02/Тест-03/Тест-04, несмотря на debounce
  cursorSpeech. Причина: смена `Accessible.focused` сама порождает
  Focus-событие для каждого промежуточного делегата, а `announceAccessibleFocus`
  добавлял ещё одно. Защита: визуальный курсор вынесен в `focusedRow`,
  AT-фокус сообщает только виртуальная строка Host; метод
  `announceAccessibleFocus` удалён. Доказательство: шаг 4 в `qa13` содержит
  ровно одно объявление; `scripts/test-accessible-rows.sh` и AT-API rows
  по-прежнему видят focused у текущей строки.
- **Гонка после Enter в адресном поле.** Симптом: Ctrl+V после `wait_rows(0)`
  уходил в ещё сфокусированное адресное поле («Содержимое вставлено из буфера
  обмена»). Причина: число строк меняется до возврата фокуса в просмотр.
  Защита: тест ждёт отсутствие focused editable перед Ctrl+V; в продукции
  возврат фокуса остаётся штатным. Доказательство: шаги 8–9 `qa13`.
- **Условный `closePolicy` в статическом оракуле Escape.** Симптом: `script:keyboard`
  отклонял `OwnershipDialog.qml` и `TrashPanel.qml` с `escape-no-path` при
  наличии ветки `Popup.CloseOnEscape` и явного `Shortcut` Escape. Причина:
  старый `analyze_dialogs` считал `NoAutoClose` в любом условном выражении
  отсутствием Escape-пути, хотя `analyze_overlays` и ТЗ различают busy-фазу и
  подтверждение. Защита: проверка ветки `CloseOnEscape` и явного Escape-обработчика
  + положительный self-test; отрицательный пример только с `NoAutoClose`
  остаётся FAIL. Доказательство: `qa/keyboard/acceptance.py` — 112 PASS.

## Итог и передача

Реестр после приёмки: 1846 met, 30 partial, 2 unassessed. В этом проходе
подтверждены и получили протоколы четыре требования: REQ-A11Y-042 (partial → met),
REQ-INT-123 (partial → met), REQ-TEST-082 (unassessed → met),
REQ-UX-026 (unassessed → met). Статусы REQ-ENG-147, REQ-ENG-149, REQ-ENG-162,
REQ-ENG-016, REQ-KBD-001, REQ-KBD-131 остаются partial с конкретными
блокерами/остатками в реестре и матрицах: без MSRV-решения владельца,
предыдущего MAJOR-профиля, полной карты 514 инверсий и матрицы эквивалентов
67 QML-файлов их нельзя честно переводить в met.

Следующий безопасный шаг — локальный коммит перенесённых и текущих правок
с протоколами, чистый `git status`, затем волна HICS Team на оставшихся
открытых направлениях. Не запускать повторную приёмку старых met без
отдельного основания.

### Волна HICS Team `kbd-accessibility-01`

После чистого дерева на `6ef591ca` запущена волна из четырёх субагентов
(engine, ui, tests, audit). Ведущий подготовил план вне репозитория
(`/var/tmp/dpfm/dsh-eng/team-plan-01.json`), проверил `status/inventory/resources`,
выполнил `plan`, `prepare`, `dispatch`, `submit`, `collect`, `verify`,
`audit`, `integrate --apply` и `cleanup`. Итоговый кандидат
`fc5ef2de594683e84ef8b7a7aeb664daab7200ef` влит fast-forward в
`feat/dsh-engineering-acceptance`.

Изменения волны:
- `crates/hics-fm-app/src/crash.rs`, `crates/hics-fm-core/src/name_text.rs`,
  `size_format.rs`, `crates/hics-fm-meta/src/opened.rs`,
  `crates/hics-fm-search/src/saved.rs` — точечно устранены 6 подтверждённых
  инверсий порядка объявлений REQ-ENG-016; `check-rust-order.py --strict`
  на пяти файлах: `inversions=0`, `cargo fmt --check` PASS. Требование
  остаётся `partial`: общий остаток не перемерен и не закрыт.
- `qml/Hics/Files/PlacesSidebar.qml` — у строк панели мест появились
  `Accessible.focusable`, `Accessible.selected` по фактическому
  `currentUri` и `Accessible.focused` для `button.activeFocus` либо
  списка на текущей строке. Это устраняет потерю `FOCUSED` после `Tab`
  (K-11) и не привязывает selected к курсору списка.
- добавлен `qa/keyboard/equivalence.py` — честный статический
  диагностический отчёт по 67 QML-файлам; 5 self-test PASS, полный
  прогон намеренно возвращает NOT PROVEN (`uncovered=73`,
  `exception_gaps=19`, `standard_control_unverified=125`) и нигде не
  используется как доказательство met. Требования KBD-001/131 остаются
  `partial`.

Проверки:
- `agent_team.py verify` на `fc5ef2de` — PASS; evidence
  `/var/tmp/dpfm/evidence-gc39i0wt`; ведущий осмотрел кадры `PLACES` и
  `KEYS`, заполнил `review.json`; `scripts/visual/audit.py` — 0 failures.
- Независимый аудитор (read-only) — `VERDICT pass` на `fc5ef2de`;
  замечания первой итерации (ложный `selected`, конфликт `Accessible.focused`
  с K-11, ложное покрытие §13/глобальные методы/небезопасные алиасы в
  `equivalence.py`) исправлены до повторного аудита.
- Свежие регрессионные проверки на собранном кандидате (бинарник
  `b060bcd7…`):
  - `scripts/test-virtual-rows.sh` — PASS AT-SPI places tab and escape
    (K-11), весь mouse-набор PASS; сохраняется прежний таймаут
    `activate_named(..., 'Properties')` в keyboard-части после меню
    (не является регрессией этой волны, воспроизводился до неё).
  - `qa/keyboard/live-gate.sh` — `PASS REQ-TEST-082 K=15/15 M=15/15`.
  - `qa/a11y/orca-live.py` — `PASS §5.3 Orca scenario`, шаги 1–12 PASS
    (шаг 12: «Корзина. 2 записи»).
  - `qa/keyboard/acceptance.py` — `112 PASS, 0 FAIL/GAP`;
    `qa/keyboard/equivalence.py --self-test` — 5/5 PASS.
- Старые `met` не перепринимались: новых переходов по ним нет, а
  приоритет пользователя — работать над оставшимися `partial` и
  `unassessed`; свежие K-11/Orca/K/M использованы как обычные регрессионные
  проверки затронутого поведения.

Остаточные блокеры без изменений: ENG-147/149 — 19 открытых RustSec при
пустом `ignore`; ENG-162 — нет реального профиля предыдущей MAJOR;
KBD-001/131 — нет полной матрицы и runtime-доказательств остальных сценариев
§8.2; ENG-016 — не перемерен общий остаток 514 инверсий.

Следующий безопасный шаг — продолжить открытые `partial`/`unassessed`
(например, ENG-016: новый полный отчёт после перестановки; KBD-001/131:
сценарии §8.2, которые можно проверить без внешних стендов; UX/local
части). Не запускать переприёмку старых `met` ради изменения хеша
сборки.
