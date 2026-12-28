# Передача разработки HICS Files

28 декабря · 78e3fe21 + DSH до 308ca0e6 и маршруты вставки. REQ-KBD-001, REQ-KBD-131 и REQ-ENG-016 остаются partial. run170, 21 этап диагностики PASS, workspace 1863 PASS, 4 пропуска. §13 теперь 87 строк Qt, 8 в приложении и 31 исключение.

28 декабря · ARC-024 принят в run167. 1847 met, 30 partial, 1 unassessed. Карта проверок в audits/arc024-20261228.md.

28 декабря · ARC-024. Устранено зависание при панике переноса в корзину. Общая проверка run157 прошла, остаётся partial.

28 декабря · PERF-006 переведён в partial. 1846 met, 31 partial, 1 unassessed (исторический OPS-130). См. audits/perf006-0901.md.

28 декабря · DSH 6ef591ca интегрирован. A11Y-042, INT-123, TEST-082, UX-026 приняты на общей версии. 1846 met, 30 partial, 2 unassessed (OPS-130 и PERF-006). Подробности в sessions/20261225T182913Z.md.

28 декабря · VFS-105/107. Изолирована передача обычных файлов, проверена подмена родителя при паузе. FUSE, проверка канала и регрессия NFS прошли. Оба partial. См. MOUNT_PROBE_WORKER.md.

28 декабря · RISK-004. Глубокая настройка уровня Dolphin разрешена без численного потолка. Решение R-P01 в главе 26. 1842 met, 31 partial, 5 unassessed.

28 декабря · TEST-073. Карта клавиш §13 содержит 93 тестируемые строки и 33 обоснованных исключения. 1841 met, 31 partial, 6 unassessed. Отдельная задача TEST-082 остаётся открытой.

28 декабря · META-049 и META-127 прошли приёмку от 207b18a1. 1840 met, 31 partial, 7 unassessed. Смена владельца изолирована в помощнике. Ошибка NFS при записи ACL проходит до редактора. Доказательства в протоколах и журнале 20261225T182913Z.

28 декабря · 12:37 МСК. Серия 53ff2176 завершена. В реестре 1838 met, 33 partial и 7 unassessed. Строгий Clippy и NFS прошли. Навигация и AT-SPI не прошли полностью. См. [протокол интеграции](audits/integration-1124.md) и [гостевые проверки](audits/nfs1050.md). Полный workspace run38 относится к 8986eaaf, для последующего объединения выполнены профильные проверки.

28 декабря 2026 г. Приняты REQ-ARC-041, REQ-INT-125 и REQ-TEST-027 на 8986eaaf, протоколы bdfcae87. Реестр содержит 1838 met, 33 partial и 7 unassessed. Сохранены приёмки META-041, INT-162 и VFS-102.

28 декабря · объединены результаты run19 и run25. Приняты REQ-INT-162 и REQ-VFS-102 на dbb56767, сохранена приёмка REQ-META-041. Реестр содержит 1835 met, 33 partial и 10 unassessed. См. [проверку команд панели](VFS_MIGRATION.md) и [журнал](sessions/20261225T182913Z.md).

28 декабря 2026 г. Принят REQ-META-041 в 4aad37b9. Реестр содержит 1833 met, 35 partial и 10 unassessed. Реальное размонтирование и отбрасывание устаревшей публикации описаны в [VOLUME_DISCOVERY](VOLUME_DISCOVERY.md). Изменения из экспериментальных веток в эти числа не входят.

28 декабря 2026 г. Кандидат 1b0c2335 проходит интеграцию. Ограничения чтения по открытому дескриптору и отмены описаны в [MOUNT_PROBE_WORKER](MOUNT_PROBE_WORKER.md), [RUNTIME_CANCELLATION](RUNTIME_CANCELLATION.md) и [LISTING_CANCELLATION](LISTING_CANCELLATION.md). В [CI_AND_VISUAL_GUIDE](CI_AND_VISUAL_GUIDE.md) приведён результат 50 doctest. Приёмка всего кандидата продолжается.

27 декабря · 8b1039cc. Первый кадр 681,32 мс, интерактивность 741,03 мс. Превышены 400 мс, нужен эталонный стенд. Готовность нового окна 738,12 / 1099,97 мс для 0 / 10 000 файлов при бюджете 120 мс. Вкладки 18,74 / 30,07 мс. VFS 226,12 мс, cp 130,39 мс. Превышены 120 мс и 1,5× cp. F5 normal 1452 мс при бюджете 250 мс, 87 синхронизаций журнала. 1810 met, 20 partial, 48 unassessed.

27 декабря · 223b8d58. Первый кадр 735,39 мс, интерактивность 795,70 мс. Превышены 400 мс, нужен эталонный стенд. Готовность нового окна 800,66 / 1160,86 мс для 0 / 10 000 файлов при бюджете 120 мс. Вкладки 30,75 / 29,23 мс. VFS 239,46 мс, cp 133,02 мс. Превышены 120 мс и 1,5× cp. F5 normal 1479 мс при бюджете 250 мс, 87 синхронизаций журнала. 1810 met, 20 partial, 48 unassessed.

27 декабря · 5c4be606. Первый кадр 724,95 мс, интерактивность 785,82 мс. Превышены 400 мс, нужен эталонный стенд. Готовность нового окна 774,85 / 1131,76 мс для 0 / 10 000 файлов при бюджете 120 мс. Вкладки 18,75 / 28,97 мс. VFS 241,13 мс, cp 133,39 мс. Превышены 120 мс и 1,5× cp. F5 normal 1519 мс при бюджете 250 мс, 87 синхронизаций журнала. 1810 met, 20 partial, 48 unassessed.

27 декабря · 038509e6. Первый кадр 712,99 мс, интерактивность 775,16 мс. Превышены 400 мс, нужен эталонный стенд. Готовность нового окна 779,04 / 1137,66 мс для 0 / 10 000 файлов при бюджете 120 мс. Вкладки 19,10 / 29,37 мс. VFS 252,76 мс, cp 136,00 мс. Превышены 120 мс и 1,5× cp. F5 normal 1823 мс при бюджете 250 мс, 87 синхронизаций журнала. 1810 met, 20 partial, 48 unassessed.

27 декабря · 6ac19af3. Повторная серия, первый кадр 729,79 мс, интерактивность 789,69 мс. Локальный стенд выше 400 мс. Требуется эталонный стенд. Окно, первый кадр / готовность. Пустая папка 708,13 / 782,43 мс, 10 000 файлов 706,10 / 1144,34 мс. Вкладки 31,11 / 32,27 мс. Окно превышает 120 мс. VFS 238,33 мс, cp 129,95 мс. Превышены 120 мс и 1,5× cp. F5 normal 1547 мс при бюджете 250 мс, 159 синхронизаций журнала. 1810 met, 20 partial, 48 unassessed.

27 декабря · 8abbfd8f. Тёплый запуск до первого кадра 770,74 мс, до интерактивности 831,27 мс. Лимит 400 мс превышен на локальном стенде. Нужен эталонный стенд. Окно при работающем процессе, первый кадр / готовность. Пустая папка 759,53 / 834,00 мс, 10 000 файлов 749,86 / 1196,21 мс. Вкладки 24,36 / 32,26 мс. Окно превышает 120 мс. VFS 237,13 мс, cp 130,07 мс. Превышены 120 мс и 1,5× cp. F5 normal 1703 мс при бюджете 250 мс, 159 синхронизаций журнала. 1810 met, 20 partial, 48 unassessed.

27 декабря · f7d5e293. Медианы первого кадра и готовности второго окна в мс. Пустая папка 790,38 / 867,33, 10 000 файлов 788,54 / 1234,96. Превышены 120 мс. VFS 251,68 мс, cp 132,21 мс. Превышены 120 мс и 1,5× cp. F5 normal 1725 мс при бюджете 250 мс. 159 синхронизаций журнала. 1810 met, 20 partial, 48 unassessed.

27 декабря · 677cbf26. 1810 met, 20 partial, 48 unassessed. [Медиана Ctrl+T на 10 000 файлов около 32 мс](FIRST_FRAME_OBSERVERS.md). [Пакетное копирование](BATCH_COPY_MEASUREMENTS.md).

27 декабря · a2ec2a47. 1810 met, 20 partial, 48 unassessed. [SSH, DAV, индекс](TRASH_DESCRIPTOR.md), [90 запусков Release](FIRST_FRAME_OBSERVERS.md).

27 декабря · 9bdbb441. 1810 met, 20 partial, 48 unassessed. 129 диагностических стадий, 20 адресных Rust-проб и девять трасс. [Границы](TRASH_DESCRIPTOR.md).

27 декабря · f892f867. 1810 met, 20 partial, 48 unassessed. [Результаты 101 стадии](sessions/20261225T182913Z.md).

27 декабря · f9ecbbce. 1810 met, 20 partial, 48 unassessed. TEST-080 принят. [Журнал](sessions/20261225T182913Z.md).

27 декабря · 58a35802. 1809 met, 21 partial, 48 unassessed. SEC-001 прошёл строгую приёмку. [Блок из 10 ID](sessions/20261225T182913Z.md).

27 декабря · 9dc32f28. 1808 met, 22 partial, 48 unassessed. [10 ID](sessions/20261225T182913Z.md). ZipCrypto, редактирование ZIP и разделитель панелей.

27 декабря · 52a7b04b. 1808 met, 22 partial, 48 unassessed. ZIP, CAB, обход предков, Wayland и RustSec — [10 ID](sessions/20261225T182913Z.md).

27 декабря · d48a8323. 1808 met, 22 partial, 48 unassessed. Проверены 10 ID. M-05, наблюдение ссылок и групповые копии описаны в [журнале](sessions/20261225T182913Z.md).

27 декабря · e8efaa93. 1808 met, 22 partial, 48 unassessed. [Проверены 10 ID](sessions/20261225T182913Z.md). Изменены ACL, фокус панели, проверка RTL и F5.

27 декабря · df8c8b35. 1808 met, 22 partial, 48 unassessed. [Диагностика 11 ID](sessions/20261225T182913Z.md), [отложенный медиаплеер](FIRST_FRAME_OBSERVERS.md).

27 декабря · c00b5e8a. 1808 met, 22 partial, 48 unassessed. ZIP, журнал, ancestry и AT-SPI проверены в [блоке десяти ID](sessions/20261225T182913Z.md).

27 декабря · e56016c4. 1808 met, 22 partial, 48 unassessed. [Измерения](BATCH_COPY_MEASUREMENTS.md) и [проверка девяти требований](sessions/20261225T182913Z.md).

27 декабря · 1a224fa2. В [журнале](sessions/20261225T182913Z.md) описаны EXDEV, проверки EAGAIN и Undo через AT-SPI. 62 стадии diagnostic прошли. Статусы без изменений, 1808 met, 22 partial и 48 unassessed.

27 декабря · 9455c16d. 1808 met, 22 partial и 48 unassessed. [Отмена создания](INTERACTION_LIFECYCLE.md), [проверки томов](WINDOW_ADMISSION.md), [контроль major](MAJOR_UPDATES.md). Все три ID остаются partial.

27 декабря · 934a3edc. 1808 met, 22 partial и 48 unassessed. [Архивы](ARCHIVE_BUDGETS.md) на SATA ext4 — 13 значений в пределах бюджета. [PR](CHAPTER_PR.md) получил три переносимых задания. [Зависимости](SUPPLY_CHAIN.md) — 18 срабатываний. Внешние стенды не подтверждены.

27 декабря · 1808 met, 22 partial и 48 unassessed. [Поиск и RTL](INTERACTION_LIFECYCLE.md) и [архивы](ARCHIVE_BUDGETS.md) проверены локально. TEST-120 получил проверку данных гостей. Все четыре требования остаются partial.

27 декабря · Принят VFS-094 по конфигурации CI. 1808 met, 22 partial и 48 unassessed. [Результаты VFS](VFS_TELEMETRY.md) включают 11 измерений и две недоступные ФС. Пройдены новые сценарии AT-SPI. [Допуск обновлений](MAJOR_UPDATES.md) требует внешней проверки.

27 декабря · Приняты PERF-001 и PERF-010. 1807 met, 23 partial и 48 unassessed. [59 замеров](audits/chapter-four.json), 24 превышения на рабочей машине. Продвинуты PLAN-003, TEST-080 и пакетное копирование.

27 декабря · [TEST-090](CHAPTER_BENCH.md) принят. 1805 met, 25 partial, 48 unassessed. В локальной серии 5 превышений из 23 дополнительных замеров.

27 декабря · [ENG-025](CLONE_COST.md) принят. 1804 met, 26 partial и 48 unassessed. Продвинулись [VFS-094](VFS_TELEMETRY.md), [ARCV-076](ARCHIVE_BUDGETS.md) и [TEST-120](../qa/nightly-compatibility.md).

