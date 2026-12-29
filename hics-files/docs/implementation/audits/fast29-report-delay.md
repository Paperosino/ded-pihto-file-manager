# REQ-UX-003 · отчёт и обзор восстановления, критерии 6 и 13

База aa5e1298acfc66ed57d8cc40db16155a1a52acd8. Требование из
docs/spec/00-vision.md:186 распространяется на операции дольше 200 мс.

## Изменения

В CopyReportDialog кнопка возврата к сводке уже останавливала таймер
и отменяла запрос через cancelReportPage. Пока запрос ожидает, она теперь
явно подписана «Отмена». Загрузка страницы без фильтра показывает чтение
отчёта. Во время экспорта переход к результатам не скрывает отмену сохранения.
Управление остаётся в штатных ToolbarButton и теме, с исходными переводами.

В RecoveryDialog чтение начинается на aboutToShow. Раньше оно ждало
завершения анимации открытия длительностью до 150 мс. Фокус кнопки закрытия
и переход к запрошенной записи остаются в opened. При закрытии cancelReview
прерывает чтение. Ограничения на отмену подтверждённых мутаций не менялись.

## Наблюдения, необходимые в GUI

Один запуск на сценарий, один частный профиль на запуск. Счётчик от события
пользователя до afterAnimating с доступным управлением и следующего
frameSwapped измеряет кадр Qt offscreen. Требуется
`0 < ready_ns <= frame_ns <= 200000000`. Программно удерживается настоящий
рабочий поток. Это контролируемая задержка, не измерение скорости накопителя.

* search. Загружается отчёт из 26 результатов. На первой странице 25 строк.
  Ctrl+F и ввод z без Enter включают штатную задержку 150 мс. Время считается
  от ввода z. После отмены и повтора ожидается ровно один результат zulu.txt
  на странице 0 с запросом z.
* page. Отсчёт от нажатия Next. Повтор возвращает страницу 1 из двух
  при общем числе 26, пустой строке поиска и единственной строке zulu.txt.
  В обоих случаях QTranslator в пробе задерживает только фоновый вызов
  report_unprocessed в ReportPages::search после первой проверки токена.
  Перевод не подменяется. QSignalSpy проверяет отсутствие поздней публикации
  до повтора. При повторе проверяются URI, счётчик списка и видимый делегат.
* export. Задержка после успешного fsync временного файла в приватном
  каталоге reports перед последней проверкой отмены в report_store::save_until.
  До отмены и после завершения отменённого задания проверяются inode и байты
  предыдущего снимка. Повтор обязан опубликовать новый inode и статус успеха.
  После выхода сравниваются все поля JSON и состав каталога. Публикация
  уже завершённого переименования за границами этого сценария.
* review. Отсчёт от нажатия recoveryButton. В кадре нужны текст чтения
  журнала и видимая активная кнопка Close в фокусе. После открытия и удержания
  реального read ещё минимум 230 мс Escape закрывает окно и снимает busy до
  освобождения чтения. Старый дескриптор должен закрыться без публикации строк.
  Повтор показывает точный ID 01D39ZY06FGSCTVN4T2V9PKHFZ. Журнал сравнивается
  с оригиналом побайтно.

## Команды интегратору

Из hics-files под штатной блокировкой QA. Нужны собранное приложение APP,
новый каталог OUT на диске с существующим родителем, Qt6Quick, Qt6Test,
g++ с C++20, pkg-config, dbus-run-session, Linux /proc и Python 3.

```bash
set -euo pipefail
export TMPDIR=/var/tmp/dpfm/tmp
mkdir "$OUT"
git rev-parse HEAD
sha256sum "$APP" > "$OUT/app.sha256"
bash qa/report-cancel/run.sh "$APP" "$OUT/operations" operations | tee "$OUT/operations.log"
bash qa/report-cancel/run.sh "$APP" "$OUT/review-cancel" review | tee "$OUT/review.log"
bash qa/report-cancel/run.sh "$APP" "$OUT/report-cancel" | tee "$OUT/load.log"
sha256sum -c "$OUT/app.sha256"
```

Команды обязаны вернуть 0. Ниже шаблоны, N, F и H обозначают целые
наносекунды. Для трёх новых случаев H > 200000000 после входа в точку
удержания. Каждый маркер требуется ровно один раз. В профилях сохраняются
probe.log, pending.png и для трёх новых случаев retry.png.

```text
PASS report cancellation search ready_ns=N frame_ns=F held_ns=H retry=1
PASS report cancellation page ready_ns=N frame_ns=F held_ns=H retry=1
PASS report cancellation export ready_ns=N frame_ns=F held_ns=H retry=1
UX003 review escape ready_ns=N frame_ns=F
PASS report cancellation review late delivery suppressed
PASS report cancellation button ready_ns=N frame_ns=F
PASS report cancellation escape ready_ns=N frame_ns=F
```

Предложение для общей приёмки. Добавить script:report-operations с аргументом
operations к критерию 6. Сохранить script:report-cancel, script:review-cancel,
gui:REPORT и gui:RECOVERY. Для критерия 13 потребовать также строку UX003
review escape. При разборе общего лога operations проверить три строки в
указанном порядке и передать каждую отдельно в qa/report-cancel/check.py
функции verify(action, text). Для review передать обе строки вместе.
Учесть зависимости operations.h, check.py, qa/cancel-routes/progress_frame.h,
scripts/fixture_checks.py и crates/hics-fm-qt/cpp/smoke_result.h.

## Локальные проверки и границы

* bash -n qa/report-cancel/run.sh и git diff --check прошли.
* `g++ -std=c++20 -fsyntax-only -fPIC -Wall -Wextra -Werror qa/report-cancel/probe.cpp $(pkg-config --cflags Qt6Quick Qt6Test)` прошла без сборки.
* `python3 -B scripts/test-cancel-admission.py` прошли 12 тестов.
  `python3 -B scripts/check-cancellation-routes.py --gaps` показала 96 связей,
  без статических пропусков. Новая стадия ещё не входит в общую схему.
* На искусственных маркерах verify приняла 4 корректных набора и отвергла
  33 отрицательных контроля. Отдельно проверены шесть генераторов входа
  по режимам, эквивалентная пересериализация, отказ при потере последней
  строки и при остаточном временном файле.
* scripts/check-qml-order.py inversions для CopyReportDialog 0 → 0,
  для RecoveryDialog 17 → 12. Остались исходные нарушения порядка деклараций.
* GUI, сборка и измерения не выполнялись в этой ветке. Статусы и общие
  скрипты не редактировались. Доказательств прохождения на общей сборке нет.
