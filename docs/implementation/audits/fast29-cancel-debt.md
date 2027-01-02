# REQ-ENG-065 и REQ-UX-003. Остаток после проверки повторного F5

План рассчитан на архиве cb5005ac64f4925482f8a304c84f5ad8fb5ca362 через
acceptance_contract.plan с настоящими матрицами (13 и 9 критериев), paths=[]
и acceptance.stages_for. Дельта 08ec8101 и текущие пробы не меняют план.
ENG требует CancellationToken на границах шагов, UX требует прогресс
и возможность отмены для операций дольше 200 мс. Присутствие команды
в плане не удостоверяет ни её исполнение, ни время первого кадра.

## Пользовательские маршруты

Обязательные для обоих ID стадии с префиксом script, по группам.

* Открыть папку и повторить, F5 и повторное F5, смонтированный каталог,
  очистка корзины — listing-cancel, mounted-cancel, trash-cancel.
  Кнопка и Escape проверяются отдельно. Mounted 5 проверяет таймаут.
* Копирование и поиск — long-cancel, cancel-search. Отчёт и восстановление
  — report-cancel, review-cancel, restore-progress. Недавние — cancel-recent.
* Права и владелец — permissions-progress, ownership-kvm-policy.
  Корзина портала — portal-trash. Архив — archive-interrupt, archive-mount.
* Носители и сеть — cancel-pressure, cancel-s3, cancel-peers, cancel-nfs,
  cancel-mtp, cancel-sftp, gvfs-deadline, mount-probe-app. Удержание вызова
  на стороне клиента или службы доказывает остановку работы только в своём
  сценарии. Нужны предусмотренные изолированные окружения, включая гостевые.
* model-contracts проверяет модель. Это 23 общие стадии вместе с группами выше.

## Обязательные технические проверки и кадры

ENG — 196 стадий. Помимо 23 общих скриптов нужны cancel-connect, cancel-io,
cancel-create-file, cancel-mkdir, cancel-copy-window и 163 точных Rust-теста.
UX — 43 стадии. Помимо общих скриптов нужны ux-cancel-frames, три Rust-теста
(два для refresh и один для purge), contrast, fields, hierarchy, motion,
pointer, revisions, translations, capture, audit, product, frames.
Оба включают requirements, format, clippy, workspace, build. Объединение
даёт 208 стадий. Получить точные имена на интеграционной ревизии без запуска:

```bash
python3 -B scripts/acceptance.py --plan --requirements REQ-ENG-065 REQ-UX-003
```

14 GUI-сценариев — ACL, CONFLICT_DECISIONS, MIME, PATTERN, PERMISSIONS,
PLACES, PREFERENCES, RECENT, RECOVERY, REPORT, SPLIT, STORAGE, TRASH, VIEWS.
Для ux-cancel-frames нужны альтернативная локаль с проверкой политики,
совпадение SHA приложения и девять трасс. Для listing и mounted требуется
175 ≤ ready ≤ frame ≤ 200 мс, для trash и обеих отмен report
0 < ready ≤ frame ≤ 200 мс. Статические ссылки и offline-тесты диагностические.

## Что удалось подтвердить в /var/tmp/dpfm/integrate-b4a0255c

* run341/steps.json — сверен SHA-256 трёх журналов requirements, format,
  clippy. Workspace завершился ошибкой REQ-TEST-006. Дальнейших квитанций
  в steps.json нет. Отдельный cf347 прошёл проверку контекста утверждений,
  но остановился на REQ-TEST-032. Это исторические результаты.
* ux351 — SHA 55f4963676fadcbde94bf454c226b3c9712fe888c952644b89572841de73b5e8
  совпадает в трёх app.sha256 и обоих run.json. Все девять измерений проходят
  timing(). В ru/en есть TRASH, VIEWS, REPORT, RECOVERY. Для остальных десяти
  сценариев в этих манифестах результатов нет. Нет строки UX003 alternate
  в cf351.log. Старые пробы не различают способ отмены в тексте успеха,
  не содержат повторного F5 и отклонены новой проверкой действия все девять.
* cf325 отдельно проверил Mount и multipart. Остальные отдельные свидетельства
  описаны в fast29-cancel-f5-retry.md. Они не образуют общую квитанцию.
  351-check-cancellation-routes.py.log подтверждает привязки, не запуск.

## Точечная проверка

Новая запись CANCEL_ACTION берётся в ветке конкретного ввода. Проверяются
точное единственное действие и для F5 все четыре маркера повторного чтения
и единственный успешный результат повтора. Идентичность FUSE дополнительно
проверяется прежним маркером retried. Локально прошли два offline-теста
подмены и удаления данных и git diff --check.

```bash
python3 -B qa/cancel-routes/test_actions.py
```

Интегратору использовать пересобранное приложение в очередном общем запуске
двух ID. Отдельный полный повтор не нужен. При проверке только новой дельты
использовать свежий каталог и штатные listing-cancel, mounted-cancel, trash-cancel
и ux-cancel-frames с материалами той же сборки. Старые журналы не дополнять.
Сборка и GUI здесь не проводились. Решение о met остаётся за интегратором.