27 декабря · ENG-026 · [Владение строками и измерение дерева](STRING_OWNERSHIP.md). 1803 met, 27 partial и 48 unassessed. Потребители TreeRow теперь заимствуют отображаемое имя до следующей мутации дерева.

26 декабря · API-005 · [Подписанные поставщики действий](ACTIONS.md). 1802 met, 28 partial и 48 unassessed. [Проверка цепочки каталогов](ANCESTRY_RECHECK.md) и [измерения](CHAPTER_BENCH.md) приняты как частичная работа.

26 декабря · SEC-141 и TEST-170 приняты. [Согласие и отзыв](PRIVATE_DIAGNOSTICS.md) действуют на первом запуске и в настройках. Передачи отчётов нет. 1801 met, 29 partial и 48 unassessed.

26 декабря · Интеграция ENG-122 поверх 6219af6b. В реестре 1799 met, 31 partial и 48 unassessed. [Проверка каждой ревизии PR](CI_AND_VISUAL_GUIDE.md). TEST-010 остаётся partial до фактического замера. Переприёмка прежних met отложена до завершения обеих очередей.

26 декабря · f5bb2598. ENG-100 принят. 1798 met, 32 partial, 48 unassessed. [Размещение тестов и сверка имён](RUST_INTERFACES.md), [публичные ошибки](TYPED_ERRORS.md).

26 декабря · b9571b00. ENG-100 — осталось 36 тематических модулей и copy_job. [Сверка имён](RUST_INTERFACES.md). 1797 met, 33 partial, 48 unassessed.

26 декабря · 855958a2. ENG-100 — из 81 модуля с нестандартными именами осталось 53. Внешний copy_job остаётся. [Контроль размещения](RUST_INTERFACES.md). 1797 met, 33 partial, 48 unassessed.

26 декабря · f8ebf9fb. ENG-100 — остался copy_job и 81 встроенный модуль с тестами вне mod tests. Проверены 74 пути интеграционных целей Cargo. 1797 met, 33 partial, 48 unassessed. [Модули и тесты](RUST_INTERFACES.md).

26 декабря · e1031fb2. ENG-100 — два прямых внешних объявления вместо девяти. Переизданы 20 протоколов. 1797 met, 33 partial, 48 unassessed. [Модули и тесты](RUST_INTERFACES.md).

26 декабря · b99e3bd7. ENG-100 — осталось 9 прямых и 3 вложенных внешних тестовых модуля. 108 проверок клавиатуры прошли. Переприняты A11Y-017, API-012, META-129, VFS-088. 1797 met, 33 partial, 48 unassessed.

26 декабря · API-021 принят на d1ca0cf4. 1797 met, 33 partial, 48 unassessed. [Выбор URI](FILE_PICKER.md) — поиск, localOnly и FTPS на 990.

26 декабря · OPS-133 принят на 3b601e7d. 1796 met, 34 partial, 48 unassessed. [Сигналы Qt](MODEL_DELIVERY.md) — 109, 115 и 117 мс, максимум 10 Гц.

26 декабря · 3acfcdb9. ENG-100 · 11 модулей перенесены, осталось 17 прямых и 3 вложенных. Обновлены 37 протоколов без повышения статусов. [Подробности](RUST_INTERFACES.md).

26 декабря · ENG-046 принят на 79903188. Проверены 386 исходников и 18 целей Clippy. В реестре 1795 met, 35 partial, 48 unassessed. [Проверки Rust](RUST_INTERFACES.md).

26 декабря · 8f520592. Запрет индексации расширен на весь Qt в охвате syn. Осталось 246 прямых индексов и 28 внешних модулей тестов. [Проверки Rust](RUST_INTERFACES.md). [Фоновая доставка](MODEL_DELIVERY.md) превысила 117 мс, OPS-133 остаётся partial.

26 декабря · 76f9b830. ENG-046 остаётся partial. Расширена проверка 14 крейтов, прямые индексы 722 → 560, в распознанных аргументах макросов 22 → 0. [Контракты Rust](RUST_INTERFACES.md). Реестр 1794 met, 36 partial, 48 unassessed.

26 декабря · 1b1a91c8. ENG-050 прошёл единую приёмку. 1577 тестов за 47,5 с на 1d6330b8, 4 пропуска. Девять модулей тестов перенесены в файлы реализации. [Миграция Rust](RUST_INTERFACES.md).

26 декабря · bee779d2. Переход по startDirectory в GVfs, явный FTPS, MTP и проверка границ во всём storage. API-021 и ENG-046 остаются partial.

26 декабря · 12d27cf4. ProcPin для linkat и readlinkat, 82 этапа диагностики PASS. [Границы](TRASH_DESCRIPTOR.md).

26 декабря · ec1b19af. Срабатывания cargo-deny 23 → 18. Rust 1.85 сохранён. Локальная база, новых met нет. [Сводка](SUPPLY_CHAIN.md).

26 декабря · 8c44bc15. Срабатывания cargo-deny 28 → 23. Rust 1.85 сохранён. Локальная база, новых met нет. [Сводка](SUPPLY_CHAIN.md).

26 декабря · 52b9c100. Фильтр 100 тысяч строк до одной занял 539.4 мс при цели 50 мс. Между сигналами удаления строк прошло 11.0 мс. F5 сохранил результат без вставок. [Замеры](CHAPTER_FOUR_DIAGNOSTICS.md).

26 декабря · b27b9b9d, fe98dc82 и 10778611. Фильтрация 100 тысяч строк до одной заняла 9669.6 мс. Из них 8695.4 мс между сигналами начала и конца удаления строк модели. Это интервал обновления представления, файлы не удалялись. [Замеры](CHAPTER_FOUR_DIAGNOSTICS.md).

26 декабря · d62610f4. Очистка корзины и карантина через дескрипторы, повторное открытие и очистка временного дерева NFS. Диагностика 10 ID прошла, 1793 met / 37 partial / 48 unassessed. Границы в TRASH_DESCRIPTOR.md.

26 декабря · 1793 met / 37 partial / 48 unassessed. Устранено повторное закрытие Notify. Добавлены два измерения §4. Срок доставки OPS-133 превышен, см. MODEL_DELIVERY.md и CHAPTER_FOUR_DIAGNOSTICS.md.

26 декабря · 1793 met / 37 partial / 48 unassessed. Принято TEST-060 на 28fff46a. Для системных операций сохранены независимые пределы, см. RUNTIME_MODEL.md.

26 декабря · 1792 met / 38 partial / 48 unassessed. ENG-032 принят на a53ae00e. TEST-060 остаётся частичным, 18 кандидатов в tooling/real-test-waits.txt.

26 декабря · 1791 met / 39 partial / 48 unassessed. Принято TEST-114. Проверен полный план безопасности под UID 1000, включая установку с Weston 15.0.1. Использован отдельный WESTON_PREFIX с libdisplay-info.so.3. Системная версия .4 несовместима с этим бинарником. См. протокол REQ-TEST-114.

26 декабря · 1790 met / 40 partial / 48 unassessed. Принято PERF-017. Для F5 normal подтверждены 7 групп на 401 файл, восстановление после отказа барьера, общий Undo с сохранением оригиналов. Замер 79 групп относится к отдельным 5000 файлам. Общий прогон 1558/4/0 за 56,1 с. Сверены имена 92 Rust-проб partial по --list, пять исправленных проб прошли отдельно с --exact. Это не означает выполнения всех 92. На TEST-114 обнаружены две устаревшие проверки SEC-023.

26 декабря · 46378c41. 1789 met / 41 partial / 48 unassessed. VFS-202 — met. Межтомная корзина и directorysizes проверены на закреплённых объектах. На хосте без subordinate UID доступна проверка ACL под непривилегированным UID в изолированном госте. См. TRASH_TREE.md.

26 декабря · a737c7d5. Вход в локальный том через openat2, рекурсивное наблюдение от dirfd, метаданные от закреплённого объекта. Восемь отказов ELOOP, контрольный файл с байтом ff прочитан. См. LOCAL_ENTRY.md.

26 декабря · 52425f27. Журнал F5 normal на 5000 файлах дал 159 синхронизаций вместо 5080. 6159 мс в debug, бюджет 250 мс превышен. Строгий режим не менялся. См. COPY_DURABILITY.md.

26 декабря · Пакеты F5. F5 debug/offscreen, 5000 × 4096 байт. normal 53394 мс, смешанный 123033 мс, strict 141813 мс. В normal журнал вызвал fsync 5080 раз за 44.383 с суммарно. PERF-017 возвращён в partial. 1788 met, 42 partial, 48 unassessed. См. COPY_DURABILITY.md.

26 декабря · 12 partial по бюджетам и копированию. 13 привязок §4, 10 диагностик Qt. F5 за 86676 мс, 856 сигналов, наибольший интервал 206.534 мс по всем фазам. VFS 408.163 мс, cp 157.403 мс, отношение 2.593. 79 пакетов, 5000 файлов, без пофайлового обхода. См. CHAPTER_FOUR_DIAGNOSTICS.md.

26 декабря · VFS-032/033, SEC-020/021 partial. Проверены пять открытий кэша через общий openat2, отказ при симлинке вместо блокировки, точный компонент и сырое имя. В strace гонки RENAME_EXCHANGE два реальных EAGAIN на slot/../marker. Оба повтора сохранили BENEATH и NO_MAGICLINKS и прочли свой маркер. Ещё 20 прогонов без выхода за границу. Проверить оставшиеся точки входа в том, открытие через procfs, обход родителей в ancestry и открытия других бэкендов. Проба статуса ссылок при обычной навигации ограничена NO_XDEV и NO_MAGICLINKS, но допускает выход в соседний каталог. TEST-060. 21 кандидат реального ожидания, включая четыре перехода inotify, два сценария ops и проверку самого ограничителя. См. tooling/real-test-waits.txt. Реальные таймеры процессов, каналов, FIFO, восстановления и дисковых операций требуют дальнейшей проверки. INFO REQ-TEST-002 cargo test wall time 61.8 s (includes any rebuild) INFO workspace passed=1543 skipped=5 failed=0 FAIL REQ-TEST-032 skipped=5, baseline=4, unexpected=['foreign_owner_acl_change_is_permission_denied'] FAIL REQ-TEST-002 the suite does not pass

26 декабря · TEST-060 partial. Пять сценариев с start_paused прошли 25 серий. В каждой 32 удаления каталога с возвратом inotify-слота, пауза пакета, пауза в stat и до цели, передача и финализация до публикации. Независимый ограничитель дискового ожидания учитывается отдельно. 14 кандидатов в tooling/real-test-waits.txt. Четыре disk_guard остаются реальными ограничителями по 3 с. Остались процессы, D-Bus, синхронные каналы, FIFO, остановка runtime и восстановление индекса. Проверить косвенные вызовы таймеров. INFO REQ-TEST-002 cargo test wall time 60.9 s (includes any rebuild) INFO workspace passed=1539 skipped=5 failed=0 FAIL REQ-TEST-032 skipped=5, baseline=4, unexpected=['foreign_owner_acl_change_is_permission_denied'] FAIL REQ-TEST-002 the suite does not pass

26 декабря · REQ-VFS-202 partial. Общая проверка Provider для LocalBackend, ArchiveBackend, SearchBackend и прямого GVfs Client прошла. Три URI-бэкенда и клиент D-Bus. Проверены полный состав, ограничения rename/xattr/sparse/atomic-replace и отказ поиска без изменения файлов. Полный scripts/test-gvfs.sh PASS. Изолированная команда и общий CLI на отдельных шинах отказали в rename/copy/replace без мутации, восстановили монитор и дважды перечислили 452 объекта с единственным явным QueryInfo на шину. VFS-071 проверяется по графу адаптера, ldd обработчика и разнице двух сборок CLI. Общий CLI по-прежнему связан с GIO. fmt, строгий Clippy workspace и CLI с gvfs PASS. CI 1539 passed / 5 skipped / 0 failed, 80,3 с. Единая приёмка заблокирована. Нужен стенд с subordinate UID map для foreign_owner_acl_change_is_permission_denied и повторный замер workspace в пределах 60 с.

26 декабря · TEST-060 partial. ae6568f7. Прямые ожидания — 28 → 15 тестов, 39 → 20 вызовов. 14 сценариев переведены на паузу часов. Добавлена отдельная проверка трёх тиков preflight без диска. 15 кандидатов в tooling/real-test-waits.txt. Остались интеграция copy_job, inotify, реальные процессы и D-Bus, синхронные каналы, FIFO, остановка runtime и восстановление индекса. Проверить также вызовы через помощников и сохранить внешние ограничения зависших операций. Итоговые 12 Qt-тестов прошли 10 параллельных серий. После остановленного SIGTERM запуска ci4 полный ci5 дал 1538 passed / 5 skipped / 0 failed за 55,4 с. CI FAIL TEST-032 — недоступна subordinate UID map для foreign_owner_acl_change_is_permission_denied, baseline 4 не менялся.

