# REQ-ENG-065 и REQ-UX-003. Отмена прав и восстановления

База ef4351817e4698c8819f1581b13b5c9ec6cee9de. cf372 проверял сеть и план,
не эти пять действий. Диалог конфликтов OPS-135 вне области.

Обе прежние задержки QML составляли 200 мс до начала показа. Восстановление
проверялось по снимку после 220 мс, права по опросу состояния. Ни одна проба
не подтверждала кадр в срок. Задержка этих двух панелей теперь 120 мс,
оставшиеся 80 мс — расчётный запас на планирование и отображение.
Поиск и границы listing не менялись.

В каждом процессе часы запускаются перед вводом. afterAnimating проверяет
ожидаемый текст и доступную кнопку с непустой геометрией в окне. Следующий
frameSwapped фиксирует время. Требуется 0 < ready_ns ≤ frame_ns ≤ 200000000.
Кадр Qt offscreen не доказывает физический вывод на монитор. Удержание
работы сохраняется за пределом 200 мс до проверки и запроса отмены.

* mode, acl, acl-escape. После успешного fchmod или fsetxattr на выбранном
  inode удерживается ответ. Отмена не должна выдавать уже совершённую запись
  за откат. Проверяются ожидающее состояние, отключение повторной отмены,
  итог 0700 и неизменные байты.
* button, escape. Восстановление задержано на чтении метаданных выбранной
  пары. После отмены и освобождения чтения проверяются остановка, доступное
  повторное действие, обе исходные последовательности байтов и отсутствие
  файла и ссылки в месте назначения.

Локальные проверки из hics-files прошли.

```bash
python3 -B scripts/test-cancel-admission.py --integrated
python3 -B scripts/test-cancellation-routes.py
python3 -B scripts/test-cancellation-contract.py
python3 -B scripts/check-cancellation-routes.py --gaps --details
bash -n qa/permissions-progress/run.sh
bash -n qa/restore-progress/run.sh
git diff --check
```

10 + 16 + 4 теста. Проверки включают отсутствие, повтор, подмену действия,
нечисловую метку, обратный порядок и 200000001 нс. Отдельно проверены
20 вариантов передачи синтетических строк через фрагменты обоих run.sh.
План 196 и 43 стадий не исполнялся. Нужен свежий бинарник с обновлённым QML.

Интегратору в окружении cf372 с Qt6Quick, Qt6Test, g++, dbus-run-session,
bwrap, файловой системой с POSIX ACL и новым каталогом OUT на диске:

```bash
set -euo pipefail
cargo build --offline --locked -p hics-fm-app
mkdir "${OUT:?}"
for stage in permissions-progress restore-progress; do
    bash "qa/$stage/run.sh" "$CARGO_TARGET_DIR/debug/hics-fm-app" "$OUT/$stage" | tee "$OUT/$stage.log"
    python3 -B -c 'import sys,pathlib; sys.path.insert(0,"scripts"); import acceptance; acceptance.audit_script("script:"+sys.argv[1],pathlib.Path(sys.argv[2]).read_text())' "$stage" "$OUT/$stage.log"
done
```

Сборка, компиляция проб, GUI и измерения не запускались в этой ветке.
Приёмка остаётся за интегратором.
