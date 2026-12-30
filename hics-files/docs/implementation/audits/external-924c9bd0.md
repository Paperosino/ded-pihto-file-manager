# Внешние условия исходного ТЗ · 30 декабря

Ревизия 924c9bd0. Проверки выполнены последовательно. Состояние GitHub
прочитано через gh, настройки, очередь и ветки удалённого репозитория не менялись.

| ID | Проверено | Необходимое внешнее действие |
|---|---|---|
| ENG-147 | Для [отчёта UTC](../../qa/supply-20261229-utc.json) совпали SHA-256 lock и политики, локальный RustSec d64a489f, с fb7ec2c0 манифесты, проверяющие скрипты supply и workflow не менялись. Все четыре секции прошли на этом снимке. test-supply.py прошёл. В списке PR и runs files-supply.yml для pull_request пусто. | Получить реальный PR и успешный scan/deny на его SHA. |
| ENG-152 | test-major-gate.py прошёл 17 тестов. API branches/main вернул protected=false, enforcement_level=off, пустые checks и contexts. | Включить обязательный dependency-admission, предоставить раннер и подтвердить отказ на реальном major PR с превышением бюджета. |
| PERF-006 | test-chapter-flames.py прошёл 8 контролей, 34 маршрута для 59 профилей. Это синтетические данные. Нет perf, stackcollapse-perf.pl и flamegraph.pl в PATH. Нативный ext4 есть на SATA. [Запуск](https://github.com/Paperosino/ded-pihto-file-manager/actions/runs/52654439486) в pending. | Предоставить hics-performance с инструментами и получить опубликованный проверенный комплект реальных стеков. |
| PLAN-003 | Восемь проверок test-chapter-pr.py прошли. 51 переносимый бюджет и 8 выделенных. В списке переменных репозитория нет HICS_CHAPTER_PR_ENABLED, запусков chapter-pr.yml нет. | Подключить hics-pr-isolated и включить HICS_CHAPTER_PR_ENABLED только после изоляции. Нужен PR с общим merge SHA и решение о недоступной истории M0. |
| TEST-010 | test-ci-reports.py проверил 47 заданий и 141 XML. test-pr-duration.py и test-supply-duration.py прошли 2 и 12 тестов. 1320 и 1500 секунд проверялись на искусственных интервалах, включая превышение на секунду. | Предоставить первую попытку PR с доказанным восстановлением кэша и полными временами, включая perf. |
| TEST-120 | test_nightly.py и test_nightly_inventory.py прошли 17 и 6 тестов. В [запуске](https://github.com/Paperosino/ded-pihto-file-manager/actions/runs/52480592938) четыре compatibility в queued без runner_name. На уровне репозитория actions/runners вернул total_count=0. | Назначить четыре files-nightly с agent-1…4 и получить по шесть конфигураций одной попытки. |
| TEST-122 | rtl5291 на приложении 48115b03a66df0f8119345f20a14d2b71f2b49407bf3a2247d5fd6e4b5a881c7, код crates и qml совпадает с 681daa58. Девять контролей и VIEWS/COPY прошли. В ru/en/ar проверены заголовки, ячейки, органы управления и обе полосы, включая нативный ar_SA. Вручную просмотрены два RTL-кадра ar. В них есть английские подписи, арабское направление не означает полного перевода. | Независимый ревьюер должен одобрить и подписать эталоны rtl-ar, rtl-ru и rtl-en отдельным MR. Все три пока UNREVIEWED. |

Не запускался исключённый владельцем профиль many-large. Никакой локальный
результат в этой таблице не заменяет требуемую публикацию или внешний вердикт.

## TEST-120 · завершение попытки от 29 декабря

При повторной сверке 30 декабря [попытка 1](https://github.com/Paperosino/ded-pihto-file-manager/actions/runs/52480592938)
на fcd6fc10 завершилась cancelled. У всех четырёх compatibility runner_id=0,
список steps пуст, completed_at=2026-12-30T08:20:23Z. Единственный архив
files-nightly-verify-1-0-junit-pzgUFAtT11LR содержит result.xml с tests=1,
failures=1 для verify. Отказал шаг Require all 24 systems from this workflow
attempt. Это отказ сводки при отсутствии гостевых результатов. Ни одна
конфигурация не запускалась.

В [следующей попытке](https://github.com/Paperosino/ded-pihto-file-manager/actions/runs/52706914994)
на cb5d2630 четыре задания queued с runner_id=0. В API репозитория
actions/runners total_count=0. Для каждого задания нужны self-hosted,
linux, files-nightly и соответствующая метка agent-1…4. Workflow и скрипты
nightly с cb5d2630 до 29961c20 не менялись. Код приложения изменился.
Для итогового решения нужна одна полная плановая попытка на принимаемой
ревизии. Объединять квитанции разных запусков нельзя.