26 декабря · TEST-060 partial. 93a32fbf. 21 тест переведён на start_paused. Одинаковый сканер на 6b531713 и текущем коде нашёл 48 → 28 тестов с реальными ожиданиями, 69 → 39 вызовов. 25 адресных тестов прошли четыре серии. 28 кандидатов на реальные ожидания в tooling/real-test-waits.txt. Четыре теста copy_job требуют синхронизации с внешним исполнителем до перехода на виртуальные часы. Проверить также косвенные вызовы в помощниках.

26 декабря · OPS-133 partial. 44d01ae7. Прямые сигналы Qt, число и максимум интервала в мс — 100/110, 259/131, 286/115. Пик 10 в каждой серии. При навигации превышены 117 мс. Разделить стоимость смены состояния папки и обработки сигналов QML внутри Enter и Home. См. MODEL_DELIVERY.md. Реестр 1789 met / 41 partial / 48 unassessed.

26 декабря · 19ec152e · OPS-133. Сигналы Qt (количество / максимум мс) на 19ec152e: 101/106, 205/110, 269/138. Пик 10 в каждой серии. Стабильная доставка за 117 мс не доказана. SWITCH. Не повторять подбор размера порции. Нужен профиль главного потока при переходе между папками. Реестр 1789 met / 41 partial / 48 unassessed.

26 декабря · c6ca7ab3. Штатный набор после исправления поиска: 1535 passed / 5 skipped / 0 failed за 59,4 с. CI блокирует пропуск ACL сверх baseline.

26 декабря · 099d3058. REQ-ENG-032. CLI сообщает об ошибке stdout, наблюдатель XDG передаёт JoinError, результат потерянного получателя не запускает повторную операцию. Библиотеки и бинарники проходят clippy::let_underscore_must_use. Реестр 1789 met / 41 partial / 48 unassessed.

26 декабря · 4ac23088. REQ-ENG-032 остаётся partial. Проверены очистка аренды архива/SFTP, корзина, доставка результатов в Qt и завершение кодировщика. Счётчик 1789 met / 41 partial / 48 unassessed. Доказательства и границы в сессии 20261225T182913Z.

26 декабря · c7d3a1ea. Закрыт поздний допуск служб VFS, подключены 80 проб SEC, исправлены проверки SIGTERM и STORAGE. 1789 met / 41 partial / 48 unassessed. Новый протокол не выдан из-за 69,1 с при бюджете workspace 60 с.

25 декабря · сессия 20261225T182913Z. Подтверждён REQ-ARC-006: Draining закрывает допуск preview/thumbnail, ждёт активные задания и отслеживаемые службы VFS; длинное копирование отслеживается, поэтому частичный `copy.batch` успевает записаться до выхода. Реестр 1789 met / 41 partial / 48 unassessed. Следующий блок — REQ-TEST-114 (привилегии тестов безопасности).

25 декабря · сессия 20261225T182913Z. Подтверждён REQ-SEL-986: двойной клик по исполняемому файлу соблюдает `view.exec_double_click` (launch/open/ask), запоминает выбор в сеансе и требует подтверждения для файла другого владельца. Реестр 1788 met / 42 partial / 48 unassessed. Следующий блок — Draining фоновых служб REQ-ARC-006.

25 декабря · второй этап, 62 закрытия. Реестр 1787 met / 43 partial / 48 unassessed. Первый этап 20/20. Закрыты REQ-ASY-020 и REQ-ASY-021 (blocking timeout). Продолжение — оставшиеся 43 partial.

24 декабря · 7ff8e523. Панель отмены различает восстановление из корзины и перемещение после перезапуска. Проверено 10 partial, повышений нет.

24 декабря · 26358e85. Исправлен цикл ширины нижней панели свойств в RTL. Пройдены четыре цепочки свойств, переименования, корзины и Undo. См. INTERACTION_LIFECYCLE.md. Десять partial, без повышения.

24 декабря · f901fa6f. Сверка одинаковых снимков и подготовка переименований в фоне. На 100k конечный прирост 206468 КиБ. Десять partial. См. METADATA_WINDOW.md.

24 декабря · 09887cfd. MIME больших локальных папок без группировки определяется по пакетам. Первый кадр 100k по имени 276,79 мс вместо 1455,71 в паре debug. RSS остаётся высоким. Десять partial, без повышения. См. METADATA_WINDOW.md.

24 декабря · e935ad88. Большие локальные папки по имени получают окно метаданных и приоритет при прокрутке. При сортировке по времени и размеру сохраняется полное чтение. Десять partial, без повышения. См. METADATA_WINDOW.md.

24 декабря · 939b8b09. Подтверждён REQ-VFS-093. Пять гистограмм metrics, диагностика потокового листинга, парные измерения 10k и 100k. В приложении Qt по-прежнему запрошены полные метаданные. См. VFS_TELEMETRY.md.

24 декабря · 59841fd9. Вкладки одного окна сохраняют собственные режим и масштаб. Добавлены восстановление после SIGKILL на опубликованном снимке, проверка подсветки и совместимости. Подробности в TAB_SESSION.md.

24 декабря · 189ef872. Для каждой команды расширения действуют собственные одноразовые разрешения. Полный набор манифеста больше не принимается, если он шире необходимого. См. ACTIONS.md.

24 декабря · 914e42ea. Закрытый канал подтверждения останавливает наблюдатель. Loom выполняет три модели переходов. Для ZIP и TAR есть контроль состояния в памяти. См. ISOLATED_CONTRACTS.md.

24 декабря · 874b33bf. Из ядра вынесены загрузка MIME, кэш миниатюр и проверки диска. Переезд импортов и проверка 293 тестов описаны в CORE_ISOLATION.md.

24 декабря · 3f0b0771. Первое окно запускает наблюдателей после кадра. До кадра 0 регистраций XDG и 0 поэлементных statx в контрольной трассе. См. FIRST_FRAME_OBSERVERS.md. Результат реестра без повышений.

24 декабря · Пакет F5 проверяет ёмкость один раз до Begin. Два ожидания прерываются. Замеры до и после в WINDOW_ADMISSION.md. Бюджет превышен.


47034285 · Копирование 5000 × 4096. VFS Release 319,37 мс, F5 debug 118697 мс. Оба бюджета нарушены. См. BATCH_COPY_MEASUREMENTS.md. Реестр 1700 met, 114 partial, 64 unassessed.

Сессия 20261223T233540Z. Все 16 сценариев §7.2 запускаются по именам. Превышение бюджета 5000 файлов остаётся. Реестр 1700 met, 110 partial, 68 unassessed.

Сессия 20261223T231302Z. Замороженный SDK восстановлен без изменения эталона. Из 1878 требований 1699 met, 104 partial, 75 unassessed. Исправлена очистка подменённого временного файла миниатюры.

Направления интерфейса и свежесть кадров, сессия 20261223T225547Z. 1698 met, 96 partial, 84 unassessed. Замороженный API отдельно не прошёл test-release-contracts.py из-за tracing.

[Разделяемые описания Qt](MODEL_DELIVERY.md), [журнал](sessions/20261223T222834Z.md). На 100000 строк медиана экономии 8310 КиБ в четырёх парах, одна регрессия. Бюджет 60 МиБ не достигнут. 1696 met / 90 partial / 92 unassessed.

[Измерения Release и плотной сетки](MODEL_DELIVERY.md), [журнал](sessions/20261223T220645Z.md). Десять ID проверены на программном Qt. Эталонные бюджеты не приняты. 1696 met / 90 partial / 92 unassessed.

[Просмотр локальных отчётов](PRIVATE_DIAGNOSTICS.md), [журнал](sessions/20261223T212132Z.md). Меню и палитра команд, два вида записи и проверка прокрутки при 200 %. Передача отчётов приложением отсутствует. 1696 met / 89 partial / 93 unassessed.

[JUnit и проверки PR](CI_AND_VISUAL_GUIDE.md), [журнал](sessions/20261223T211026Z.md). TEST-131 принят по локальной проверке конфигурации и XML, TEST-133 проверен заново. Доставка в GitHub Actions ещё не наблюдалась. 1695 met / 87 partial / 96 unassessed.

[Защита редактора ZIP и TAR](ARCHIVE_OPERATIONS.md), [журнал](sessions/20261223T205505Z.md). Проверены два этапа замены, конфликт имени и повторы открытия. Реальная установка флагов запрещена стендом. 1694 met / 80 partial / 104 unassessed.

[Приватная диагностика](PRIVATE_DIAGNOSTICS.md), [журнал](sessions/20261223T202918Z.md). SEC-140 принят по локальным сценариям и контролю явного WebDAV. Просмотр отчётов CLI без создания профиля. 1694 met / 79 partial / 105 unassessed.

[Первый кадр каталога](MODEL_DELIVERY.md), [журнал](sessions/20261223T200700Z.md). 1693 met, 78 partial, 107 unassessed. После первого swap выполняется очистка монтирований. Бюджет доставки прогресса при навигации превышен.
[Доставка строк и миниатюр](MODEL_DELIVERY.md), [журнал](sessions/20261223T191304Z.md). Пакеты по 1024 строки с паузой 16 мс, сброс при смене URI и отложенные миниатюры по панелям. Прогресс по подтверждению Qt, 10 Гц с допуском на доставку до 117 мс. Во время навигации превышен лимит задержки OPS-133. Полный stat каталога остаётся.

[Фоновые задания и модель Qt](RUNTIME_MODEL.md), [журнал](sessions/20261223T162444Z.md). 1679 met, 61 partial, 138 unassessed. Лимиты трёх пулов, учёт запуска через Spawner, пакетные метаданные дерева, виртуальный debounce, проверка сигналов Qt и семь серий Criterion. Четыре незакрытых условия вынесены в очередь.

[Контракты QML и большие каталоги](PRESENTATION_CONTRACTS.md). 1649 met, 54 partial, 175 unassessed. [Журнал](sessions/20261223T135203Z.md). Дробные секунды сохраняются. PERF-012 требует догрузки метаданных в Qt.

[Контракт выпуска и аварийные отчёты](RELEASE_CONTRACTS.md). 1639 met, 53 partial, 186 unassessed. [Журнал](sessions/20261223T125942Z.md). Заморожен API хоста. Локальная диагностика Rust и Qt не требует передачи данных. Выпуск остаётся заблокированным по RustSec. Удалённый PR и обязательность статусов не проверены.

[Колонка свойств](OWN_METADATA.md) и [рециклинг списка](VIEW_BUDGETS.md) приняты по META-142, META-242, VIEW-111, VIEW-202.


[Свойства → Изменить метаданные](OWN_METADATA.md) — 13 действий в GUI, проверка конфликтов и общий журнал. Повторно приняты META-064, 065, 067, 068, 070, 071, 072.

[Метаданные](OWN_METADATA.md) — 13 новых операций CLI с тегами, картой полей, рейтингами и комментариями. Повторно проверены META-064, 065, 067, 068, 070, 071, 072.

[Межтомное перемещение](MOVE.md) — уведомление «Требуется проверка» открывает запись сохранённого источника. Протокол OPS-041 дополнен, INT-081 остаётся partial.

[Создание TAR](ARCHIVE_OPERATIONS.md) — действие открытия каталога, контроль отказов, фокус отмены после закрытия меню. INT-081 остаётся partial.

[Уведомления распаковки](ARCHIVE_OPERATIONS.md) — f452717f. Переход к опубликованной папке и откат частичной операции. [Скользящее окно](CONFLICT_AND_PROGRESS.md). INT-081 и OPS-120 остаются partial.

[Восстановление](TRASH.md) — c8a85e62. Действие открытия фактического каталога, десять сценариев. [Фоновый прогресс](CONFLICT_AND_PROGRESS.md) — раздельные измерения. OPS-120 понижен до partial. 1575 met, 52 partial, 251 unassessed.

[Уведомления](CONFLICT_AND_PROGRESS.md) — 3c36c90d. Передача прогресса между службами, отзыв устаревших действий. INT-080/082/083 повторно проверены. INT-081 остаётся partial.

[Корзина Flatpak](PORTAL_AND_INSTALL.md) — 53159b38. Прерывание ожидания ответа, проверка занятого имени и двух состояний папки. Статусы без изменений.

[Системная корзина](TRASH.md) — 94233789, c809d54d. INT-005 принят для поддерживаемых обычных файлов. 1576 met, 51 partial, 251 unassessed. У портала нет токена локального Undo.

[Установленный Flatpak и локальная копия документа](PORTAL_AND_INSTALL.md) — 059a3fe3 и 0adb5fb8. INT-001 принят. 1575 met, 51 partial, 252 unassessed. Стенд использует тестовую упаковку, реальные Documents и моделируемый FileChooser.

[Создание ссылок](PASTE.md) — 1c795d18. Тип сохраняется в ходе операции и в отчёте. SEL-907 перепроверен, 1574 met, 52 partial, 252 unassessed.

[Буфер FileTransfer и свойства Documents](PORTAL_AND_INSTALL.md) — ee3f649b. 1574 met, 52 partial, 252 unassessed. INT-192 принят. Проверен Weston, установленный Flatpak не проверен.

