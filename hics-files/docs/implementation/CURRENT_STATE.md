# Передача разработки HICS Files

Сверяй эту записку с `python3 -B scripts/agent_work.py status`, Git и последней записью в [sessions](sessions/). Текущие числа определяет [реестр](requirements.json). Матрицы в [audits/criteria](audits/criteria/) объясняют решения по отдельным требованиям.

## Активный проход, 18 декабря 2026

Идёт повторная приёмка 20 требований из `b4a811b`; журнал — [sessions/20261217T201825Z.md](sessions/20261217T201825Z.md). Проверенная реализация — `6464ce7` (ACL-редактор, ограничение MIME-таблиц) поверх `1c368b8` (MIME-цепочка). Реестр: 1878 записей, 1142 `met`, 21 `partial`, 715 `unassessed` (60.8%).

Из 20 проверяемых: 8 `met` (`REQ-API-011`, `REQ-META-003`, `057`, `059`, `075`, `080`, `120`, `REQ-OPS-143`), 12 `partial`. Закрыты связанные `REQ-META-053`, `REQ-META-055`; `REQ-META-056` сохраняет `met` с новым тестом.

ACL-редактор реализован и проверен: access/default, пользователи/группы, mask, effective, apply/cancel, повторное чтение, 50 реальных ACL, EPERM/EOPNOTSUPP. `REQ-META-019` оставлен `partial`: pointer-маршрут внутри вложенного модального PropertiesDialog не проверен, условие `BLOCKED` (не N/A). Новый компонентный visual gate `scripts/test-dialog-visual.py` прошёл все четыре варианта; продуктовые кадры проверены. Родительский PropertiesDialog скрывается на время модального ACL-диалога; диалог не растягивается на весь экран.

Проверки на этом срезе: `cargo test --workspace` и `check-test-suite.py --ci` (1119 passed, 4 skipped), строгий `cargo clippy -D warnings`, `check-translations`, `agent_work.py check --base b4a811b --reviewed` для всех 20, `pre-commit`, визуальный gate ru/en/qps/640, реальные GUI-пробы ACL_EDIT/ACL_DEFAULT. Артефакты и ограничения — в журнале и аудите.

Следующий безопасный шаг: pointer-ввод в продукт-модал (или ручная приёмка) для `REQ-META-019`; затем 11 остальных `partial` по `NEXT_WORK.md`. Не смешивать с незакоммиченными изменениями reviewer'а (`AGENTS.md`, `scripts/agent_work.py`, visual gate/workflow, CopyDialog/MoveDialog).
