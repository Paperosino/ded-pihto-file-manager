# REQ-UX-003 · критерий 10 · PLACES

База `aa5e1298`. Прежние `qa/keyboard/places-extended.sh` и `qa/keyboard/bookmarks.sh`
проверяли импорт и редактирование. Прерывание разбора входных данных отдельно
проверено на уровне кода в `fast29-cancel-bookmarks.md`. Эти маршруты не замеряли
кадр при медленной публикации.

## Дефект и защита

В `bookmarks::change_until` последняя проверка предшествовала записи и синхронизации
временного файла. Отмена во время fsync могла пропустить публикацию. Теперь
`view_store::pinned::Document::publish_checked` вызывает проверку внутри допуска
к публикации после fsync и валидации цели. Для отсутствующей цели остаётся
NOREPLACE. Проверка принадлежности временного файла, переименование и синхронизация
каталога сохранены. Отмена кооперативная. Уже начавшийся fsync не прерывается.
После последнего допуска нельзя обещать откат опубликованного файла.

`PlacesModel` включает в этот маршрут и запись `places-sections`. При запросе
остановки модель держит busy и editStopping до ответа рабочего потока.
Только подтверждённая отмена сообщает bookmarkEditCancelled. Тогда редактор
сохраняет введённое имя и возвращает фокус. Раньше Escape мог закрыть редактор
без остановки сохранения. Кнопка отмены и текст состояния доступны в редакторе,
боковой панели и при скрытой панели. У выдвижной панели собственная область Escape.

## Матрица для интегратора

Каждая строка запускается дважды в новом профиле, отдельно для button и escape.

| OP | Действие | Результат единственного повтора |
| --- | --- | --- |
| import | Кнопка импорта GTK и XBEL | Amber и Violet по порядку, счётчики 2,1,1 |
| pin | F9, закрепить текущую папку при скрытой панели | home с URI file:///work/home |
| editor | Добавить закладку, ввести draft, сохранить | После отмены фокус и draft остаются, повтор сохраняет draft |
| section | F6, заголовок закладок, Enter | Маска из 0 в 2, прежний TOML побайтно |

Использовать штатную очередь qa.lock, новый каталог на диске, собранный APP той же
ревизии, Linux с procfs, bwrap, g++ C++20, Qt6Quick, Qt6Test и Python 3.11+.
Из hics-files выполнить

```bash
export TMPDIR=/var/tmp/dpfm/tmp CARGO_TARGET_DIR=/var/tmp/dpfm/target-base CARGO_INCREMENTAL=0
python3 -B qa/places-progress/test_check.py
cargo test --locked --offline -p hics-fm-qt --lib -- --exact bookmarks::tests::cancelled_synced_bookmark_stage_preserves_old_or_absent_target bookmarks::tests::cancelled_bookmark_change_preserves_file_and_releases_lock bookmarks::edit_keeps_directory_and_refuses_a_replaced_lock places::section_state_is_bounded_and_never_redirects
bash qa/places-progress/run.sh "$APP" "$OUT/places-progress"
```

Требуются четыре пройденных Rust-теста и восемь маршрутов APP. Предлагаемый
этап `script:places-progress` дополняет `gui:PLACES`. Для проверки журнала
использовать `runpy.run_path("qa/places-progress/check.py")["verify_summary"](lines)`,
где lines получены через splitlines(). На каждый маршрут ровно одна пара строк

```text
UX003 places-<OP> <button|escape> ready_ns=N frame_ns=N
PASS places <OP> <button|escape> held_ns=N stages=2 cancel and retry
```

Последняя строка `PASS UX003 places-progress 8/8`. Требуется
`0 < ready_ns <= frame_ns <= 200000000 < held_ns`. Отсчёт кадра идёт от ввода
через afterAnimating с видимым статусом и доступной кнопкой до frameSwapped.
Отдельный замер удержания начинается после обнаружения остановленного worker.
LD_PRELOAD задерживает только возврат успешного fsync нужного временного файла.
До освобождения нужны Cancelling…, блокировка повторной отмены и занятый worker.
После освобождения проверяются завершение, отсутствие временного файла, прежние
строки модели, маска и счётчики. В каждом каталоге OP-ROUTE сохраняются
`probe.log`, `progress.png`, `stopping.png`, `cancelled.toml`, `cancelled.sections`
и профиль после повтора. Python сверяет снимки с исходными байтами, неизвестные
поля, состав, порядок, идентификаторы и входные файлы. Снимки экрана сделаны
после замера и предназначены для просмотра. В корне сохраняется `inputs.sha256`.

## Локальные результаты и границы

Прошли четыре теста `python3 -B qa/places-progress/test_check.py`, включая
опоздание на 1 нс, короткое удержание, пропуск или повтор маршрута, порчу
снимков и повторную вставку. Прошли `bash -n qa/places-progress/run.sh`,
`bash scripts/update-translations.sh --check`, rustfmt и git diff --check.
Сравнение qmldom и presentation_contracts с базой не выявило изменения публичных
членов QML или роста инверсий (HicsFileManager 290, PlacesSidebar 9, BookmarkEditor 0).

`python3 -B scripts/check-cancellation-routes.py` на ветке сообщает
`unmapped: places.edit_stopping` и
`unclassified test: qt:cancelled_synced_bookmark_stage_preserves_old_or_absent_target`.
Для общей таблицы fast29-cancel.md строка «Закладки и импорт» требует добавления
`places.edit_stopping`, вызовов `HicsFileManager:placesModel.cancelBookmarkEdit`
и `BookmarkEditor:places.cancelBookmarkEdit`, проб
`qt:cancelled_synced_bookmark_stage_preserves_old_or_absent_target` и
`qa/places-progress/run.sh`. С этим дополнением в памяти audit(rows) вернул [].

APP, компиляция пробы и Rust-тесты здесь не запускались. Проверка offscreen с
управляемой задержкой не измеряет физический вывод Wayland или реальный медленный
носитель. Узкая панель отдельно не прогоняется. Настройки, пресеты и сравнение
конфликтов вне этого блока. Статус требования не менялся.