[Перетаскивание через FileTransfer](PORTAL_AND_INSTALL.md) — cdf5563a, 01c06613, 93523a97. 1573 met, 53 partial, 252 unassessed.

[Внешнее открытие](PORTAL_AND_INSTALL.md) — 0ea15a6b и cab6889e. Повторная приёмка INT-004. Статусы без изменений.

[Портал и установка](PORTAL_AND_INSTALL.md) — d92ff27b. 1571 met, 55 partial, 252 unassessed.

[Приватная диагностика](PRIVATE_REPORTS.md) — fff2cee9 и f7c4ec5d. 1568 met, 53 partial, 257 unassessed.
[Клавиатура](KEYBOARD_VIEW_ACCEPTANCE.md) — 6f6266a6. 1565 met, 46 partial, 267 unassessed. Девять исторических статусов перепроверены.

[Команды и буфер](INTERACTION_ROUTES.md) — a7d9347c. 1564 met, 46 partial, 268 unassessed.

[Сворачивание групп](METADATA_GROUPS.md) — VIEW-093, eafb56ee. 1561 met, 39 partial, 278 unassessed.

[Группировка по метаданным](METADATA_GROUPS.md) — тег и MIME, c9caada0. 1560 met, 39 partial, 279 unassessed.

[Плоский список](BRANCH_VIEW.md) — локальные пути, глубина и переход. 340b6f0e. 1559 met, 39 partial, 280 unassessed.

[Вставка](COPY_DECISIONS.md) — сравнение доступно для фиксированного назначения копии и ссылки. 9531a8bf. 1558 met, 39 partial, 281 unassessed.

[Решения по конфликтам](COPY_DECISIONS.md), 6fe3e924. 1558 met, 39 partial, 281 unassessed.

[Явные жёсткие ссылки](EXPLICIT_HARDLINKS.md), d99a0118. 1558 met, 39 partial, 281 unassessed.

[Защита объектов](PROTECTED_MUTATIONS.md), 0bc307e1. 1557 met, 40 partial, 281 unassessed.

[Отказы записи](WRITE_FAILURES.md), fe7edce1. Два новых partial по источнику ошибок и контексту. 1557 met, 39 partial, 282 unassessed.

[Инкрементальный поиск](sessions/20261222T211234Z.md) — 1557 met, 37 partial, 284 unassessed. [Маркеры и смена каталогов](INCREMENTAL_SCOPE.md).

[Область поиска](sessions/20261222T205737Z.md) — 1557 met, 37 partial, 284 unassessed. [Автоматическое возобновление](SEARCH_SCOPE.md).

[Корзина и пробы тома](sessions/20261222T204626Z.md) — 1556 met, 38 partial, 284 unassessed. [Поведение при подменах](TRASH_DESCRIPTOR.md).

[Отмена пяти операций](sessions/20261222T202235Z.md) — 1556 met, 36 partial, 286 unassessed. [114 сочетаний режима и границы](CANCELLATION_MATRIX.md).

[Фоновая работа и отмена](sessions/20261222T200717Z.md) — 1553 met, 39 partial, 286 unassessed. Ошибки производителей каталогов передаются потребителю. [Условия и сценарии](RUNTIME_CANCELLATION.md).

[Пакетные теги](sessions/20261222T195615Z.md) — 1550 met, 32 partial, 296 unassessed. SRC-067 частично реализован в CLI для выбранного дерева. [Команды и границы](TAG_RENAME.md).

[Теги папки](sessions/20261222T193123Z.md) — SRC-101 met. 1550 met, 31 partial, 297 unassessed. Локальная панель по переносимым меткам текущей папки.

[Боковая панель](sessions/20261222T190958Z.md) — SRC-101 частично. 1549 met, 32 partial, 297 unassessed. Повторно проверен вывод --places --json.

[Групповой перенос](sessions/20261222T184431Z.md) — 1549 met, 31 partial, 298 unassessed. На одном томе доступны общая отмена и повтор. INT-081 остаётся частичным.

[Проход 22 декабря](sessions/20261222T181329Z.md) — 1549 met, 31 partial, 298 unassessed. Добавлены действия для переименования и перемещения, проверка квитанций и ожидание контрольной точки перед сном. Границы приведены в [FOLDER_SESSION](FOLDER_SESSION.md).

Сверяй эту записку с `python3 -B scripts/agent_work.py status`, Git и последней записью в [sessions](sessions/). Текущие числа определяет [реестр](requirements.json). Матрицы в [audits/criteria](audits/criteria/) объясняют решения по отдельным требованиям.

## 22 декабря 2026 · Продолжение после DSH

[ShowItems](sessions/20261221T225711Z.md) — 1549 met, 31 partial, 298 unassessed. Удалённые объекты выделяются в каталоге родителя. Вручную просмотрены состояния FTP в обычном и узком окне. Повторно проверены пять ранее выпущенных DSH протоколов. Исторические записи ниже отражают промежуточные проверки и не заменяют реестр.

## Текущее состояние, 22 декабря 2026 (INT-100 audit correction)

[INT-100](sessions/20261221T225711Z.md) — 1547 met, 33 partial, 298 unassessed. `script:suspend` now passes with a longer deterministic fixture, but audit-thumb-19 requires pause of all background work and a real checkpoint barrier before physical sleep; protocol removed and status returned to partial.

## Текущее состояние, 22 декабря 2026 (API-041 audit correction)

[API-041](sessions/20261221T225711Z.md) — 1547 met, 33 partial, 298 unassessed. archive:// ShowItems и resolved desktopRows реализованы, manager_fixture проверяет selected; audit-thumb-18 fail из-за неподдержанных remote schemes (sftp) и отсутствия visual highlight frame. Протокол снят, статус partial.

## Текущее состояние, 22 декабря 2026 (META-073 follow-up)

[META-073](sessions/20261221T225711Z.md) — 1547 met, 33 partial, 298 unassessed. own::metadata теперь возвращает max(SQLite, portable user.hics.opened) и все метатесты проходят; общий 60s timestamp всё ещё отсутствует, поэтому статус partial и протокол не выдавался. Закоммичен ac2ca338.

## Текущее состояние, 22 декабря 2026 (META-073 third audit correction)

[META-073](sessions/20261221T225711Z.md) — 1547 met, 33 partial, 298 unassessed. Реализованы portable xattr merge, post-write identity, cache fallback и unsupported/malformed handling, но audit-thumb-16 указывает: 60s timestamp только локальный SQLite и теряется при смене кэша/профиля; own::metadata не считает xattr authority. Протокол снят, статус partial.

## Текущее состояние, 22 декабря 2026 (META-073 second audit correction)

[META-073](sessions/20261221T225711Z.md) — 1547 met, 33 partial, 298 unassessed. xattr authority и post-write identity добавлены, но audit-thumb-15 снова fail из-за no-birth/ctime_nsec=0, unsupported errno, malformed UTF-8 и SHA binding; протокол снят, статус partial.

## Текущее состояние, 22 декабря 2026 (THM-029/META-073 audit corrections)

[Аудит](sessions/20261221T225711Z.md) — 1547 met, 33 partial, 298 unassessed. THM-029 и META-073 возвращены в partial: aux batch signal не является реальным per-item путём; portable opened xattr write-only и ctime-fallback. Приняты THM-016/024/071/073.

## Текущее состояние, 22 декабря 2026 (THM-029 audit correction)

[THM-029](sessions/20261221T225711Z.md) — 1547 met, 33 partial, 298 unassessed. Auxiliary signal batch не является реальным per-item PreviewModel путём; `audit-thumb-13` fail, протокол снят, статус partial. THM-016/024/071/073 остаются приняты.

## Текущее состояние, 22 декабря 2026 (THM-016)

[L2 text/SVG](sessions/20261221T225711Z.md) — 1547 met, 32 partial, 299 unassessed. REQ-THM-016 принят на 32d3ac96: percent-decoded canonical скриншоты, safe text/SVG helper thumbnails, реальный WebP VP8L в L2 и TMS PNG; `audit-thumb-11` PASS; acceptance `/var/tmp/dpfm/accept-thm016-024d`; REQ-THM-024 re-confirmed.

## Текущее состояние, 22 декабря 2026 (THM-073)

[Медиа-превью](sessions/20261221T225711Z.md) — 1546 met, 33 partial, 299 unassessed. REQ-THM-073 принят на 47175303: MediaPlayer для видео/аудио, VideoOutput только для видео, helper/4GiB RSS; `qa/thumbnail-media` 32 PASS и visual QUICKVIEW/VIEWS PASS; `audit-thumb-09` pass; acceptance `/var/tmp/dpfm/accept-thm073-d`.

## Текущее состояние, 22 декабря 2026 (THM-024)

[L2-кодеки](sessions/20261221T225711Z.md) — 1545 met, 34 partial, 299 unassessed. REQ-THM-024 принят на 1bb4fd9f: `thumbs.l2_codec` webp/avif, default webp; `audit-thumb-07` per-ID pass; acceptance `/var/tmp/dpfm/accept-thm016-024`. REQ-THM-016 возвращён в partial: percent-encoded screenshot names и недостижимые text/SVG ветки выявлены аудитом; протокол снят.

## Текущее состояние, 22 декабря 2026 (THM-071)

[Кэшированный первый кадр](sessions/20261221T225711Z.md) — 1544 met, 33 partial, 301 unassessed. REQ-THM-071 принят на 7aaa238d: QuickView публикует cached TMS/L2 до полного превью; измерение первого открытия max 46.659 ms; self-test 11 PASS; acceptance `/var/tmp/dpfm/accept-thm071-d`. Ограничение: offscreen/software, без GPU/Wayland.

## Текущее состояние, 21 декабря 2026

[Общий провайдер текстур](sessions/20261221T223115Z.md) — 1543 met, 33 partial, 302 unassessed. Для растров приняты REQ-THM-068, REQ-ENG-085 и REQ-UI-053. [Путь данных и срок жизни](PREVIEW_TEXTURES.md).

[Миниатюры сетки](sessions/20261221T215905Z.md) — 1540 met, 33 partial, 305 unassessed. THM-095 и THM-096 приняты. Сетка использует уже готовые записи кэша. Память после прогрева и состав корпуса проверены отдельно от бюджета времени кадра. [Методика](GRID_THUMBNAILS.md).

[Лимит быстрого просмотра](sessions/20261221T213701Z.md) — 1538 met, 34 partial, 306 unassessed. REQ-THM-074 принят, REQ-THM-073 и REQ-THM-096 частичны. См. [порог и проверку миниатюры](PREVIEW_LIMITS.md).

[Память и распознавание MIME](sessions/20261221T210314Z.md) — 1537 met, 32 partial, 309 unassessed. Для финальной пары сборок медиана экономии 35 680 КиБ на 100 000 файлов. Достигнутый прирост к пустому окну 167.8 МиБ. Из 823 файлов shared-mime-info совпали 745. Оставшиеся расхождения требуют разбора.

[Проекция и измерения](sessions/20261221T203108Z.md) — 1537 met, 28 partial, 313 unassessed. Десять ID проверены на доступном стенде. Сборка release, Qt offscreen. Обработка повторяющихся строк метаданных теперь ограничена одним образцом на поле в пакете. Замеры экрана не сертифицируют эталон Hyprland.

[Диагностика VFS](sessions/20261221T201533Z.md) — 1535 met, 21 partial, 322 unassessed. Все 17 вариантов имеют ключи подсказок. Десять уточнений для системных ошибок в общей диагностике. Специализированные сообщения остаются отдельными.

[История операций и CLI](sessions/20261221T200001Z.md) — 1532 met, 23 partial, 323 unassessed. Доступны команды hics-fm и hics-fm-cli. Сводка --journal --json читает текущий сегмент, --open и --select передают локальные адреса владельцу org.hics.Files.

[Листинг и перемещение каталогов](sessions/20261221T192314Z.md) — 1530 met, 19 partial, 329 unassessed. Первый батч ограничен отдельно от общего срока, адрес строки может задаваться бэкендом. Проверка предков цели применяется к перемещению и плану копирования.

[Границы VFS](sessions/20261221T190513Z.md) — 1527 met, 16 partial, 335 unassessed. Типизированные возможности, адреса Uri, открытие дочерних имён относительно закреплённого каталога. Предварительная диагностика флагов охватывает часть операций.

[Свойства и контрольная сумма](sessions/20261221T184534Z.md) — 1524 met, 13 partial, 341 unassessed. CRC32C по запросу и признак общих блоков на Btrfs. Счётчик открытий локальный, без записи в xattr.

[Границы группового копирования](sessions/20261221T182800Z.md) — 1522 met, 12 partial, 344 unassessed. Для 5000 файлов 5080 синхронизаций журнала вместо 10001, [лог и таблица](benchmarks/f01/window.md). Контрольный запуск 57572 мс, бюджет 250 мс превышен. Статус OPS-082 подтверждён повторно.

