# REQ-ENG-065 · отмена активного Ctrl+Shift+R

База e3904a9c. Первый BLOCKED проекта startup-191136dc95378683283f9782a8eaf5d522c67041.
Строка ручного обновления REQ-SEL-029 и REQ-KBD-001. Проба клавиатуры №45
закрывает пакетный диалог через Escape. Здесь прерывается именно чтение
текущего каталога. Изменены только сценарий SmokeProbe для listing-cancel,
его раннер и проверка свидетельств. refresh.rs и центральный план не менялись.

## Точные привязки для интегратора

Обязательный этап остаётся `script:listing-cancel`, команда
`bash qa/listing-cancel/run.sh "$app" "$out/listing-cancel"`. Все четыре
новых процесса входят в запуск по умолчанию. Отдельных Rust-тестов нет.

| Ровно одна строка в stdout этапа | Каталог | Выбрано | Действие в probe.log |
|---|---|---|---|
| PASS listing cancellation mode 6 | 6 | 0 | CANCEL_ACTION hard-refresh button |
| PASS listing cancellation mode 7 | 7 | 0 | CANCEL_ACTION hard-refresh escape |
| PASS listing cancellation mode 8 | 8 | 1 | CANCEL_ACTION hard-refresh button |
| PASS listing cancellation mode 9 | 9 | 1 | CANCEL_ACTION hard-refresh escape |

В scripts/acceptance.py для listing-cancel сохранить прежние маркеры и
добавить четыре приведённых. В scripts/test-cancellation-contract.py
расширить TRANSCRIPTS для того же этапа и проверять удаление каждого
маркера. Для независимой сверки результатов вызвать
`python3 -B qa/listing-cancel/hard.py "$out/listing-cancel/$mode"`
для каждого из 6, 7, 8, 9. Это также проверяет точный порядок UX003,
CANCEL_ACTION, PASS hard refresh cancel retained snapshot selected=N
и PASS hard refresh retry applied once selected=N, три PNG и оба комплекта
маркеров блокировки. Вариант hard не замещает полный этап.
Включать новые режимы в общий UX-аудит можно только с отдельной веткой
hard-refresh в action_evidence. Сейчас ux.py знает для refresh лишь 3 и 4.

## Критерии

- FileView.currentIndex указывает на folder. Ctrl+Space выбирает эту строку
  в 8 и 9. FileView.selectionCount и FolderModel.selectedCount (int),
  роль isSelected и entryUri проверяются до команды и на каждом шаге.
- HicsFileManager → folder.requestHardRefresh вызывается событиями окна.
  На старте и повторе QString volumeFreeBytes меняется с числа на пустое
  значение синхронно и затем снова публикуется. У обычного F5 этого нет.
  Во время удержания statx для file10.txt обязательны bool refreshing и
  manualRefreshActive, надпись обновления, доступная кнопка и кадр до
  200 мс при ready не ранее 175 мс.
- Нажатие или Escape прекращает обновление в пределах 1 с до отпускания
  чтения. hold.c затем возвращает ENOENT для опоздавшего ответа. Снятие
  строки, перестановка, сброс модели, потеря выбора или refreshApplied()
  до отпускания повторного чтения означают отказ.
- Второй Ctrl+Shift+R должен отдельно дойти до retry-blocked, завершиться
  после retry-release и выдать ровно один refreshApplied() за оба запуска.
  Счётчик SmokeProbe::watch_applied подключается перед первой командой.
  Файлы сохраняют исходное содержимое. Не измеряется прерывание syscall.

## Проверки

Локально прошли bash -n qa/listing-cancel/run.sh, git diff --check,
python3 -B qa/listing-cancel/test_hard.py (HardRefreshEvidence.test_action_selection_and_order,
четыре положительных и 52 отрицательных синтетических варианта),
python3 -B scripts/test-cancellation-routes.py (17),
python3 -B scripts/test-cancellation-contract.py (4),
python3 -B scripts/check-cancellation-routes.py --gaps (96 маршрутов,
0/199 и 0/20 пропусков в прежней статической карте).
Сборка, GUI и измерения не запускались. Статус met не присваивался.

Интегратору требуется пересборка из-за smoke_listing_cancel.inc.
На диске с Qt, cc, bwrap и Python Pillow в свежем каталоге выполнить

~~~sh
cargo build --offline --locked -p hics-fm-app
app="$CARGO_TARGET_DIR/debug/hics-fm-app"
out="${OUT:?}"
bash qa/listing-cancel/run.sh "$app" "$out/hard-stop" hard
~~~

Для итогового прогона использовать полный этап выше на той же сборке.
