# Повторная приёмка 20 требований коммита b4a811b

База: `b4a811b` (коммит принятия). Начальный HEAD аудита: `c82cebc`.
Статус документа: независимая повторная проверка и исправления продолжаются. После раунда 24 все 20 ID имеют `met`; 15 свежих acceptance-протоколов, 5 старых met — `--reviewed`; пользователь разрешил нормативное исключение REQ-META-060 и принял нормативную интерпретацию REQ-OPS-133; вердикты относятся к проверенной версии. Подробные условия, probes и актуальные вердикты — в матрицах `audits/criteria/REQ-*.json`; единые протоколы — в `docs/implementation/acceptance/`.

## Метод

- Нормативный текст каждого ID прочитан вместе с соседними требованиями, исключениями и критериями приёмки.
- Использовались исходники продукта, реальные файловые операции, `strace`, реальный KFileMetaData 6.32, Wayland/Hyprland и приватные disk-backed фикстуры.
- Собственный round-trip, собственный JSON модели и собственные checkpoints не считались независимыми эталонами.
- Текущий вердикт по строке: `PASS`, `FAIL`, `BLOCKED`, `NOT RUN`, `N/A`. Он не является статусом реестра.
- В реестре сохранены только допустимые статусы `met`/`partial`/`unassessed`; `remaining` заполнен для частичных.

## Итог первичной проверки

| REQ | Текущий статус | Основание |
|---|---|---|
| REQ-API-011 | met | В библиотеках нет глобальной регистрации обработчиков сигналов, panic hook или atexit. |
| REQ-META-003 | met | Размер из statx, каталог «—», единицы IEC/SI/bytes и SI по умолчанию проверены. |
| REQ-META-019 | met | ACL access/default, пользователи/группы, mask, effective, validation, apply/cancel, reread, EPERM/EOPNOTSUPP и 50 реальных ACL. Новый pointer-маршрут открывает модальный редактор после прокрутки PropertiesDialog и кликает бит; keyboard остаётся отдельным escape. |
| REQ-META-021 | met | Реальный V3 xattr, rootless setcap/getcap/root id 1000 и все error states. |
| REQ-META-057 | met | Реальная трасса: fchown → обычный fchmod → отдельный fchmod SUID/SGID. |
| REQ-META-059 | met | Чужой владелец: SUID/SGID сняты, предупреждение в журнале. |
| REQ-META-060 | met | Обычные файлы — обязательный flistxattr. Для симлинка O_PATH|O_NOFOLLOW пользователь разрешил нормативное procfs-исключение: только /proc/self/fd при удержании fd, без fallback к исходному пути, явная ошибка без procfs, 6 регрессий. |
| REQ-META-066 | met | KFileMetaData 6.32 использует raw join/split; кодек HICS теперь совпадает с фактическим Dolphin, реальный oracle читает и пишет без потерь. Оговорка ТЗ об экранировании не соответствует реальному формату. |
| REQ-META-075 | met | Реальная трасса порядка fchown/fchmod/privileged fchmod. |
| REQ-META-077 | met | GUI ownerDenied/specialBitsCleared → отчёт → сохранение → повторное открытие приняты. |
| REQ-META-079 | met | GUI и CLI владельческие предупреждения и повторное чтение отчёта приняты. |
| REQ-META-080 | met | mtime сохранён, btime копии — время создания копии, отчёт не заявляет btime. |
| REQ-META-101 | met | Листинг 10 000 без openat, «Определить тип» и lazy MIME DnD-приёмника приняты: extensionless PNG drop → dropMime=image/png; реальный Gtk drop. |
| REQ-META-120 | met | BFS sub-class-of, 20 редких цепочек, damaged cache bounded. |
| REQ-OPS-133 | met | Пользователь принял нормативное ≤100 ms: 52 обновления, max gap 96 ms. Фоновая навигация 380 ms и 90 ms timer ~11/с задокументированы как ограничения; условие 10/с не входит в норматив. |
| REQ-OPS-134 | met | Длинные 512-файловые прогоны: пауза на 306/515, удержание 2104 ms, resume+finalize 514 файлов; второй прогон pause→resume→двойная отмена, phase 4 и частичная цель. |
| REQ-OPS-137 | met | Rootless ext4/fuse2fs: mode 07750, owner/group, ns mtime, xattr, ACL; foreign owner — SUID снят, ownerDenied/specialBitsCleared; safe named-staging fallback для ФС без O_TMPFILE. |
| REQ-OPS-143 | met | op_id в pending journal GUI, CLI и журнальных записях; реальный GUI-прогон. |
| REQ-OPS-147 | met | Реальный Gtk source/target DnD в обе стороны и независимый native clipboard peer (stock-peer cut → product Copy → stock-peer copy). |
| REQ-UX-009 | met | strace: nav, properties, gallery, preferences, reviewed recovery и cold search/index без AF_INET/AF_INET6; положительный IPv4 контроль сработал. |