[F-01 и регрессии](sessions/20261221T181715Z.md) — 1522 met, 12 partial, 344 unassessed. Два диагностических прогона 5000 × 4096 байт, 174757 и 218666 мс. [Таблица](benchmarks/f01/profile.md). На одном прогоне только журнал вызвал fsync 10001 раз. Бюджет интерфейса не выдержан.

[Локальные группы копирования](sessions/20261221T175141Z.md) — 1521 met, 12 partial, 345 unassessed. Автоматический выбор и пофайловый резерв проверены отдельно. F5 обработал 5000 файлов в 79 окнах за 108415 мс. Бюджет 250 мс не достигнут.

[Большие группы Undo](sessions/20261221T173036Z.md) — 1519 met, 14 partial, 345 unassessed. OPS-082 принят. Перезапуск движка, сохранение группы по частям, отмена каталогов без рекурсивного удаления и видимый отказ при подмене цели. Замер PERF-172 не прошёл.

[Профили окон и завершение операций](sessions/20261221T165016Z.md) — 1518 met, 9 partial, 351 unassessed. Два режима навигации и общий бюджет SIGTERM. Уведомления и пауза перед сном доступны для копирования, область применения пока ограничена.

[ZipCrypto и пробуждение](sessions/20261221T162357Z.md) — 1515 met, 7 partial, 356 unassessed. Чтение традиционного ZIP при распаковке, повторная проверка панелей и списка дисков по сигналу login1. Реальный сон и физическое отключение устройства не проверены.

[Архивы, индекс и состояние вкладок](sessions/20261221T152626Z.md) — 1513 met, 7 partial, 358 unassessed. Выбранные корни для фонового индекса, замеры кадров при холодном обходе, чтение CAB, распаковка без FUSE и независимые вкладки одного адреса.

[Восстановление поиска и большие архивы](sessions/20261221T145654Z.md) — 1508 met, 8 partial, 362 unassessed. Поиск восстанавливает pending после перезапуска, останавливается на EIO и ограничивает размер каталогов. Дисковые снимки дополнительных архивов до 64 ГиБ с учётом места и отношения размеров.

[Монтирование архивов](sessions/20261221T144001Z.md) — 1505 met, 8 partial, 365 unassessed. Явная команда CLI, приватная точка FUSE только для чтения, кэш 512 МиБ и восстановление после SIGKILL. [Границы поддержки](ARCHIVE_OPERATIONS.md).

[Форматы архивов](sessions/20261221T140731Z.md) — 1499 met, 8 partial, 371 unassessed. Чтение TAR.GZ/BZ2/XZ/ZST, 7z, опционального RAR через отдельный процесс, ограниченный снимок до 64 МиБ. [Границы поддержки](ARCHIVE_OPERATIONS.md).

[Распаковка и создание TAR](sessions/20261221T133532Z.md) — 1493 met, 8 partial, 377 unassessed. Фоновая очередь, отчёт, отмена и откат опубликованного результата через корзину. См. [ARCHIVE_OPERATIONS](ARCHIVE_OPERATIONS.md).

[Повреждённые ZIP и кодировки](sessions/20261221T130120Z.md) — 1487 met, 9 partial, 382 unassessed. Восстановление LFH, предупреждение и смена подписи без повторного открытия. Ограничения в [ARCHIVE_RECOVERY](ARCHIVE_RECOVERY.md).

[Вставка и запросы](sessions/20261221T123400Z.md) — 1484 met, 9 partial, 385 unassessed. Выбор по идентичности после вставки, перенос из результатов сохранённого запроса и грамматика фильтра.

[Назначение перетаскивания](sessions/20261221T112940Z.md) — 1481 met, 8 partial, 389 unassessed. Корзина, выбор между переносом и копированием, предложение загрузки ссылки и защита цели после изменения списка.

[Передача из архивов](sessions/20261221T111424Z.md) — 1477 met, 8 partial, 393 unassessed. Потоковая подготовка локальных URI, очистка и выбор приложения.

[Рамка Miller и поиск](sessions/20261221T105451Z.md) — 1473 met, 8 partial, 397 unassessed. Два сценария в script:drag-views.

[Группы и фильтры](sessions/20261221T102552Z.md) — 1471 met, 8 partial, 399 unassessed. Закреплённая полоса списка, сохранённый фильтр и рамка по видимым узлам дерева.

[Колонки и вкладки](sessions/20261221T100017Z.md) — 1468 met, 9 partial, 401 unassessed. Два перезапуска на изолированных профилях. Восстановлены состав дополнительных колонок, список адресов вкладок и активный индекс.

[Группировка](sessions/20261221T093645Z.md) — 1467 met, 3 partial, 408 unassessed. Группы упорядочены отдельным ключом. Заголовки и сворачивание пока отсутствуют.

[Отмена поиска и адреса серверов](sessions/20261221T092811Z.md) — 1464 met, 3 partial, 411 unassessed. Поправка к итогу 20261221T090456Z. Сравнение с 4fb07e9b даёт восемь новых met в первом журнале, SEC-143 и SEC-144 приняты ранее. Ещё два новых met в дополнении дают десять за проход.

[Активация и локальный индекс](sessions/20261221T090456Z.md) — a2558cf6. Реестр — 1462 met, 3 partial, 413 unassessed. Два интерфейса Show, передача токена приложению, просмотр объёма и очистка индекса.

[Виртуальные строки](sessions/20261221T083211Z.md) — 8d77a280. Реестр — 1454 met, 3 partial, 421 unassessed. Доступность списка и сетки опирается на проекцию, открытие первого каталога начинается после показа окна.

[Архивы в списке и фильтр](sessions/20261221T075117Z.md) — 132be314. Реестр — 1444 met, 3 partial, 431 unassessed. Enter открывает ZIP/TAR для чтения. Фильтр больших каталогов работает в фоне. 100k filter p95 9508 us, type-ahead p99 8580 us · 100k filter max 16697 us.

[Запись ZIP и TAR](sessions/20261221T073009Z.md) — a3767258. Приняты ARCV-033/038/043/047…051/172 и VFS-083. ARCV-052 частично по CLI, графическое создание ещё не доступно. Реестр — 1434 met, 3 partial, 441 unassessed.

[Места и недавние файлы](sessions/20261221T070354Z.md) — 8126a774. Приняты SRC-021…026, SRC-080/081, META-129 и VFS-088. Реестр — 1424 met, 2 partial, 452 unassessed. Данные реальной ФС сверяются отдельно от тестовой шины.

[Кэш каталогов и обход](sessions/20261221T063700Z.md) — 1b17591d. Приняты десять VFS и META. В реестре 1414 met, 2 partial, 462 unassessed. [Настройка и ограничения](DIRECTORY_CACHE.md).

[Тома и листинг](sessions/20261221T061549Z.md) — d4e65528. Приняты десять VFS и META. В реестре 1404 met, 2 partial, 472 unassessed. [Функции и ограничения](VOLUME_DISCOVERY.md).

[Инспектор выделения](sessions/20261221T055106Z.md) — 599ebbb1. Приняты десять THM, VIEW и META. В реестре 1394 met, 2 partial, 482 unassessed. [Новые функции и границы](INSPECTOR.md).

[Медиапросмотр](sessions/20261221T052742Z.md) — 57f44fc2. Принято десять THM. В реестре 1384 met, 2 partial, 492 unassessed. [Зависимости и границы](MEDIA_PREVIEW.md).

[Планировщик миниатюр](sessions/20261221T022433Z.md) — 3b8e94af. Принято десять THM. В реестре 1374 met, 2 partial, 502 unassessed. [Ограничения и тесты](THUMBNAIL_SCHEDULING.md).

[Миниатюры и просмотр](sessions/20261221T020615Z.md) — a5e1d3c4. Принято десять THM. В реестре 1364 met, 2 partial, 512 unassessed. [Декодирование и тесты](PREVIEW_RASTER.md).

[Профили клавиш](sessions/20261221T014201Z.md) — 9e87cb2d. Принято десять KBD. В реестре 1354 met, 2 partial, 522 unassessed. [Область действия](KEYBOARD_PROFILES.md).

[Выдача поиска](sessions/20261221T012412Z.md) — 0902dd78. Принято десять SEARCH. В реестре 1344 met, 2 partial, 532 unassessed. [Маршруты и проверки](SEARCH_RESULTS.md).

[Запуск приложений](sessions/20261221T010209Z.md) — 67fb8891. Принято десять функциональных требований SEC, INT и THM. В реестре 1334 met, 2 partial, 542 unassessed. [Маршруты и проверки](DESKTOP_LAUNCH.md).

[Вкладки и дерево](sessions/20261221T003834Z.md) — 182b1f9d. Принято десять функциональных требований NAV, VIEW, KBD, SEL и OPS. В реестре 1324 met, 2 partial, 552 unassessed. [Маршруты и проверки](TABS_AND_SPRING.md).

[Темы и доступность](sessions/20261221T002008Z.md) — c5555213. Принято десять функциональных требований INT, UI, A11Y. В реестре 1314 met, 2 partial, 562 unassessed. [Реализация и проверки](DISPLAY_POLICY.md).

[Перетаскивание файлов](sessions/20261220T235318Z.md) — 517f27a9. Принято десять функциональных требований SEL и NAV. В реестре 1304 met, 2 partial, 572 unassessed. [Маршруты и ограничения](FILE_DROP.md).

[Контекстное меню и вставка](sessions/20261220T232206Z.md) — bc7286b2. Принято десять функциональных требований SEL. В реестре 1294 met, 2 partial, 582 unassessed. [Маршруты и ограничения](CONTEXT_TRANSFERS.md).

[Указатель, выбор и превью](sessions/20261220T224727Z.md) — fccca7b8, c1fc191f. Принято десять функциональных требований SEL. В реестре 1284 met, 2 partial, 592 unassessed. [Маршруты и ограничения](POINTER_AND_HOVER.md).

[FileManager1](sessions/20261220T221432Z.md) — bad46ea2. Приняты 11 функциональных ID и генерация XML-контракта API-044. Реестр содержит 1274 met, 2 partial и 602 unassessed. [Область поддержки](FILE_MANAGER.md).

[Открыть с…](sessions/20261220T214639Z.md) — 11 функциональных требований, 61620d3e и 48860cef. В реестре 1262 met, 2 partial и 614 unassessed. [Поведение и ограничения](OPEN_WITH.md).

[Версии и выпуск](sessions/20261220T212955Z.md). Приняты десять требований на ea8c1fa6 и 5f83ccf6. В реестре 1251 met, 2 partial и 625 unassessed. Локальная приёмка механизмов не означает публикации релиза. [Процедура](../RELEASE_CHECKLIST.md).

[Расширения в свойствах](sessions/20261220T210052Z.md), код 62848712, 9c7e0a02 и c498c6c8. Принято 11, включая API-221. Реестр содержит 1241 met, 2 partial и 635 unassessed. [Контракт и ограничения](ACTIONS.md).

## 20 декабря 2026

[Декларативные действия](sessions/20261220T204354Z.md), код 108d2f18. 10 приняты, API-221 partial. 1230 met, 3 partial, 645 unassessed. [Контракт и примеры](ACTIONS.md).

[Диагностика после SWITCH](sessions/20261220T185516Z.md), ed7f3341. Workspace 1206 прошли за 30,4 с, 4 пропуска. Блокировка времени снята. REQ-API-021 остаётся partial.

[FilePicker GVfs FTP](sessions/20261220T184123Z.md), код 30df8041, тесты 273cdb8c. REQ-API-021 partial. SWITCH по времени workspace, 61,3 с при бюджете 60 с.

[FilePicker MTP](sessions/20261220T182802Z.md), код 3ffc0775. Выбор в QEMU и проверка байтов прошли. REQ-API-021 partial, 1220 met, 2 partial, 656 unassessed.

[FilePicker — GVfs SFTP и MTP](sessions/20261220T181501Z.md), код 42c179bb. 1205 тестов прошли за 33,0 с. REQ-API-021 partial, 1220 met, 2 partial, 656 unassessed.

[Сетевой FilePicker](sessions/20261220T175357Z.md), код bf81205a. На подключённых стендах SFTP, FTP, FTPS, SMB, S3 и DAV выбор проверен. Диагностика прошла, 1204 теста за 31,1 с. REQ-API-021 partial, 1220 met, 2 partial, 656 unassessed.

[FilePicker — вход в ZIP и выбор DAV](sessions/20261220T173112Z.md), код f7b2748b. REQ-API-021 partial. 1220 met, 2 partial, 656 unassessed. Единая проверка не уложилась в 60 с.

[FilePicker и ZIP](sessions/20261220T171825Z.md) — 07b0a9c4. REQ-API-021 partial, 1220 met, 2 partial, 656 unassessed. Локальный источник загрузки через DAV проверен.

[FilePicker](sessions/20261220T165909Z.md) — 45d646fd, приёмка ad1eb003. Реестр — 1220 met, 2 partial, 656 unassessed (65,0%). Далее — URI архивов и сети в диалоге, портал.

