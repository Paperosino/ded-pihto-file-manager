# REQ-ENG-065 · отмена принудительной генерации миниатюры

База e3904a9c. Для условия «Отмена принудительной генерации миниатюры»
в startup-191136dc95378683283f9782a8eaf5d522c67041.json предлагаются
две точные привязки для интегратора.

```json
[
  "rust:hics-fm-qt:preview::thumbnail_jobs::refresh_tests::refresh_cancel_queued_releases_flight_and_retries",
  "rust:hics-fm-qt:preview::thumbnail_jobs::refresh_tests::refresh_cancel_running_reaps_helper_and_discards_late_image"
]
```

Отдельный модуль crates/hics-fm-qt/src/thumbnail_refresh_tests.rs использует
те же dispatch и run, что и request. Существующий выбор очереди и ревизии
выделен в dispatch без изменения правил. Обе проверки передают непустую
версию строки и требуют Priority::Visible и None для RefreshThumbnail.
Тесты разделяют блокировку LIVE_QUEUE с существующими проверками декодера.

1. Занять все слоты планировщика. Довести запрос до регистрации приватного
   ключа с единственным подписчиком. Отменить, пока слоты удерживаются.
   Требуются cancelled, уничтожение замыкания без запуска за секунду, удаление
   ключа и отсутствие ответа в watch. Освободить слоты и получить fresh
   повторным запросом того же URI.
2. Запустить через run_helper_observed настоящий /bin/cat на FIFO без
   писателя. После регистрации живого PID отменить единственного подписчика.
   Требуются cancelled у подписчика и обработчика, отменённый внутренний
   токен и ESRCH после завершения ChildGuard. Рабочее замыкание преднамеренно
   возвращает Prepared::Image("stale") после остановки. Повторный запрос с
   новым токеном должен получить только Prepared::Image("fresh").

Граница проверки — доставка ответа планировщиком. Процесс управляемый,
данные Image синтетические. Проверка не измеряет отрисовку, не обращается
к внешнему архиву, не запускает GUI и не подменяет тесты реального декодера.
preview.rs и централизованные документы не менялись.

Локально прошли rustfmt, git diff --cached --check и проверка REQ-TEST-006
без запуска полного набора. Сборку и Cargo-тесты здесь не запускали.

```sh
rustfmt --edition 2024 --config skip_children=true --check crates/hics-fm-qt/src/thumbnail_{jobs,refresh_tests}.rs
python3 -B -c 'import sys,runpy;sys.path.insert(0,"scripts");g=runpy.run_path("scripts/check-test-suite.py");issues=g["check_assertion_messages"]();print(*issues,sep="\n");sys.exit(bool(issues))'
git diff --cached --check
```

Интегратору из hics-files на дисковом TMPDIR с установленными Qt и /bin/cat

```sh
set -e
export TMPDIR=/var/tmp/dpfm/tmp CARGO_TARGET_DIR=/var/tmp/dpfm/target-base CARGO_INCREMENTAL=0
for name in refresh_cancel_queued_releases_flight_and_retries refresh_cancel_running_reaps_helper_and_discards_late_image; do
  flock -n /var/tmp/dpfm/qa.lock cargo test --offline --locked -p hics-fm-qt --lib "preview::thumbnail_jobs::refresh_tests::$name" -- --exact --nocapture
done
```

Для каждого точного имени нужен один выполненный тест с результатом ok.
Ноль отобранных тестов и один лишь успешный код Cargo не подтверждают условие.
Вердикт до запуска на интеграционной ревизии открыт.
