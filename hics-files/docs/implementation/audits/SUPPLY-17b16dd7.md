# Проверка пяти требований 28 декабря 2026 года

База 17b16dd784915a30257ffe4b83ea21056bf6f4eb, проверяемые изменения ff21eaddb02063d2facefedf1e710145e9e8f689.
Локальная самопроверка. Реестр, зависимости и исключения не менялись.

## ENG-147 и ENG-149

[Сводка](../../qa/supply-20261228.json) хранит пары пакет-версия и бюллетень, источник, доступные диапазоны исправлений из audit и SHA256 входов.
Использованы cargo-deny 0.22.3 и cargo-audit 0.23.0. Локальный чистый checkout RustSec bc59f0e1a3b483937cc168f612e1fee83e0216ec от 24 декабря. SHA получен через Git отдельно, поле last-commit в offline audit пустое. Свежесть относительно сервера не проверена.

Из hics-files с подготовленным PATH, дисковым TMPDIR и DB, указывающим на этот checkout, сохранить коды каждой команды. Ожидаемые коды на данном снимке по порядку 1, 1, 1, 0.

```bash
cargo +1.99.0 deny --offline --locked --workspace --all-features --format json check advisories bans licenses sources > "$TMPDIR/deny.jsonl" 2>&1
CARGO_NET_OFFLINE=true cargo-audit audit --no-fetch --db "$DB" --json > "$TMPDIR/audit.json"
python3 -B scripts/supply_findings.py "$DB" "$TMPDIR/deny.jsonl" "$TMPDIR/audit.json" > "$TMPDIR/findings.json"
cargo +1.99.0 metadata --locked --offline --all-features --format-version 1 | python3 -B scripts/supply_licenses.py
```

Deny обнаружил 16 vulnerability и 2 unmaintained. В bans два unmatched-skip, ошибок в bans, licenses и sources нет.
Audit проверил 588 записей по 1691 бюллетеню. Все 18 результатов deny входят в 27 результатов audit (17 vulnerability, 8 unmaintained, 2 unsound).
Девять дополнительных пар требуют рассмотрения наравне с остальными. Причины расхождения по каждому пакету не установлены.
Отдельно сверить локальную копию suppaftp 6.3.0 с RUSTSEC-2026-0271. В vendor/suppaftp/HICS.md нет подтверждения переноса исправления. Это вопрос ревью вне счётчиков.
Повторить оба задания files-supply.yml на PR со свежей базой после исправлений. Любое принятие требует отдельного решения с датой и планом.

## UX-026

Проверены текст LICENSE по хешу, PKGBUILD и GPL-3.0-or-later у 16 членов workspace.
В metadata 587 непустых деклараций. Оставшаяся запись lock — cxxbridge-cmd 1.0.198 под cfg(any()), в локальном манифесте MIT OR Apache-2.0.
Проверено ограничение CDLA-Permissive-2.0 для webpki-root-certs 1.0.12, совпадение текста и ребро wasm32.
Google Sans Flex содержит OFL 1.1, Material Symbols — Apache 2.0.
Декларации системных пакетов проверены командой

```bash
LC_ALL=C pacman -Qi acl fuse3 glib2 icu libarchive libmtp libsecret libseccomp qt6-base qt6-declarative qt6-wayland qt6-multimedia sqlite wayland
```

Для вывода по дистрибутиву ещё требуется сопоставить реально поставляемые компоненты, плагины, выбранные варианты лицензий и уведомления, включая LicenseRef и составные декларации.

## ENG-152 и PLAN-003

Локально выполнены 7, 12 и 8 тестов соответственно. Проверены синтаксис четырёх YAML и сохранение преобразования ci_reports. Фикстуры проверяют команды, отказы и структуру данных. Фактических замеров на PR нет.

```bash
python3 -B scripts/test-supply-scan.py
python3 -B scripts/test-major-gate.py
python3 -B scripts/test-chapter-pr.py
python3 -B scripts/supply_bench_pr.py "$GITHUB_SHA" dedicated.json ui.json services.json files.json progress.json million.json
```

Последняя команда предназначена для шести выгруженных отчётов одного merge SHA, переименованных по роли. Проверить их происхождение по запуску CI отдельно. Переносимые задания покрывают 51 из 59 показателей. Для остальных восьми нужен выделенный запуск chapter-pr.yml с HICS_CHAPTER_PR_ENABLED=true на доверенной одноразовой VM. Проверка полноты выводит число нарушений. Бюджет блокирует major_gate.py.
Для major-updates.yml подготовить офлайн-кэши, nightly-2026-12-23 и strace, прогнать на PR доменные проверки, контракты Rust, loom, архивный стенд и 12 fuzz-целей вместе с исходным набором. Проверить отдельный маршрут VFS на его стенде.
Нужны журналы успешного PR, отказа при превышении бюджета и подтверждение обязательных проверок ветки с отклонением либо откатом регрессии. Пропущенное задание не подтверждает прохождение. История запусков с M0 не проверена.