[REQ-API-012](sessions/20261220T160515Z.md) принято на 934de0cf, протокол 28a730e3. Реестр — 1218 met, 1 partial, 659 unassessed (64,9%). Следующий блок — FilePicker и интеграция с хостом. REQ-API-126 ожидает инвентаризации выпуска.

[Профиль Qt](sessions/20261220T155225Z.md), код 68227e7e. REQ-API-012 остаётся partial. Реестр — 1217 met, 2 partial, 659 unassessed. Дальше — сетевые профили и дочерние процессы.

[Изоляция поиска](sessions/20261220T154027Z.md), код 7c8d5c2d. REQ-API-012 частично реализовано. Реестр — 1217 met, 2 partial, 659 unassessed (64,8%). Далее — [профиль Qt](NEXT_WORK.md).

[Время жизни хэндлов](sessions/20261220T151746Z.md) принято на b6be89fc, протокол 89f0b2b9. Реестр — 1217 met, 1 partial, 660 unassessed (64,8%). [Интерфейс хоста](HANDLE_LIFETIMES.md). Следующий блок — REQ-API-012.

## Предыдущий срез (runtime)

[Передача runtime от хоста](sessions/20261220T145431Z.md) принята на fed66f44, протокол ae8d9faf. Реестр — 1216 met, 1 partial, 661 unassessed (64,7%). [Миграция Qt](HOST_RUNTIME.md).

## Предыдущий срез (потокобезопасность)

[Потокобезопасность библиотечных типов](sessions/20261220T143755Z.md) принята на 7870da4a, протокол 007c2239. Реестр — 1215 met, 1 partial, 662 unassessed (64,7%). [Миграция VFS](THREAD_SAFETY.md).

## Предыдущий срез (ошибки)

[Типизированные ошибки библиотек](sessions/20261220T141436Z.md) приняты на 64ec2b4e, протокол a46dfa2e. Реестр — 1214 met, 1 partial, 663 unassessed (64,6%). Для потребителей Rust есть [руководство](TYPED_ERRORS.md).

## Предыдущий срез (история выпусков)

После [проверки истории выпусков](sessions/20261220T140933Z.md) на 363333da — 1213 met, 1 partial, 664 unassessed (64,6%). До первого выпуска нужен сверенный инвентарь. Прежняя волна DSH deprecation-06 закрыта без интеграции.

## Предыдущий срез (sec-023)

Последний проверенный срез — `688c08d5094cd757607b466abaa9b4a7a7d0808b` (интеграция `sec-023`). Реестр: 1878 записей, 1213 `met`, 0 `partial`, 665 `unassessed` (64.6%). Журнал — [sessions/20261220T021640Z.md](sessions/20261220T021640Z.md).

- Принят `REQ-SEC-023`: создание/публикация используют `O_EXCL`/`RENAME_NOREPLACE`, trash-root через fd `mkdirat/openat`, search catalog `NOREPLACE`, known_hosts `create_new/append`; `qa/sec-023` 15 PASS; аудит pass (`audit-sec-023-08`, `688c08d`); verify `/var/tmp/dpfm/evidence-8su206_p`; acceptance `/var/tmp/dpfm/accept-sec023`.

Следующее безопасное действие — следующий связный блок; новый журнал через `agent_work.py start`.

## Текущее состояние, 21 декабря 2026

[Открыть с…](sessions/20261220T214639Z.md) — 11 функциональных требований, 61620d3e и 48860cef. В реестре 1262 met, 2 partial и 614 unassessed. [Поведение и ограничения](OPEN_WITH.md).

[Версии и выпуск](sessions/20261220T212955Z.md). Приняты десять требований на ea8c1fa6 и 5f83ccf6. В реестре 1251 met, 2 partial и 625 unassessed. Локальная приёмка механизмов не означает публикации релиза. [Процедура](../RELEASE_CHECKLIST.md).

[Расширения в свойствах](sessions/20261220T210052Z.md), код 62848712, 9c7e0a02 и c498c6c8. Принято 11, включая API-221. Реестр содержит 1241 met, 2 partial и 635 unassessed. [Контракт и ограничения](ACTIONS.md).

## 20 декабря 2026 (sec-084)

Последний проверенный срез — `216b0918dc7a285c9480b571317367e69234cf8b` (интеграция `sec-084`). Реестр: 1878 записей, 1212 `met`, 0 `partial`, 666 `unassessed` (64.6%). Журнал — [sessions/20261220T004027Z.md](sessions/20261220T004027Z.md).

- Принят `REQ-SEC-084`: app+CLI `--diagnose` с фиксированным allowlist, без секретов/путей вне HOME/содержимого файлов; `qa/sec-084` 20 PASS; аудит pass (`audit-sec-084-08`, `216b091`); verify `/var/tmp/dpfm/verify-sec084c.log`; acceptance `/var/tmp/dpfm/accept-sec084`.

Следующее безопасное действие — следующий связный блок; новый журнал через `agent_work.py start`.

## Текущее состояние, 19 декабря 2026 (sec-081)

Последний проверенный срез — `e46a8c5fe637aaac1649649c1755ad1cce9e9ef5` (интеграция `sec-081-01`). Реестр: 1878 записей, 1211 `met`, 0 `partial`, 667 `unassessed` (64.4%). Журнал — [sessions/20261219T201203Z.md](sessions/20261219T201203Z.md).

- Принят `REQ-SEC-081`: пароли не передаются через argv/env и не логируются; `qa/sec-081` 16 PASS; аудит pass (`audit-sec-081-01`, `e46a8c5`); verify `/var/tmp/dpfm/evidence-tk3bmoro`; acceptance `/var/tmp/dpfm/accept-sec081`.

Следующее безопасное действие — следующий связный блок или адресная работа; новый журнал через `agent_work.py start`.

## Текущее состояние, 19 декабря 2026 (sec-080)

Последний проверенный срез — `415213c3a018d1a6853f9c426d41461423c5711e` (интеграция `sec-080-02`). Реестр: 1878 записей, 1210 `met`, 0 `partial`, 668 `unassessed` (64.4%). Журнал — [sessions/20261219T194316Z.md](sessions/20261219T194316Z.md).

- Принят `REQ-SEC-080`: пароли/токены через libsecret Secret Service, конфиги без credentials, bookmark URI без userinfo/query/fragment; `qa/sec-080` 18 PASS; аудит pass (`audit-sec-080-02`, `415213c`); verify `/var/tmp/dpfm/evidence-hb4yf_b7`; acceptance `/var/tmp/dpfm/accept-sec080`.

Следующее безопасное действие — следующий связный блок или адресная работа; новый журнал через `agent_work.py start`.

## Текущее состояние, 19 декабря 2026 (sec-006)

Последний проверенный срез — `9b63e04bcd8f15aa2451a1e7d036ac1f49d2eaa6` (интеграция `sec-006-01`). Реестр: 1878 записей, 1209 `met`, 0 `partial`, 669 `unassessed` (64.4%). Журнал — [sessions/20261219T185144Z.md](sessions/20261219T185144Z.md).

- Принят `REQ-SEC-006`: файл передаётся как открытый fd через stdin, без path-аргументов и монтирований; `qa/sec-006` 16 PASS; аудит pass (`audit-sec-006-01`, `9b63e04`); verify `/var/tmp/dpfm/evidence-b836d0yo`; acceptance `/var/tmp/dpfm/accept-sec006`.

Следующее безопасное действие — следующий связный блок или адресная работа; новый журнал через `agent_work.py start`.

## Текущее состояние, 19 декабря 2026 (sec-004)

Последний проверенный срез — `274376267673b0fcb61405ced5374ca8b4f90359` (интеграция `sec-004-02`). Реестр: 1878 записей, 1208 `met`, 0 `partial`, 670 `unassessed` (64.3%). Журнал — [sessions/20261219T182217Z.md](sessions/20261219T182217Z.md).

- Принят `REQ-SEC-004`: Landlock ABI≥6 обязателен, no path grants, no_new_privs, restrict_self, fail-closed; `qa/sec-004` 21 PASS; аудит pass (`audit-sec-004-02`, `2743762`); verify `/var/tmp/dpfm/evidence-prafucvt`; acceptance `/var/tmp/dpfm/accept-sec004`.

Следующее безопасное действие — следующий связный блок или адресная работа; новый журнал через `agent_work.py start`.

## Текущее состояние, 19 декабря 2026 (sec-003)

Последний проверенный срез — `fd383807db344b453755efa3dbe427412804205b` (интеграция `sec-003-01`). Реестр: 1878 записей, 1207 `met`, 0 `partial`, 671 `unassessed` (64.2%). Журнал — [sessions/20261219T175950Z.md](sessions/20261219T175950Z.md).

- Принят `REQ-SEC-003`: seccomp default EPERM, allowlist без exec/fork/clone/network/mount/ptrace, TSYNC, fail-closed; `qa/sec-003` 18 PASS; аудит pass (`audit-sec-003-01`, `fd38380`); verify `/var/tmp/dpfm/evidence-26db6_fl`; acceptance `/var/tmp/dpfm/accept-sec003`.

Следующее безопасное действие — следующий связный блок или адресная работа; новый журнал через `agent_work.py start`.

## Текущее состояние, 19 декабря 2026 (sec-008)

Последний проверенный срез — `dc4c82243244a638dd2dca9fcfea71135b294366` (интеграция `sec-008-01`). Реестр: 1878 записей, 1206 `met`, 0 `partial`, 672 `unassessed` (64.2%). Журнал — [sessions/20261219T173459Z.md](sessions/20261219T173459Z.md).

- Принят `REQ-SEC-008`: по таймауту helper убивается SIGKILL, не SIGTERM; `qa/sec-008` 10 PASS; аудит pass (`audit-sec-008-01`, `dc4c822`); verify `/var/tmp/dpfm/evidence-zh86dcmy`; acceptance `/var/tmp/dpfm/accept-sec008`.

Следующее безопасное действие — следующий связный блок или адресная работа; новый журнал через `agent_work.py start`.

## Текущее состояние, 19 декабря 2026 (sec-009)

Последний проверенный срез — `5c5dd298eabaa66149f1c9ae93babd068c928190` (интеграция `sec-009-01`). Реестр: 1878 записей, 1205 `met`, 0 `partial`, 673 `unassessed` (64.2%). Журнал — [sessions/20261219T171231Z.md](sessions/20261219T171231Z.md).

- Принят `REQ-SEC-009`: падение/таймаут isolated helper не роняет приложение и даёт TMS fail-миниатюру; `qa/sec-009` 9 PASS; аудит pass (`audit-sec-009-01`, `5c5dd29`); verify `/var/tmp/dpfm/evidence-w_xf0qsl`; acceptance `/var/tmp/dpfm/accept-sec009`.

Следующее безопасное действие — следующий связный блок или адресная работа; новый журнал через `agent_work.py start`.

## Текущее состояние, 19 декабря 2026 (config-preserve)

Последний проверенный срез — `bd79ded8c6afcf7740e6b234a3b79f2d228669b9` (интеграция `config-preserve-09`). Реестр: 1878 записей, 1204 `met`, 0 `partial`, 674 `unassessed` (64.1%). Журнал — [sessions/20261219T154412Z.md](sessions/20261219T154412Z.md).

- Принят `REQ-ENG-163`: обычные rewrite и repair-путь сохраняют unknown keys, включая вложенные и rename presets; `qa/config-preserve` 24 PASS; аудит pass (`audit-config-preserve-09`, `bd79ded`); verify `/var/tmp/dpfm/evidence-5c0e0tos`; acceptance `/var/tmp/dpfm/accept-eng163`.

Следующее безопасное действие — следующий связный блок или адресная работа; новый журнал через `agent_work.py start`.

## Текущее состояние, 19 декабря 2026 (qml-registry)

Последний проверенный срез — `e5569b41584a4d92736a860f1ee646cdc6e7cd35` (интеграция `qml-registry-03`). Реестр: 1878 записей, 1203 `met`, 0 `partial`, 675 `unassessed` (64.1%). Журнал — [sessions/20261219T143931Z.md](sessions/20261219T143931Z.md).

- Принят `REQ-ENG-069`: 47 компонентов Hics.Files зарегистрированы в qmldir, все импортируют `Hics.Files 1.0`; `qa/qml-registry` 8 PASS; аудит pass (`audit-qml-registry-03`, `e5569b4`); verify `/var/tmp/dpfm/evidence-mqdkl2be`; acceptance `/var/tmp/dpfm/accept-eng069`.

Следующее безопасное действие — следующий связный блок или адресная работа; новый журнал через `agent_work.py start`.

## Текущее состояние, 19 декабря 2026 (thumbnail-fail)

Последний проверенный срез — `78a936c0cbf48d70196cecd35776d693801d6999` (интеграция `thumbnail-fail-01`). Реестр: 1878 записей, 1202 `met`, 0 `partial`, 676 `unassessed` (64.0%). Журнал — [sessions/20261219T125641Z.md](sessions/20261219T125641Z.md).

