# REQ-UX-003 · принадлежность и срок первого кадра

База edca3d9b. Покрыты четыре отмены Ctrl+Shift+R (6–9) и восемь
двухпанельных сценариев (11–14, 21–24). REQ-ENG-065, REQ-SEL-029,
REQ-KBD-001. Продукт и центральные scripts не менялись.

## Два пробела

1. SmokeProbe::check в smoke_listing_cancel.inc ставит динамическое
   свойство _cancelFrameArmed, найдя видимые элементы по имени. На этом
   шаге раньше хватало непустой подписи. Проверка текста и модели позже
   200 мс не устанавливала, какая именно панель дала ранний замер.
2. Отдельный запуск проверял время, но общий qa/cancel-routes/ux.py
   перечитывал лишь 1–4. Потеря каталога split или hard в доказательствах
   оставалась незамеченной.

## Что теперь обязательно

В этих 12 режимах qa/listing-cancel/run.sh подключает frame.so наряду с
hold.so. Проба наблюдает QEvent::DynamicPropertyChange синхронно при
установке _cancelFrameArmed, до снятия ready_ns исходным SmokeProbe.
Она не запускает свои часы, не меняет модель и не ждёт следующего кадра
вместо первого. Проверяется именно FileView, на котором установлен флаг.

- У окна bool splitOpen и secondaryActive. Для 21–24 ожидаются
  folderViewSecondary и folderModelSecondary, в остальных случаях
  folderView и folderModel. Ссылка activeDirectoryModel совпадает с
  owner единственной видимой listingProgress в этом представлении.
- Для чтения (11, 12, 21, 22) у FolderModel истинны busy и listingActive.
  Для обновления истинны manualRefreshActive и refreshing. Противоположная
  пара должна быть ложной. В обоих случаях обязателен listingFeedbackDue.
- Единственные видимые listingProgressText и cancelListingButton должны
  принадлежать одной панели, иметь ожидаемый text в en_US, быть активны,
  не пересекаться и помещаться в окно и свою панель просмотра. Учитываются
  opacity и clipping предков. Видимость проверяется на уровне Qt Quick,
  без утверждения о выводе на физический монитор.
- Перед UX003 обязателен единственный LISTING_ARMED с точным номером
  режима, стороной и операцией. Далее требуются действие, правильное
  завершение с повтором, барьеры и три PNG. Срок измеряется от первоначальной
  команды, включая отложенный F5, до frameSwapped. Пределы сохранены
  175000000 ≤ ready_ns ≤ frame_ns ≤ 200000000.

Общий verify проверяет app.sha256 и все 12 дополнительных каталогов.
Для привязки в центральной схеме интегратору нужны строки
`UX003 listing-cancel/N READY_NS FRAME_NS` этапа script:ux-cancel-frames
для N = 6, 7, 8, 9, 11, 12, 13, 14, 21, 22, 23, 24 в дополнение к 1–4.
Ранее созданные логи без LISTING_ARMED не принимаются.

## Проверки и границы

- python3 -B qa/listing-cancel/test_frames.py — два теста. Проверены
  12 положительных синтетических сценариев, 132 мутации, отсутствие
  каждого из 12 обязательных каталогов.
- python3 -B qa/listing-cancel/test_hard.py — один тест.
- python3 -B qa/cancel-routes/test_actions.py — три теста.
- python3 -B scripts/test-cancellation-routes.py — 17 тестов.
- python3 -B scripts/test-cancel-admission.py --integrated — 10 тестов.
- python3 -B scripts/check-cancellation-routes.py --gaps — статически
  0/199 и 0/20 пропусков в действующем плане.
- bash -n qa/listing-cancel/run.sh и git diff --check прошли.

Сборка frame.so, GUI и измерения здесь не выполнялись. Сборка приложения
должна содержать edca3d9b и двухпанельную пробу. У интегратора на диске
с g++, Qt6Quick, cc, bwrap и Pillow в свежем OUT выполнить

~~~sh
app="$CARGO_TARGET_DIR/debug/hics-fm-app"
out="${OUT:?}"
bash qa/listing-cancel/run.sh "$app" "$out/listing-cancel"
python3 -B - "$out/listing-cancel" <<'PY'
from pathlib import Path
import runpy, sys
print(runpy.run_path("qa/cancel-routes/ux.py")["extended_frames"](Path(sys.argv[1])))
PY
~~~

Для итогового script:ux-cancel-frames нужны также штатные данные
mounted-cancel, trash-cancel и локалей той же сборки. Статус met не менялся.
