# Открытые вопросы и условия закрытия

Список ведётся по наблюдениям. При закрытии укажи тест, версию и ссылку на проход. Не превращай старый симптом в утверждение о текущей сборке.

| Ключ | Наблюдение и граница доказательства | Следующее действие и критерий снятия |
|---|---|---|
| QA-REVIEW | После раунда 24 все 20 требований met; 15 свежих протоколов и 5 --reviewed; реестр 1154 met / 9 partial / 715 unassessed. META-060 закрыт пользовательским нормативным исключением для O_PATH|O_NOFOLLOW; OPS-133 принят по нормативу ≤100 ms с записанными 380 ms навигации и ~11/с. | Продолжать по NEXT_WORK.md; не переиспользовать META-060 исключение для обычных файлов или других требований. |
| QA-MODAL-MOUSE | Снято в раунде 17: Qt pointer event доставляется в модальный ACL Dialog после прокрутки PropertiesDialog; открытие редактора и клик по aclBit1-2 проверяют попадание/модальность; keyboard остаётся отдельным escape. | Повторить при смене QML-модальности; условие возврата — снова только keyboard/invoke вместо pointer. |
| ACL-NUMERIC-ADD | Новые именованные записи ACL добавляются по числовому UID/GID; существующие имена разрешаются через NSS, но полноценного выбора пользователя/группы по имени нет. | Если продукт требует name-picker, добавить его и тест разрешения/отсутствующего NSS; текущий редактор принимает валидный числовой ACL. |
| MIME-MAGIC-PDF | На host-пробе файл с сигнатурой `%PDF-1.7` без расширения получил `text/x-tex` при независимом `gio`/`xdg-mime` = application/pdf; это REQ-META-102 (magic order), не REQ-META-101. | Сверить веса/порядок literal-buckets magic с shared-mime-info; тест PDF/TeX; не менять REQ-META-101 на этом основании. |
| OPS133-NAV | Чистый 512-файловый перенос: 52 обновления, max gap 96 ms; при фоновой навигации 380 ms, timer 90 ms даёт ~11/с. | Для строгого 100 ms в навигации нужно убрать зависимость доставки от UI-потока; одновременно с «не чаще 10/с» требует пересмотра семантики. Не поднимать статус без измеренного решения. |
| META-101-DND | Снято в раунде 18: `FolderModel.probeDropMime` определяет extensionless MIME в blocking worker; реальный Gtk drop PNG дал `dropMime=image/png`; QML label показывает тип. | Повторить при изменении DropArea; условие возврата — eager magic/отсутствие dropMime. |
| META-060-KERNEL | Снято раундом 20 пользовательским нормативным исключением: O_PATH|O_NOFOLLOW симлинк использует доверенный /proc/self/fd с удержанием дескриптора; обычные файлы — flistxattr; fallback к исходному пути запрещён; 6 регрессий. | Пересмотреть при появлении fd-only API; не расширять исключение на обычные файлы. |
| ACL-READ-REASON | Недоступность чтения ACL (EOPNOTSUPP/EPERM) в свойствах показывается общим «редактор недоступен», тогда как ошибки применения различаются. | Пробросить типизированную причину в FileInspection/PropertiesModel и показать отдельный текст; условие снятия — реальные procfs и foreign-owner GUI-пробы. |
| GUI-EXIT | Ранее после сохранения кадра случались таймауты XDG Places, Columns и Escape. Причина не установлена. | При воспроизведении фиксировать последнюю стадию, состояние event loop и завершение потоков. Подтвердить первопричину и отрицательную пробу. Повторы без диагностики не закрывают вопрос. |
| OPS-130 | Проверка реестра на c82cebc предупреждает об устаревшем якоре в 07-file-operations.md. | Сверить историю ID и замену. Не менять номер или статус на основании одного сходного текста. |
| ARCHIVE-STREAM-SCOPE | `REQ-OPS-020` принят на 236aa0f: поток ограничен верхнеуровневым archive→local членом (1 MiB чанки, 16 GiB, ratio 1000, 256 KiB сжатого входа). Вложенные цепочки и archive-target/не-local направления типизированы `Unsupported`; изменение контейнера в потоке даёт Io/ESTALE и консервативный `Uncertain` в движке (без публикации/Commit), а не `Abort`. | Расширять только с отдельным контрактом и тестами; условие снятия — поддержка вложенных/иных назначений и типизированный source-change Abort с независимой пробой. |
| WAYLAND-RUNTIME | `REQ-UX-023` принят на 236aa0f с проверкой labwc, Weston и вложенного Hyprland (Clipboard+PRIMARY, реальный stock-Qt peer и фактическое приложение). Внешняя вставка на Wayland требует приватного Qt v2 runtime (`hics_wayland_clipboard_receive_v2`); stock Qt 6.9 возвращает явную ошибку unsupported, а упаковка/поставка runtime остаётся открытой. Универсальная совместимость с любым композитором не заявлена. | Собрать и поставлять валидированный runtime в пакете, повторить на дополнительных композиторах; условие снятия — реальный запуск с packaged runtime и подтверждение foreign receive без внешних переменных. |
| TOOLING-TEAM-STATE | Исполнители HICS Team создаются на `/home` (другой st_dev от `/var/tmp/dpfm/tmp`), evidence — под `/var/tmp/dpfm`, чтобы проверки путей и cross-fs тесты выполнялись без ручных маркеров `.Trash`. При collect во время живого аудита guard блокирует инструменты и не пишет `ended`; аудитора нужно дождаться до collect либо переспросить после. | Не обходить guard; новые волны запускать только через dispatcher. Условие снятия — встроить ожидание/повтор аудита в процесс без ручных сообщений. |
| QA-STANDS | На предыдущем стенде остались ветки нехватки места, отсутствующего btime и тома без корзины. | Для каждой ветки подтвердить реальное условие стенда и исполнение проверки. Не заполнять рабочую ФС, не создавать фикстуры в tmpfs. |