- Принят `REQ-THM-251`: fail-файлы при decode/unsupported/crash/timeout/zero-byte, уважаются при повторе, TTL/prune/foreign; `qa/thumbnail-fail` 12 PASS; аудит pass (`audit-thumbnail-fail-01`, `78a936c`); verify `/var/tmp/dpfm/evidence-433mjnwf`; acceptance `/var/tmp/dpfm/accept-thm251`.

Следующее безопасное действие — следующий связный блок или адресная работа; новый журнал через `agent_work.py start`.

## Текущее состояние, 19 декабря 2026 (thumbnail-isolation)

Последний проверенный срез — `134fe19496b496cf5f9813934d72fa51dff7f6a5` (интеграция `thumbnail-isolation-02`). Реестр: 1878 записей, 1201 `met`, 0 `partial`, 677 `unassessed` (63.9%). Журнал — [sessions/20261219T122611Z.md](sessions/20261219T122611Z.md).

- Принят `REQ-THM-152`: helper в отдельном процессе, timeout/SIGKILL, RLIMIT, crash/timeout -> fail record; `qa/thumbnail-isolation` 11 PASS; аудит pass (`audit-thumbnail-isolation-02`, `134fe19`); verify `/var/tmp/dpfm/evidence-mvbw_a_b`; acceptance `/var/tmp/dpfm/accept-thm152-2`.

Следующее безопасное действие — следующий связный блок или адресная работа; новый журнал через `agent_work.py start`.

## Текущее состояние, 19 декабря 2026 (thumbnail-cache)

Последний проверенный срез — `0245352c96593921066fd0f0f3b69bc3509f3c9a` (интеграция `thumbnail-final-02`). Реестр: 1878 записей, 1200 `met`, 0 `partial`, 678 `unassessed` (63.9%). Журнал — [sessions/20261219T115244Z.md](sessions/20261219T115244Z.md).

- Принят `REQ-THM-151`: TMS-кэш 0.8.0 (каталоги/PNG/Thumb-поля/fail-файлы), shared TMS независим от private admission, fail TTL/prune/scan errors, optional Size, 4MiB cap; `qa/cache-ui` 9 PASS; аудит pass (`audit-thumbnail-final-02`, `0245352`); verify `/var/tmp/dpfm/evidence-su3vvf8r`; acceptance `/var/tmp/dpfm/accept-thm151`.

Следующее безопасное действие — следующий связный блок или адресная работа; новый журнал через `agent_work.py start`.

## Текущее состояние, 19 декабря 2026 (naming)

Последний проверенный срез — `fcbd96dca2fa5fea84881e431e179f42ec1f3708` (интеграция `naming-04`). Реестр: 1878 записей, 1199 `met`, 0 `partial`, 679 `unassessed` (63.8%). Журнал — [sessions/20261219T111003Z.md](sessions/20261219T111003Z.md).

- Принят `REQ-ENG-044`: аббревиатуры в именах как слова; `mimetype`→`mime_type`; `qa/naming` 9 PASS с negative controls; аудит pass (`audit-naming-04`, `fcbd96d`); verify `/var/tmp/dpfm/evidence-plmmqovu`; acceptance `/var/tmp/dpfm/accept-eng044`.

Следующее безопасное действие — следующий связный блок или адресная работа; новый журнал через `agent_work.py start`.

## Текущее состояние, 19 декабря 2026 (packaging-guard)

Последний проверенный срез — `47724f0a6fa0c944ffead4900c992509a5700ba2` (интеграция `governance-14`). Реестр: 1878 записей, 1198 `met`, 0 `partial`, 680 `unassessed` (63.8%). Журнал — [sessions/20261219T093211Z.md](sessions/20261219T093211Z.md).

- Принят `REQ-ENG-012`: `packaging/` отсутствует; `qa/governance` проверяет отсутствие и статически запрещает будущие скрипты с изменениями вне `$DESTDIR`; negative controls; аудит pass (`audit-governance-14`, `47724f0`); verify `/var/tmp/dpfm/evidence-dip7lyh9`; acceptance `/var/tmp/dpfm/accept-eng012`.

Следующее безопасное действие — следующий связный блок или адресная работа; новый журнал через `agent_work.py start`.

## Текущее состояние, 19 декабря 2026 (governance-paths)

Последний проверенный срез — `483252d4f6c8dc155c9b74a24445fdd257239777` (интеграция `governance-13`). Реестр: 1878 записей, 1197 `met`, 0 `partial`, 681 `unassessed` (63.7%). Журнал — [sessions/20261219T090023Z.md](sessions/20261219T090023Z.md).

- Принят `REQ-ENG-034`: ядро не использует CWD-относительные пути; HOME/XDG/GLib-каталоги, CacheDir, trash, palette, SSH_AUTH_SOCK, smoke-output защищены; `qa/governance` 14 PASS; аудит pass (`audit-governance-13`, `483252d`); verify `/var/tmp/dpfm/evidence-w9ebpapc`; acceptance `/var/tmp/dpfm/accept-eng034`.
- Остаются unassessed: API-010 (static OnceLock runtime), API-014 (public string/Box errors), THM-151 (shared TMS admission, zero-byte TTL, fail-scan errors), SEL block (20 ID), и др.

Следующее безопасное действие — следующий связный блок или адресная работа; новый журнал через `agent_work.py start`.

## Текущее состояние, 19 декабря 2026 (governance)

Последний проверенный срез — `09c471e71ffc8385753fc70aeb97a1a72ee2c18d` (интеграция `governance-08`). Реестр: 1878 записей, 1196 `met`, 0 `partial`, 682 `unassessed` (63.7%). Журнал — [sessions/20261219T071154Z.md](sessions/20261219T071154Z.md).

- Принят `REQ-ENG-038`: production-ошибки English/ASCII, локализация по коду на границе представления; `qa/governance` 7 PASS с negative controls; аудит pass (`audit-governance-08`, `09c471e`); verify `/var/tmp/dpfm/evidence-4jhviz4j`; acceptance `/var/tmp/dpfm/accept-eng038`.
- Остались unassessed: `REQ-API-010` (static OnceLock<Handle> runtime), `REQ-API-014` (string errors/Box<dyn Error> в public API), `REQ-ENG-034` (relative HOME/XDG в search/trash/storage).

Следующее безопасное действие — следующий связный блок или адресные фиксы перенесённых; новый журнал через `agent_work.py start`.

## Текущее состояние, 19 декабря 2026 (visual-policy)

Последний проверенный срез — `4d782aa506f1b02b9443391a9f2b6eed1031a054` (интеграция `visual-policy-02`). Реестр: 1878 записей, 1195 `met`, 0 `partial`, 683 `unassessed` (63.7%). Журнал — [sessions/20261219T054245Z.md](sessions/20261219T054245Z.md).

- Принят `REQ-TEST-132`: `scripts/visual/policy.py` не использует cached history в `changes/targets/fingerprint/status/blockers`; unsigned review проверяет все кадры, signed — только реальные mismatches; `qa/visual-policy/acceptance.py` 8 PASS; аудит pass (`audit-visual-policy-02`, `4d782aa`); verify `/var/tmp/dpfm/evidence-umgwp0iz`; acceptance `/var/tmp/dpfm/accept-test-132`.
- Блок selection/menu/hover отвергнут на pre-audit (отсутствуют hover-кнопки, tree/columns band, places/trash drop, cut flag, ActionId/disabled explanation, hover preview, case-only rename) — 20 ID остались unassessed.

Следующее безопасное действие — следующий крупный связный блок `unassessed` или адресная работа по перенесённым; начать новый журнал через `agent_work.py start`.

## Текущее состояние, 19 декабря 2026 (security-027)

Последний проверенный срез — `59baf25112c993424ca490e1fe5e6939301ad5f8` (интеграция `security-03`). Реестр: 1878 записей, 1194 `met`, 0 `partial`, 684 `unassessed` (63.7%). Журнал — [sessions/20261219T045449Z.md](sessions/20261219T045449Z.md).

- Принят `REQ-SEC-027`: symlinks не разыменовываются при изменяющих операциях без явного флага; 25 mutation guards, 23 symlink-регрессии, `qa/security/acceptance.py` 4 PASS; аудит pass (`audit-security-03`, `59baf25`); verify `/var/tmp/dpfm/evidence-vmjlwv9r`; acceptance `/var/tmp/dpfm/accept-sec-027`.
- Остальные 11 ID security/VFS блока остались `unassessed` с конкретными причинами (абсолютные пути/canonicalize/trash race/move ancestry/posix_spawn/Terminal=true/сеть без runtime-доказательства/0700 журнала/нет caps-типа/пути в API/нет i18n VfsError).

Следующее безопасное действие — следующий крупный связный блок `unassessed` или адресная работа по перенесённым; начать новый журнал через `agent_work.py start`.

## Текущее состояние, 19 декабря 2026 (invariants)

Последний проверенный срез — `e52cf7dd336d599c42d2808cf77f831a25ef899a` (интеграция `invariants-04`). Реестр: 1878 записей, 1193 `met`, 0 `partial`, 685 `unassessed` (63.5%). Журнал — [sessions/20261219T033817Z.md](sessions/20261219T033817Z.md).

- Приняты 11 ID: `REQ-UI-050`, `REQ-VIEW-201`, `REQ-THM-042`, `REQ-THM-045`, `REQ-SRC-020`, `REQ-TEST-004`, `REQ-TEST-005`, `REQ-TEST-076`, `REQ-TEST-081`, `REQ-TEST-130`, `REQ-A11Y-001`; матрицы/протоколы созданы; qa/invariants 20 PASS, qa/keyboard 99 PASS; независимый аудит pass; team verify `/var/tmp/dpfm/evidence-xx10dcg3`; acceptance `/var/tmp/dpfm/accept-inv-block2` (2 кадра просмотрены).
- Реализовано keyboard panning zoom-галереи с clamp/Escape и реальной smoke-пробой; motion-проверка переведена на числовые свойства без скриншотов анимации.
- Перенесены `unassessed`: `REQ-OPS-132`, `REQ-UX-003`, `REQ-UX-022`, `REQ-UX-026`, `REQ-UI-032`, `REQ-VIEW-113`, `REQ-NAV-108`, `REQ-TEST-083`, `REQ-TEST-132` (причины в `NEXT_WORK.md`). Внешние остатки: UI-050 100us, THM-042 visual, THM-045 AppImage, TEST-004/081 structural, live UDisks2/AT-SPI.

Следующее безопасное действие — добить перенесённые 9 узкими блоками или выбрать следующий крупный связный блок `unassessed`; начать новый журнал через `agent_work.py start`.

## Текущее состояние, 19 декабря 2026 (kbd-a11y)

Последний проверенный срез — `7d498da50b5438552631611531471f6c6c200dd5` (интеграция `kbd-a11y-05`; волны 01–05). Реестр: 1878 записей, 1183 `met`, 0 `partial`, 695 `unassessed` (63.0%). Журнал — [sessions/20261218T225052Z.md](sessions/20261218T225052Z.md).

- Закрыт блок клавиатуры/доступности/строки состояния: `REQ-KBD-005/009/010/017/040/046/068/069/070`, `REQ-A11Y-015/017/030/032/035/036/037/038`, `REQ-UX-008/025`, `REQ-VIEW-114` — 20 `met`. Матрицы и протоколы в `audits/criteria/` и `acceptance/`; qa `qa/keyboard/acceptance.py` 97 PASS/0 FAIL; независимый аудит `audit-kbd-a11y-05` pass на `7d498da`; team verify `/var/tmp/dpfm/evidence-7jkw69b8`; acceptance `/var/tmp/dpfm/accept-kbd-block4` (4 кадра просмотрены).
- Lead-тулинг: `scripts/visual/hierarchy.py` понимает `Theme.scaled(...)`; `scripts/check-contrast.py` + `test-dialog-visual.py` проверяют 74 роли/75 пар (dark/light, terminal, aliases); `scripts/acceptance.py` подключил `script:keyboard/accessible-rows/command-palette`.
- Остаточные ограничения: физическая клавиатура/IME/DE-раскладки, AT-SPI/Orca, high-contrast рендер, переносимость Hyprland; F10 семантика и неиспользуемая core-таблица PasteAs; перенесённые 6 `unassessed`: `REQ-KBD-093`, `REQ-KBD-094`, `REQ-A11Y-001`, `REQ-A11Y-029`, `REQ-A11Y-033`, `REQ-A11Y-034`.

Следующее безопасное действие — выбрать следующий крупный связный блок `unassessed` по `NEXT_WORK.md` или добить перенесённые шесть как отдельный узкий блок; начать новый журнал через `agent_work.py start`.

## Текущее состояние, 19 декабря 2026

Последний проверенный срез — `236aa0f8a2ac88bb457a8e5aa01c92a3735f22d8` (волна `stream-wayland-04`). Реестр: 1878 записей, 1163 `met`, 0 `partial`, 715 `unassessed` (61.9%). Блок из 9 partial закрыт; журнал — [sessions/20261218T114245Z.md](sessions/20261218T114245Z.md).

