# Передача разработки HICS Files

Сверяй эту записку с `python3 -B scripts/agent_work.py status`, Git и последней записью в [sessions](sessions/). Текущие числа определяет [реестр](requirements.json). Матрицы в [audits/criteria](audits/criteria/) объясняют решения по отдельным требованиям.

## Активный проход, 18 декабря 2026

Идёт повторная приёмка 20 требований из `b4a811b`; журнал — [sessions/20261217T201825Z.md](sessions/20261217T201825Z.md). Проверенная реализация — `907c613` (реальный V3 capability GUI и error states) поверх `6464ce7` (ACL-редактор, ограничение MIME-таблиц) и `1c368b8` (MIME-цепочка). Реестр: 1878 записей, 1143 `met`, 20 `partial`, 715 `unassessed` (60.9%).

Из 20 проверяемых: 9 `met` (`REQ-API-011`, `REQ-META-003`, `021`, `057`, `059`, `075`, `080`, `120`, `REQ-OPS-143`), 11 `partial`. Закрыты связанные `REQ-META-053`, `REQ-META-055`; `REQ-META-056` сохраняет `met` с новым тестом.

ACL-редактор реализован и проверен: access/default, пользователи/группы, mask, effective, apply/cancel, повторное чтение, 50 реальных ACL, EPERM/EOPNOTSUPP. `REQ-META-019` оставлен `partial`: pointer-маршрут внутри вложенного модального PropertiesDialog не проверен, условие `BLOCKED` (не N/A). Новый компонентный visual gate `scripts/test-dialog-visual.py` прошёл все четыре варианта; продуктовые кадры проверены. Родительский PropertiesDialog скрывается на время модального ACL-диалога; диалог не растягивается на весь экран.

Проверки на этом срезе: реальные GUI-пробы `HICS_FM_SMOKE_CAPABILITY=1` (V3 xattr, getcap, badges/root id) и `HICS_FM_TEST_CAPABILITY_ERROR={unsupported,denied,invalid,unreadable}`; `check-test-suite.py --ci`/`cargo test --workspace`, strict Clippy, translations, `agent_work check --base b4a811b --reviewed`, pre-commit. Артефакты и ограничения — в журнале и аудите.

Следующий безопасный шаг: `REQ-META-101` (lazy MIME / «Определить тип»), затем `REQ-OPS-133` и остальные `partial` по `NEXT_WORK.md`. `REQ-META-019` ждёт product pointer или ручной приёмки. Не смешивать с незакоммиченными изменениями reviewer'а.