## kbd-a11y residual limits (19 декабря 2026)

- **Физическая клавиатура/IME/DE-раскладки** — source-инварианты и логические Qt keys проверены, реальная русская/немецкая раскладка и IME не запускались; условие снятия — физический стенд XKB/IME.
- **AT-SPI2/Orca** — используется Qt accessibility tree и статические проверки, не живой AT-SPI-демон; условие снятия — запуск Orca/AT-SPI в сессии.
- **High-contrast рендер** — режим и high-contrast focusRingColor проверены source/static и FOCUS; живой OS forced-colors не проверялся; условие снятия — реальный high-contrast профиль.
- **Hyprland portability** — qa исполняет `Hyprland --version` (0.57.2 ≥ 0.56.2), Wayland harness проходит; другие композиторы/версии не перебирались; условие снятия — матрица версий.
- **F10 semantic** — F10 привязан к Places, а не app menu §6; не блокирует REQ-KBD-040 (есть non-F alternative), но семантика расходится; условие снятия — пересмотр mappings.
- **Core PasteAs table** — неиспользуемая публичная таблица `keymap.rs` всё ещё содержит `Ctrl+Shift+V` для PasteAs, тогда как GUI использует pasteInto; не на dispatch-пути; условие снятия — синхронизация таблицы.


## invariants residual limits (19 декабря 2026)

- **UI-050 100 µs** — delegate I/O and synchronous object creation structurally excluded, but 100 µs not profiled; условие снятия — qmlprofiler/timing probe.
- **THM-042 visual office fixture** — MIME/type icon mapping and fallback verified by source and GALLERY probe; отдельного office-document кадра нет.
- **THM-045 AppImage fixture** — raster-only/seccomp boundary excludes execution; отдельного AppImage-теста нет.
- **TEST-004/081** — parallel harness/order and observable-state assertions verified structurally/sampled; randomized-order и полный per-scenario инвентарь не запускались.
- **Live UDisks2/AT-SPI/IME** — не перепроверялись в этой сессии; условие снятия — реальные сервисы/устройства и AT-SPI-демон.


## visual-policy residual limits (19 декабря 2026)

- **REQ-TEST-132** — visual-history cache исключён из policy-вердикта/targets/fingerprint; qa/visual-policy проверяет unsigned/signed cold-warm через policy.decide, но не полный history.py/product.py путь и не ошибки повреждённой previous history до policy; внешние CI build caches не сертифицированы.


### 26 декабря · условия повторной приёмки поиска и колонок

На 0fe11733 SEARCH при нагрузке выше числа CPU дважды достигал
тайм-аута этапа 15, ожидая новую ревизию после Escape. Проверять
background::paused и нагрузку хоста. Не отключать политику паузы.
При resolution в script:property-columns один раз получен
view-state shutdown deadline exceeded (generation 1) после успешной
проверки отображения. Причина не установлена. Повторный проход успешен.
При повторении записать время очереди сохранения, записи и синхронизации.
