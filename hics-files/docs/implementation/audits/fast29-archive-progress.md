# REQ-UX-003 · критерий 15 · создание и изменение архивов

База `aa5e1298`. Требование из docs/spec/00-vision.md:186 распространяется на любую операцию дольше 200 мс. В этом срезе четыре пути общего контроллера tarDialog в qml/Hics/Files/HicsFileManager.qml. Для каждого нужны два независимых запуска с обычным и сокращённым движением.

| MODE | После Ctrl+A и Selection | Файл до подтверждения | Запрещённое изменение |
|---|---|---|---|
| tar | createTarAction | a.txt | публикация a.txt.tar |
| aes | createAesZipAction и ввод одинаковой синтетической строки в оба поля | a.txt | публикация a.txt.zip |
| add-tar | addToArchiveAction | a.txt и existing.tar с kept.txt | перезапись или замена existing.tar |
| add-zip | addToArchiveAction | a.txt и existing.zip с kept.txt | перезапись или замена existing.zip |

## Продукт

В строке операции применён паттерн неопределённого кругового прогресса с подписью и действием отмены. Локальные ориентиры — исходник Qt Quick Controls Material/BusyIndicator.qml, FileView.qml (listingActivity), CopyDialog.qml (неизвестный объём и «Cancelling…»), Theme.iconStandard, Theme.spaceS и Motion.reduced. При сокращённом движении остаются текст и ToolbarButton. Повторный запрос блокируется, пользователь видит ожидание остановки. Итог по-прежнему определяется tarFinished, в том числе при гонке с успешной публикацией.

Доставка в crates/hics-fm-qt/src/model/namespace_edits.rs идёт через create_archive, archive_job и stop_archive. В crates/hics-fm-backend-archive/src/edit.rs общий guarded синхронизирует файл, повторно проверяет назначение и отмену перед renameat_with. Транзакцию, fsync, работника и long-cancel не меняли.

## Что измеряется

1. В qa/archive-progress/probe.cpp часы общего qa/cancel-routes/progress_frame.h стартуют перед реальным щелчком tarConfirm. Требуются закрытое подтверждение, работающий контроллер, соответствующая подпись, доступная кнопка Cancel и учитывающий режим движения индикатор. Засчитывается frameSwapped при 0 < ready_ns ≤ frame_ns ≤ 200000000. Это кадр Qt offscreen. Физический вывод на монитор не измеряется.
2. Внутри изолированного профиля LD_PRELOAD задерживает возврат успешного настоящего fsync только для непустого обычного файла с dev/ino ожидаемого .part. На этом участке работник удерживается строго дольше 200 мс. Отсутствие перехвата завершает пробу ошибкой. Снимки running.png и вырезки подписи и кнопки сохраняются после выдержки, отдельно от измерения первого кадра.
3. Щелчок tarNoticeClose должен показать ожидание остановки и отключить кнопку до снятия задержки. До освобождения работника сигнал результата запрещён. После освобождения требуется ровно один tarFinished(3, пустой путь), сообщение об отмене, доступное закрытие и исчезновение уведомления после щелчка.
4. inotify отслеживает каталог с момента перед подтверждением. Допускаются создание, запись и удаление единственного ожидаемого .part. Перемещения, посторонние записи, потеря событий и кратковременная публикация приводят к отказу. После завершения процесса run.py сверяет точный набор имён, типы, число ссылок, устройство, inode, ctime и байты с исходными.

## Локальная проверка

```bash
python3 -B scripts/acceptance.py --plan --requirements REQ-UX-003
/usr/lib/qt6/bin/qmlformat qml/Hics/Files/HicsFileManager.qml >/dev/null
g++ -std=c++20 -Wall -Wextra -Werror -fsyntax-only -fPIC qa/archive-progress/probe.cpp $(pkg-config --cflags Qt6Quick Qt6Test)
python3 -B scripts/check-motion.py
python3 -B scripts/check-translations.py
git diff --cached --check
```

Проверены создание четырёх небольших фикстур и обнаружение остаточного .part и изменения источника на диске. Пять отрицательных проверок verify отклоняют нулевую готовность, обратный порядок времён, 200000001 нс до кадра, удержание ровно 200000000 нс и отсутствие финального маркера при кадре ровно на границе. Эти синтетические проверки не измеряют приложение.

## Интеграционный запуск

Из hics-files на диске, APP указывает на свежий hics-fm-app, OUT на новый каталог в существующем родителе. Требуются Linux с inotify и bwrap, g++ C++20, Qt6Quick, Qt6Test, pkg-config, Python 3.11+ с Pillow, findmnt и timeout.

```bash
python3 -B qa/archive-progress/run.py "$APP" "$OUT"
```

Предлагаемый stage `script:archive-progress`. Нужны восемь независимых каталогов {tar,aes,add-tar,add-zip}-{normal,reduced}, inputs.sha256 в корне, в каждом каталоге probe.log, running.png, tarNotice.png, tarNoticeClose.png, stopping.png и cancelled.png. В каждом журнале должны присутствовать UX003 archive, HOLD archive и PASS archive для соответствующего режима. Общий маркер только при коде 0 — `PASS archive-progress 8/8 real-sync cancelled before publication`.

На этой ветке GUI, сборка и полная приёмка не запускались. Необходимы осмотр кадров, включая читаемость подписи, индикатор, кнопку и отсутствие перекрытий, а также отдельная проверка ru, узкой ширины и контраста. Проба затрагивает запись архивов. Открытие, монтирование, извлечение и копирование требуют собственных свидетельств. Остальные критерии UX-003 и статус реестра без изменений.
