# REQ-UX-003 • критерий 7, только MIME

База aa5e1298. Проба gui:MIME по-прежнему проверяет колонку типа.
Для свойств нужен дополнительный запуск PROPERTIES + DETECT_TYPE.
В PropertiesDialog при определении типа сразу видны статус и отмена.
BusyIndicator отключён при уменьшенном движении, текст остаётся.

На первом запросе smoke использует настоящий sniff_entry на PNG без
расширения. Только при HICS_FM_TEST_DETECT_TYPE=1 успешно распознанный
ответ удерживается до отмены, максимум 5 секунд. Это управляемая задержка
доставки, а не измерение скорости носителя. Таймер начинается до нажатия.
Smoke захватывает окно с изменившейся подписью и доступной отменой,
проверяет непустые области обеих кнопок и время завершения захвата ≤200 мс.
После 200 мс при готовом ответе запускает CRC32C того же файла и нажимает
отмену указателем. Проверяет, что CRC32C не прерван и совпадает с независимым
расчётом Python. Ждёт фактического отклонения старого ответа при неизменном
поколении диалога, сверяет тип, поле, значок и отсутствие ошибки. Повторный
запрос должен обновить поле и значок по строке image/png.

## Локально

Прошли python3 -B scripts/test-mime-progress.py (три теста, включая
отрицательные случаи), python3 -B scripts/check-motion.py, проверка AST
gui-smoke.py, rustfmt --edition 2024 --check crates/hics-fm-qt/src/properties.rs
и git diff --check. Кадры и время ещё не получены. Сборка, Rust-тест и
GUI оставлены интегратору.

## Команды интегратору из hics-files

```bash
set -eu
export TMPDIR=/var/tmp/dpfm/tmp CARGO_INCREMENTAL=0
out=$(mktemp -d "$TMPDIR/ux003-mime.XXXXXXXX")
cargo test --locked --offline -j1 -p hics-fm-qt mime_cancellation_keeps_sibling_reads_and_rejects_replaced_work
cargo build --locked --offline -j1 -p hics-fm-app
bin="${CARGO_TARGET_DIR:?}/debug/hics-fm-app"
HICS_FM_SMOKE_MIME=1 python3 -B scripts/gui-smoke.py --binary "$bin" --output "$out/column.png"
for mode in 0 1; do
  HICS_FM_REDUCED_MOTION="$mode" HICS_FM_SMOKE_PROPERTIES=1 HICS_FM_SMOKE_DETECT_TYPE=1 \
    python3 -B scripts/gui-smoke.py --binary "$bin" --output "$out/mime-$mode.png"
done
```

Для каждого режима требовать код 0 и полную строку
`PASS UX-003 MIME progress_ns=<N> cancel stale-rejected sibling-crc32c retry-png`,
где 0 < N ≤ 200000000. Проверить кадры mime-<mode>.png.mime-progress.png и
mime-<mode>.png.detect-type.png. Сохранить старую проверку gui:MIME.
Проверки корзины, прав и ACL вне этого среза. Статусы не менялись.

## Повтор после cf436 на 7b25cddc

Оба журнала run436/script_mime-{normal,reduced}.log заканчиваются кодом 701
на application.cpp:9225. Это первый клик до замера кадра. Журналы не
различают недоступную кнопку и недоставленное нажатие. Вызов check из
busyChanged мог приходить до переразметки после inspect. Теперь проба
ожидает frameSwapped, проверяет положение кнопки в propertiesScroll,
при необходимости прокручивает её в область видимости и только затем
начинает замер. На каждом нажатии проверяется pressed до отпускания.
Ошибки доступности и маршрутизации имеют отдельную диагностику.
Прямого вызова clicked нет. Лимит кадра 200 мс и маркеры не менялись.

Локально прошли три проверки scripts/test-mime-progress.py и git diff --check.
Нужны пересборка и повтор script:mime-normal и script:mime-reduced на новом
SHA. До получения обоих кадров исправление 701 не подтверждено.