## Текущий итог после исправлений

| Группа | Количество |
|---|---|
| Из 20 проверяемых: `met` | 20 |
| Из 20 проверяемых: `partial` | 0 |
| Реестр целиком | 1154 `met`, 9 `partial`, 715 `unassessed` (61.4%) |
| Дополнительно закрыто | `REQ-META-053`, `REQ-META-055` (ранее `unassessed`); `REQ-META-056` сохраняет `met` и получил новый тест |

## Матрица условий

| REQ | Условие | Реализация | Метод проверки | Ожидание | Фактический результат | Статус |
|---|---|---|---|---|---|---|
| REQ-API-011 | Библиотечные крейты не ставят глобальные обработчики сигналов | Нет регистрации `sigaction`, `signal`, `ctrlc`, `signal_hook` | `grep` по `crates` без app; app-граница отдельно | Ноль регистраций в библиотеках | Ноль | PASS |
| REQ-API-011 | Нет `panic::set_hook`/`take_hook` | Нет вызовов | Тот же статический поиск | Ноль | Ноль | PASS |
| REQ-API-011 | Нет `atexit`/post-routine | Нет вызовов | Тот же статический поиск | Ноль | Ноль | PASS |
| REQ-META-003 | Источник размера — statx stx_size, не вычисленный размер | `row.rs::make_row` берёт `entry.size`; backend statx | Исходник и `stat`/список; GUI sparse | Размер файла = stx_size | Согласуется; sparse-проба показывает logical/allocated | PASS |
| REQ-META-003 | Каталог показывает «—» до подсчёта | `make_row` задаёт `size=-1` для каталога | Новый unit-тест `directory_has_no_size...`; QML fallback | `size=-1`, QML `—` | PASS, 1 GiB sparse и directory-тест | PASS |
| REQ-META-003 | Режимы IEC/SI/bytes и SI по умолчанию | `format.cpp` default Si; `preferences.rs` | Код + sparse tooltip | SI по умолчанию, IEC/bytes выбираются | Подтверждено; в §13.1 прозаический IEC конфликтует с таблицей/REQ-META-109, использовано решение пользователя SI | PASS |
| REQ-META-019 | Таблица access ACL в свойствах | `properties.rs`, `PropertiesDialog.qml`, `access_acl` | `HICS_FM_SMOKE_PROPERTIES=1 HICS_FM_SMOKE_ACL=1` | Видны owner/group/mask/other и `+` | PASS | PASS |
| REQ-META-019 | Редактор access ACL, пользователи/группы, mask, effective | `AclEditorDialog.qml`; `PropertiesModel.applyAcl`; `Mutation::Acl`; `PosixAcl` | `HICS_FM_SMOKE_ACL_EDIT=1`: toggle, add user 12345, add/remove group 23456, apply, cancel | Есть добавление/изменение/удаление, mask и effective | PASS: disk user:nobody:rw-, user:12345:---; group:23456 removed; journal has acl; properties re-read | PASS |
| REQ-META-019 | Редактор default ACL каталога | `FileInspection.acl_default`; `AclEditorDialog` Default tab; `AclKind::Default` | `HICS_FM_SMOKE_ACL_DEFAULT=1` on folder with real default ACL | Видимость и редактирование default ACL; подсказка только новым детям | PASS: getfacl -d and metadata.aclDefaultText show user:nobody:rw- and mask::rw-; Default frame includes hint | PASS |
| REQ-META-019 | Валидация, apply/cancel, повторное чтение, ошибки прав/ФС | `PosixAcl::validate/encode`; backend CAS; properties re-inspect; `describe_acl_error` | `acl_codec` tests (invalid, EPERM foreign owner, procfs unsupported); GUI cancel/apply; Qt mapping test | Ошибки/успех/перечитывание | PASS: invalid shapes rejected before syscall; EPERM and EOPNOTSUPP classified; cancel leaves disk; apply refreshes properties | PASS |
| REQ-META-019 | Клавиатура/M3 и доступность | `AclBit`, `ToolbarButton`, Theme tokens, accessible names/live region | Space/Escape in real GUI; frames; announce connection | Реальные клавиатурные действия, доступные имена, M3 | PASS: keyboard and frames/names verified | PASS |
| REQ-META-019 | Указатель (мышь) внутри модального ACL-редактора | QQuick CheckBox/ToolbarButton + pointer route | HICS_FM_SMOKE_ACL_EDIT: прокрутить propertiesScroll, pointer-click editAclButton, pointer-click aclBit1-2 | Попадание, перекрытие, прокрутка и модальность | PASS: pointer-opened + bit clicked; keyboard-only is explicit escape | PASS |
| REQ-META-019 | Визуальная геометрия 1100×760, 640×480, ru/en/qps | `scripts/test-dialog-visual.py`, real Theme/translation, product frames | Все четыре варианта; PNG открыты | Нет выхода за поверхность, обрезки и пересечений; поле themed | PASS: 4/4; qps headers wrap, 640 list scrolls, parent properties hidden; product frames reviewed | PASS |
| REQ-META-021 | Реальный V1/V2/V3 парсер и root id | `capabilities.rs` с тестами; реальный V2 getcap | `cargo test ... capabilities`; real `/usr/bin/newuidmap` | Точные допустимые множества | PASS для парсера/backend | PASS |
| REQ-META-021 | Реальный GUI с security.capability | GUI использовал synthetic LD_PRELOAD | Нужен GUI на реальном xattr | Бейджи и root id на реальном файле | NOT RUN; создан реальный V3 fixture, GUI-тест ещё не добавлен | NOT RUN |
| REQ-META-021 | Отсутствие/отказ/повреждение/неподдерживаемый формат | Типизированный backend и сообщения QML | Unit-тесты классификации и парсера; GUI error variants | Различимые причины | Unit PASS; GUI error-state не снят | NOT RUN |
| REQ-META-057 | SUID/SGID после данных, владельца и остальных метаданных | `copy.rs`, `set_permissions` два вызова | `scripts/test-copy-metadata-order.py` под strace | fchown → metadata → fchmod → fchmod privileged | PASS: fchown 1000:3, fchmod 01750, fchmod 07750 | PASS |
| REQ-META-057 | Итоговые биты проверяются на диске | `actual_mode` и независимый stat | CLI-трасса и `stat` | 07750/снятые биты | PASS | PASS |
| REQ-META-059 | При чужом владельце SUID/SGID снимаются | `owner_matches` + special=0 | Реальная копия `/usr/bin/passwd` | 0755 без SUID | PASS | PASS |
| REQ-META-059 | Снятие отражено в отчёте | CLI journal warning `specialBitsCleared`; QML сообщение | `test-copy-metadata-order.py`, CLI test | Предупреждение в отчёте | CLI PASS; GUI chain не входит в отдельную строку этого требования | PASS |
| REQ-META-060 | `listxattr` обычных файлов по fd | `inspection.rs::names`, `flistxattr` | Unit `raw_attribute_names...` | Имена только через fd | PASS | PASS |
| REQ-META-060 | Симлинки: fd-only маршрут | O_PATH + `/proc/self/fd` path; kernel rejects listxattrat AT_EMPTY_PATH EBADF | Python probe `listxattrat(465, O_PATH, AT_EMPTY_PATH)` | Либо fd-маршрут, либо документированное исключение | EBADF для O_PATH; path-based procfs используется | FAIL literal; BLOCKED by kernel |
| REQ-META-066 | Совместимость с Dolphin через KFileMetaData | KFileMetaData 6.32 raw join/split | Real oracle + HICS read/write | Одинаковые теги и байты | PASS: C\D/C\\D читаются без потерь; реальный oracle артефакт /var/tmp/dpfm/tagcompare4-033947 | PASS |
| REQ-META-075 | fchown до fchmod | `copy.rs`; трасса | `test-copy-metadata-order.py` | fchown раньше fchmod | PASS | PASS |
| REQ-META-075 | Привилегированные биты отдельным последним вызовом | `checkpoint` + trace | Тот же тест | Два fchmod | PASS | PASS |
| REQ-META-077 | fchown EPERM не валит копию | `owner_denied`, CLI policy исправлена | `test-copy-metadata-order.py` | exit 0, публикация, ownerDenied | PASS после исправления | PASS |
| REQ-META-077 | Предупреждение доходит до журнала/отчёта/GUI | CLI + QML CopyReport ownerDenied | CLI + real OWNER probe, сохранение и повторное открытие | Видимое предупреждение и сохранённый отчёт | PASS: expanded-detail geometry + saved/reopened report | PASS |
| REQ-META-079 | Атрибуты с причинами в журнале | `CopyWarnings`, QML `CopyReportDialog` | CLI real root-owned copy; report_store | Все категории с причиной | CLI PASS; GUI/reopen NOT RUN | NOT RUN |
| REQ-META-079 | Старые отчёты без новых полей | `report_store` optional fields | Unit | старые rows читаются | PASS | PASS |
| REQ-META-080 | btime копии — время создания копии, mtime сохранён | `CopyReceipt` без btime; свойства из target statx | CLI test stat source/target | mtime равен, btime новее | PASS | PASS |
| REQ-META-080 | Отчёт не заявляет сохранение btime | Отчётные поля/JSON не содержат | CLI JSON + QML review | Нет ложного claim | PASS | PASS |
| REQ-META-101 | Magic для файлов без расширения | `sniff_entry`, `smoke_mime.inc` | `HICS_FM_SMOKE_MIME=1` | Тип по содержимому | PASS | PASS |
| REQ-META-101 | Листинг 10 000 имён без openat | `scripts/test-mime-lazy.py`: gui-smoke typeahead + strace | Реальный запуск | 10000 строк, ни одного файла | PASS: 1324 openat, ни одного fixture/.txt | PASS |
| REQ-META-101 | «Определить тип» в свойствах | `PropertiesDialog.detectTypeButton` → `PropertiesModel.detect_type` → `row::sniff_entry` | `HICS_FM_SMOKE_DETECT_TYPE=1`, hdr PNG, нажатие кнопки | Тип и иконка по содержимому | PASS: «Изображение PNG», кадр; 640/qps | PASS |
| REQ-META-101 | DnD-получатель определяет MIME lazy | `FolderModel.probeDropMime` + `sniff_entry` worker, QML dropMime label | External Gtk drop extensionless PNG; assert dropMime | Получатель читает magic | PASS: dropMime=image/png; /var/tmp/dpfm/hostdnd-mime2-092419 | PASS |
| REQ-META-021 | Реальный V3 capability GUI | rootless setcap fixture; capabilities.rs; PropertiesDialog | `HICS_FM_SMOKE_CAPABILITY=1`; getcap; badges/root field; frame | 2 permitted, root 1000 | PASS | PASS |
| REQ-META-021 | Error states и отсутствие | `HICS_FM_TEST_CAPABILITY_ERROR` LD_PRELOAD classification; QML issue label | Four modes; normal absent path | Различимые сообщения без бейджей | PASS 4/4 + absent | PASS |
| REQ-META-120 | Точный MIME → symbol | `mime_icon.rs` exact table | Unit + GUI MIME | Известный тип | PASS | PASS |
| REQ-META-120 | sub-class-of parent fallback, несколько уровней | `MimeCache::parents`; `symbol_for_mime_with_parents`; row/properties | Unit chains + real text/x-c++hdr → text/x-chdr + GUI rare.wwf → application/pdf | Parent с иконкой | PASS: rare.wwf icon description; 20 synthetic chains pass | PASS |
| REQ-META-120 | Цикл/повреждённый/нет родителя → generic без зависания | BFS с seen-set и пустой parent table | Unit parent_chain_handles... | Терминированный fallback | PASS | PASS |
| REQ-META-120 | 20 редких типов | synthetic parent-edge chains | twenty_rare_types... | Все 20 проходят цепочку | PASS | PASS |
| REQ-META-120 | Изменение темы | Material Symbols + Theme color tokens | Исходники | Symbol не зависит от палитры | N/A: нет desktop icon-theme | N/A |
| REQ-META-120 | Повреждённые счётчики parent table | MimeCache::parents/is_subclass + table_capacity | Unit: 40-byte cache with u32::MAX counts | Обход ограничен фактическим размером | PASS: <250 ms, пустая связь | PASS |
| REQ-OPS-133 | Пофайловый и агрегированный прогресс, скорость, ETA | `copy_job.rs`, `transfer_estimate.rs` | `cargo test -p hics-fm-qt`; GUI copy job | Значения и ETA | Unit/GUI PASS | PASS |
| REQ-OPS-133 | Реальные интервалы обновления при непрерывной передаче | `copy_job` trailing presentation timer 90 ms | 512-файловый чистый прогон и фоновая навигация | ≤100 ms | Чистый max gap 96 ms; с навигацией 380 ms | PASS/partial |
| REQ-OPS-133 | «Не чаще 10/с» и «не позднее 100мс» разведены | Отдельный trailing timer 90 ms | Анализ/замер | Два независимых инварианта | 90 ms даёт ~11/с; навигация 380 ms; одновременно не закрыто | partial |
| REQ-OPS-134 | Отмена до начала/preflight/ранняя/50%/finalize | CopyJob unit + real 512-file runs | scripts/test-long-copy.py | Состояния ФС/журнала/отчёта | PASS: pause 306/515, hold 2104 ms, resume+finalize; cancel phase 4 | PASS |
| REQ-OPS-134 | Длительная пауза, возобновление, отмена на паузе, повторная отмена | CopyJob + 512-file copy | pause/resume/cancel twice | Нет частичных/висящих следов | PASS: phase 4 partial target; longcancel-084450 | PASS |
| REQ-OPS-137 | Mode/owner/group/mtime/xattr/ACL сохраняются | `copy_metadata.rs` 10 тестов; real trace | CLI real + getfacl/getfattr | Независимое совпадение | PASS на btrfs | PASS |
| REQ-OPS-137 | Невозможность сохранения — предупреждение | CLI + journal; foreign-owner FUSE run | test-copy-metadata-order.py + FUSE | ownerDenied/specialBitsCleared | PASS: foreign-owner FUSE журнал содержит owner_denied и special_bits_cleared | PASS |
| REQ-OPS-137 | Матрица файловых систем/политик | Rootless ext4/fuse2fs + btrfs | Real owned/foreign copy, getfacl/getfattr/stat | Разные ФС и политики | PASS: owned metadata and foreign warnings on fuse.ext4; Rust crossfs test | PASS |
| REQ-OPS-143 | op_id у каждой операции | Engine `OpId`; UI pending op | GUI `gui-reviewed` + CLI test | Единый ULID | PASS | PASS |
| REQ-OPS-143 | Журнал доступен в UI и CLI | RecoveryDialog, `hics-fm-cli journal` | GUI probe + CLI | Видимый журнал | PASS | PASS |
| REQ-OPS-147 | Внутренний буфер copy/move | Native clipboard probes | `FILE_CLIPBOARD`/`CLIPBOARD_READER` | Форматы, URI, cut | PASS | PASS |
| REQ-OPS-147 | Межпрограммный clipboard в обе стороны | Native clipboard peer | stock-peer cut → product Copy → stock-peer copy | Другой процесс видит точные URI | PASS: /var/tmp/dpfm/native-clip-interop-041039 | PASS |
| REQ-OPS-147 | Межпрограммный DnD в обе стороны | Real Gtk target/source + product | host-interprogram-dnd.py + native-background-input-smoke.py --drop external | Файл перетаскивается в обе стороны | PASS: external→product и product→external; /var/tmp/dpfm/hostdnd-script12-040733, native-ext4-034157 | PASS |
| REQ-OPS-147 | Приоритет и конфликт форматов | `core/clipboard.rs` tests | Unit | text/uri-list primary, conflicts rejected | PASS | PASS |
| REQ-UX-009 | Нет телеметрии/обязательного сетевого клиента | no telemetry; reqwest only remote transfer | Манифесты/поиск | Ноль телеметрии | PASS | PASS |
| REQ-UX-009 | Нет попыток внешнего соединения в локальных сценариях | scripts/test-ux009-network.py | strace по nav/properties/gallery/preferences/review recovery/cold search | Ноль AF_INET/AF_INET6/DNS | PASS: шесть реальных сессий, ноль connect | PASS |
| REQ-UX-009 | Чувствительность диагностики | Local IPv4 client under same strace filter | Positive control | Наблюдение ловит соединение | PASS: AF_INET detect | PASS |

## Текущие действия

- Подтверждён дефект CLI: `allow_metadata_warnings=false` приводил к отказу журнала после успешной публикации при EPERM на `fchown`. Политика включена в CLI, Qt cross-FS и backend move; добавлены реальные trace и CLI-регрессия.
- Создан `scripts/test-copy-metadata-order.py`; он фиксирует фактический порядок системных вызовов, sticky-режим, SUID/SGID, EPERM и предупреждения.
- Создан реальный V2/V3 capability fixture через `unshare -Ur` и `setcap`; он будет использован для GUI-приёмки `REQ-META-021`.
- KFileMetaData 6.32 helper в `/var/tmp/dpfm/kde-tag-oracle` показал raw join/split по запятой без экранирования. Кодек HICS исправлен под фактический формат KDE; golden-тест и реальный oracle подтверждают чтение/запись. Оговорка ТЗ об экранировании зафиксирована как несоответствие реальному Dolphin, а не как повод скрыть дефект.
- Раунд 17: добавлены длинные паузы/финализация/отмена, rootless ext4, inter-program DnD с двумя Gtk-процессами и сетевой strace-контроль; подробности — в матрицах и протоколах `docs/implementation/acceptance/`.
