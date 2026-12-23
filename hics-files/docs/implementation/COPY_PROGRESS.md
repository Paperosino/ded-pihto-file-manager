# Прогресс передачи текущего файла

Copy To теперь наблюдает за выполняющейся file copy, а не только за её terminal receipt. `OpContext.copy_progress` переносит общий `Arc<CopyProgress>` через scheduler и дочерние cancellation contexts к local worker. Это ограниченный latest-value snapshot под коротким mutex с номером попытки, полным размером, логической позицией, доступным счётчиком переданных данных и стадией. Ни callback в UI, ни диск, ни пользовательский код под mutex не выполняются. Размер состояния не растёт с файлом; history отдельных chunk events не копится.

Native copy начинает наблюдение после подготовки anonymous target с размером pinned source. После каждого успешного transfer chunk (до 1 MiB для in-kernel paths, bounded buffer для fallback) обновляется логическая позиция. Счётчик монотонный в пределах **попытки**, ограничен размером и включает покрытые holes; reflink и пустой файл могут сразу перейти к finalizing. Это logical coverage, не измерение физической записи/сети и не основа обещания скорости накопителя. KeepBoth retry может начать новую попытку того же файла с нуля.

После set_len, но **до** проверки source, применения metadata, fsync, публикации и journal Commit, stage меняется на `Finalizing`. Это не receipt, не подтверждение успешной копии и не право Undo. Ошибка или отмена с полным счётчиком всё ещё возможна. Backend не объявляет Success через observer; счётчик completed/copy bytes меняет только успешный engine receipt.

CopyJob обновляет последний отчёт независимо от UI. Следующее промежуточное обновление планируется через 100 мс после подтверждения Qt. [Измерения и допуск доставки](MODEL_DELIVERY.md).

QML получает currentBytes/currentTotalBytes decimal strings, без потери u64 при показе текста. Number используется только для приблизительной ширины progress bar, с guard для неизвестного/нулевого размера и clamp. Unknown отличается от empty; при подготовке выводится текст, без выдуманного процента. Финализация показывает «Проверка и сохранение результата…» и скрывает data bar. Существующий item progress/counters остаётся отдельным. Используются HICS Theme primary/surfaceContainer/mOnSurfaceVariant, существующие размеры и шрифт; дополнительные циклы анимации и искусственные задержки не вводятся.

Проверки Rust: bounded/monotonic/reset/unknown/empty/u64::MAX snapshot; реальные dense+sparse copy с наблюдением Finalizing до publication, отменой на checkpoint и отсутствием конечного файла; controlled backend gate перед настоящим LocalBackend проверяет наблюдение data и finalizing **до Commit**, интервал ≥100 ms, реальные результат/engine journal. Gate — тестовая управляемая модель, не естественное воспроизведение медленного диска.

Отдельная `HICS_FM_SMOKE_TRANSFER_FIGURE=1` — только синтетический rendering fixture. Она показывает data/finalizing в настоящем QML root, проверяет строки >2^53, два screenshot states и отсутствие файловых операций. Она ждёт штатного Popup.opened (завершения enter transition) перед кадрами, без sleep. Она не выдаётся за native transfer или замер производительности.

Открыто: общая batch-level EMA/ETA, полная byte-total batch модель с пересчётом, taskbar/notification progress, pause/resume всех операций, общий job manager, длительные native transfers на аппаратной FS matrix, доступность progress bar/screen reader announcements и latency/performance acceptance всей спецификации. Начальная частота отчётов и визуальное отображение текущего файла не закрывают эти требования.


## Скорость и ETA текущего файла

Полоса и обнаружение остановки используют логическое продвижение, включая пропуски. Показанная скорость сглаживает только переданные данные, если бэкенд их измеряет. Для ETA ведётся отдельное сглаживание логического продвижения. См. [разреженные файлы и прямую запись](INDEPENDENT_COPY.md).

TransferEstimate в Rust использует монотонные timestamps наблюдений, а не wall clock. Для очередного интервала Δt сначала вычисляется **integer delta bytes**, затем rate = delta / Δt. Так единичное продвижение рядом с u64::MAX не теряется при вычитании двух округлённых f64. Скорость — time-weighted EMA с τ = 3 s: alpha = 1 − exp(−Δt/3), вычисляемая через exp_m1 для малых интервалов. Первая ненулевая скорость инициализирует EMA; последующие нулевые delta её затухают. Это τ EMA, не прямоугольное среднее последних трёх секунд; фактические интервалы/Skip учитываются.

ETA доступна только для Data с known positive total, после ≥2 s от первого наблюдения этой попытки и при ≥5% логического покрытия. Порог процентов сравнивается через u128 без overflow/float rounding. ETA = ceil(remaining / EMA логического продвижения), только finite positive, максимум 7 дней; более далёкий прогноз скрывается как недостаточно полезный. Это дополнительный консервативный product guard, не требование спецификации. Нулевой остаток/empty/unknown/preparing/finalizing не получают ложного времени завершения.

После ≥3 s без наблюдавшегося продвижения обе оценки скрываются и появляется «Ожидание данных…». Новые данные восстанавливают измерение; EMA продолжает учитывать прошедшие интервалы. Retry получает отдельный attempt epoch от CopyProgress.begin, даже если между UI ticks его новый counter уже обогнал старый. Смена epoch/total, counter regression или backwards observation clock заново инициализируют baseline. Checked epoch counter не переполняется в старую идентичность: при exhaustion telemetry остаётся unknown, не мешая самой операции.

QML получает finite optional speed/ETA и stalled flag. Единицы Б/с, КиБ/с, МиБ/с, числовое форматирование через Qt.locale(); текст говорит «Темп подготовки», а tooltip с существующими HICS поверхностями/шрифтом/radius/fastEffects/reduced-motion объясняет logical coverage/holes и отдельную финализацию. Number здесь относится только к приблизительным оценкам, точные current byte counters остаются decimal strings. Финальный receipt, error/cancel и новый файл очищают estimates; завершённое копирование не сохраняет старый прогноз. Global batch ETA, другие операции и taskbar остаются отдельными незакрытыми требованиями.

Детерминированные tests используют ручные Instant offsets без sleep: EMA decay/recovery, irregular sampling/duplicate instant, оба ETA gates, finalization, unknown/empty, retry с новым счётчиком выше старого, size/counter/clock reset, precision возле u64::MAX и скрытие слишком далёкого прогноза. Rendering fixture дополнительно показывает скорость/ETA, stalled и finalizing; это synthetic presentation evidence, не benchmark.

Пауза текущего Copy To transfer описана в COPY_PAUSE.md: requested/paused скрывают и сбрасывают estimates; resume начинает новое наблюдение. Это не полный общий pause/resume scheduler.

Phase 1 теперь имеет отдельный checkedSources progress и кооперативную паузу проверок выбранных корней (COPY_PAUSE.md). Он не выдаётся за рекурсивное перечисление или общий byte/ETA total задания.