- `REQ-OPS-020` `met`: верхнеуровневый архивный поток ≤1 MiB без snapshot-decode, declared/verified evidence, staged-only публикация, Begin `archive_declared`/Commit `archive_verified`, legacy journal, typed `Unsupported` для вложенных/не-local направлений; 30 rust probes, протокол `docs/implementation/acceptance/REQ-OPS-020.json`. Остаточная граница: только top-level archive→local; ESTALE→`Uncertain`.
- `REQ-UX-023` `met`: все редактируемые поля на bounded async policy, plain-text без синхронного foreign read, `TextPasteMenu`/`TextPasteStatus`, octal `TextField`; `script:wayland` (X11/no-session refusal, labwc, Weston actual app, nested Hyprland Clipboard+PRIMARY, filename route), протокол `docs/implementation/acceptance/REQ-UX-023.json`. Остаточная граница: private Qt v2 runtime, stock Qt 6.9 явно unsupported, упаковка открыта; проверены labwc/Weston/Hyprland.
- Tooling: worktree/state на `$PROJECTS`, verify TMPDIR `/var/tmp/dpfm/tmp`, evidence под `/var/tmp/dpfm`; hook linked worktree fix; `copy.batch` учитывается отдельно; search view-state reset; pointer harness stubs; `script:wayland` в acceptance_contract/probes. Уроки — `ENGINEERING_LESSONS.md`.
- Проверки: strict Clippy, workspace 1173 passed/4 baseline skips, team verify `/var/tmp/dpfm/evidence-6n1rvcl8`, acceptance `/var/tmp/dpfm/accept-ops020-ux023-2` (PASS, 11 кадров просмотрены), audit `audit-stream-wayland-04` pass на `236aa0f`.

Следующее безопасное действие — выбрать крупный связный блок `unassessed` (25–35 требований) по `NEXT_WORK.md`, начать новый журнал через `scripts/agent_work.py start` и вести через HICS Team с acceptance для каждого `met`. Не смешивать с уже закрытым блоком.

## Активный проход, 18 декабря 2026

Идёт следующий блок из 9 partial; журнал — [sessions/20261218T114245Z.md](sessions/20261218T114245Z.md). Предыдущие 20 требований `b4a811b` закрыты (15 свежих протоколов, 5 старых через решение пользователя). Закрыто `REQ-OPS-041`: backend/engine/UI purge, реальный GUI review→purge для файла, пустого каталога и каталога с hardlink-группой на btrfs → ext4/fuse2fs; попутно исправлены ENODATA/trivial ACL при копировании каталогов. Реестр: 1878 записей, 1156 `met`, 7 `partial`, 715 `unassessed` (61.6%). Закрыт `REQ-OPS-004`: реальный timing-стенд отмены (9 checkpoints, blocking pause, pre/post publication, source-change error), оба теста <1 c; acceptance-протокол создан. После изменения copy.rs прежние протоколы снова stale — нужен финальный batch-перепрогон.

Из 20 проверяемых: все 20 `met`; 15 свежих протоколов (`acceptance.py --verify` PASS), остальные 5 старых `met` прошли `agent_work --reviewed` по решению пользователя. Закрыты связанные `REQ-META-053`, `REQ-META-055`; `REQ-META-056` сохраняет `met` с новым тестом.

Закрыто в раунде 17: ACL pointer (реальный Qt pointer после прокрутки PropertiesDialog), KDE 6.32 raw tags, rootless ext4/fuse2fs с именованным safe-staging fallback, межпрограммные Gtk DnD/clipboard, сетевой strace на nav/properties/gallery/preferences/recovery/cold search, длинные 512-файловые pause/finalize/cancel. Единая приёмка для этих шести и ранее принятых 075/077/079/080/120/143 прошла: `scripts/acceptance.py --verify` — PASS, `agent_work.py check --base b31e3fc --reviewed` всех 20 — PASS, создано 12 протоколов `docs/implementation/acceptance/REQ-*.json`. Новые `script:` probes выполнены реально (interop/network/long-copy); кадры ACL/DEFAULT/OWNER/REPORT/MIME/VIEWS просмотрены и описаны в review.json.

Единая приёмка завершена: 15 протоколов, `agent_work check --reviewed` по 20 PASS. Причина прежнего 705 — английская проверка detail под русской локалью изолированного visual-запуска; capture с OWNER использует en, long_flow 45 s и `copyReportDetailScroll`. Закрыто в раунде 20: `REQ-META-060` по разрешённому пользователем нормативному исключению для O_PATH|O_NOFOLLOW (procfs с удержанием fd, без fallback, 6 регрессий; spec/architecture/matrix) и `REQ-OPS-133` по принятой нормативной интерпретации (96 ms; 380 ms навигации и ~11/с записаны). DnD-приёмник теперь resolve MIME off-GUI через `probeDropMime`; extensionless PNG drop даёт `image/png`. Матрицы, реестр и acceptance-протоколы для шести обновлены/создаются; отдельные коммиты и финальный batch остаются.


Идёт повторная приёмка 20 требований из `b4a811b`; журнал — [sessions/20261217T201825Z.md](sessions/20261217T201825Z.md). Проверенная реализация — рабочее дерево после `f80ad8e` (реальный root-owned SUID GUI-отчёт и принятые протоколы 077/079/120/143) поверх `aaa7238` (strace-приёмка 10k листинга), `907c613` (реальный V3 capability GUI и error states), `6464ce7` (ACL-редактор, ограничение MIME-таблиц) и `1c368b8` (MIME-цепочка). Реестр: 1878 записей, 1145 `met`, 18 `partial`, 715 `unassessed` (61.0%).

Из 20 проверяемых: 11 `met` (`REQ-API-011`, `REQ-META-003`, `021`, `057`, `059`, `075`, `077`, `079`, `080`, `120`, `REQ-OPS-143`), 9 `partial`. Закрыты связанные `REQ-META-053`, `REQ-META-055`; `REQ-META-056` сохраняет `met` с новым тестом.

ACL-редактор реализован и проверен: access/default, пользователи/группы, mask, effective, apply/cancel, повторное чтение, 50 реальных ACL, EPERM/EOPNOTSUPP. `REQ-META-019` оставлен `partial`: pointer-маршрут внутри вложенного модального PropertiesDialog не проверен, условие `BLOCKED` (не N/A). Новый компонентный visual gate `scripts/test-dialog-visual.py` прошёл все четыре варианта; продуктовые кадры проверены. Родительский PropertiesDialog скрывается на время модального ACL-диалога; диалог не растягивается на весь экран.

Проверки на этом срезе: `HICS_FM_SMOKE_DETECT_TYPE=1` (extensionless PNG, кнопка, тип/иконка), визуальные кадры 1100/640/qps с переносом кнопки, `scripts/test-mime-lazy.py`, capability, `check-test-suite.py --ci`/`cargo test --workspace`, strict Clippy, translations, `agent_work check --base b4a811b --reviewed`, pre-commit. Артефакты и ограничения — в журнале и аудите.

Новое правило AGENTS требует единый `scripts/acceptance.py` и probes для каждого PASS. Протоколы 077/079/120/143 созданы, кадры OWNER просмотрены. Осталось добавить probes к остальным PASS-условиям 20 ID и провести единый проход; затем `REQ-META-101` (только DnD), `REQ-META-019`, `REQ-OPS-133` и остальные partial. `REQ-META-019` ждёт product pointer или ручной приёмки. Не смешивать с незакоммиченными изменениями reviewer'а.

## 27 декабря · b23b79e3

Диагностика 16 partial, 185 этапов, Clippy, workspace 1702/4 пропуска, T0 294/0, 17 трассировок. Без выдачи протоколов. Миллион файлов ext4, software offscreen. Индекс MIME разделяет префиксы путей и совпадающие неизменяемые описания. Debug 1123,36 МиБ против 1198,64 ранее, 23,31 с. Отдельный запуск million-view с release-бинарником вместо debug дал 1079,47 МиБ и 18,48 с при бюджетах 900 МиБ и 8 с. VFS 245,21 мс, cp 136,24 мс. Превышены 120 мс и 1,5× cp. F5 normal 1489 мс при бюджете 250 мс, 87 синхронизаций журнала. Первый кадр 693,00 мс, интерактивность 752,93 мс. Превышены 400 мс, нужен эталонный стенд. Готовность нового окна 755,06 / 1113,95 мс для 0 / 10 000 файлов при бюджете 120 мс. Вкладки 18,74 / 29,80 мс.

## 27 декабря · 10620962 и 86fcbad1

Диагностика 16 partial, 185 этапов без выдачи протоколов. Workspace 1702 успешных, 4 пропуска, T0 294 успешных, строгий Clippy прошёл. Полный листинг миллиона файлов на ext4, 977 пакетов. RSS release 832,14 МиБ вместо 1079,47, debug 886,81 МиБ вместо 1123,36 при бюджете 900 МиБ. Время release 18,32 с, debug 24,57 с при лимите 8 с. Первый кадр 653,72 мс, интерактивность 716,46 мс. Превышены 400 мс, нужен эталонный стенд. Готовность нового окна 716,62 / 1077,67 мс для 0 / 10 000 файлов при бюджете 120 мс. Вкладки 18,74 / 30,41 мс. Для каждой попытки CI сохраняет отдельный JSON. Задание publication скачивает его вместе с JUnit исходной попытки, сверяет SHA-256, пересчитывает 13 бюджетов и отклоняет неуспешный вердикт. Локально 9 тестов, реальная публикация не подтверждена. Повторная проверка ENG-147/149 выявила 18 замечаний RustSec. Совместимое обновление на Rust 1.85 не подтверждено.

## 27 декабря · a68fcec6

По запросу пользователя приоритет переключён на функциональные unassessed. Приняты OPS-146, INT-043, SRC-902. Реестр 1813 met / 20 partial / 45 unassessed. Сценарии, ограничения и команды в [FILE_ACTIONS](FILE_ACTIONS.md).

### 0b52d1a7
REQ-OPS-145 и REQ-SRC-102 приняты, REQ-INT-123 частично. 1815 met / 21 partial / 42 unassessed. Сценарии и границы в FILE_ACTIONS.md.

### 7b009b6f
REQ-SRC-083 met, REQ-INT-191 partial. 1816 met / 22 partial / 40 unassessed. Сценарии и границы описаны в FILE_ACTIONS.md.

### 178106e3
REQ-API-022 и REQ-INT-191 приняты. 1818 met / 21 partial / 39 unassessed. Поставщик включается отдельно. Ограничения и процедура установки в FILE_ACTIONS.md.

После a990e80b + 2eb142db принят REQ-ARCV-017. Реестр 1819 met, 21 partial, 38 unassessed. Запись ZIP AES-256 AE-2 и извлечение AE-1/AE-2 описаны в FILE_ACTIONS.md.

9ac6b5df · REQ-API-121 принят. 1820 met, 21 partial, 37 unassessed. Пример таблицы и контракт 1.0.0 в examples/table-view.

857b3214 · REQ-OPS-941 принят. 1821 met, 21 partial, 36 unassessed. Автоочистка через корзину только по доказанной связи с журналом, см. FILE_ACTIONS.md.

e9577b14 · REQ-SEC-007 принят. 1822 met, 21 partial, 35 unassessed. Структура PNG проверяется до вывода и записи миниатюр.

После REQ-KBD-133 — 1823 met, 21 partial, 34 unassessed. Реестр команд и локальные назначения проверены на 837f1677.

После REQ-KBD-092 — 1824 met, 21 partial, 33 unassessed. Все 20 маршрутов §15 прошли на a3a15b8d.

После REQ-KBD-131 — 1824 met, 22 partial, 32 unassessed. У группировки есть прямые команды палитры, матрица §8.2 остаётся открытой.

### REQ-A11Y-042 · 3dcead57

1824 met / 23 partial / 31 unassessed. Qt и файловые эффекты проверены. Ручная приёмка Orca открыта.

### REQ-META-127 · 5dca5c8f

1824 met / 24 partial / 30 unassessed. Предупреждение NFS в отчёте копирования. Ограничения см. COPY.md.

1824 met / 27 partial / 27 unassessed. REQ-META-041, REQ-VFS-102 и REQ-VFS-105 — см. VOLUME_DISCOVERY.md, VFS_MIGRATION.md, GVFS_DBUS.md. Итоговый прогон не уложился в бюджет.

1824 met / 30 partial / 24 unassessed. Начаты REQ-UX-003, REQ-KBD-001 и REQ-VFS-107. Проверены отмена и повтор загрузки папки, ручное обновление, остановка очереди очистки, доступ к ошибке фильтра и веб-предложению, изолированное чтение точки монтирования. Границы — LISTING_CANCELLATION.md, KEYBOARD_ERROR_AND_WEB.md и MOUNT_PROBE_WORKER.md.
