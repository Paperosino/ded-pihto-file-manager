# Архивные полиморфные проверки F-02 – F-04

Три цели libFuzzer вызывают один bounded FakeVfs-путь из `hics-fm-backend-archive`.
Декодирование ZIP/TAR использует существующие index/stream; 7z вызывает тот же
`decode_7z`, что и изолированный production worker, над Cursor, затем реальный
TAR-парсер. Цели не создают каталог распаковки и не открывают путь из архива.
Файловый ввод самого libFuzzer (corpus, запись минимального контрпримера)
относится к драйверу, а не к распаковке. Использовать только собственный
дисковый каталог артефактов.

Сборка: `cargo +nightly-2026-12-23 fuzz build --fuzz-dir fuzz/archive`.
Запуск одной цели: `cargo +nightly-2026-12-23 fuzz run --fuzz-dir fuzz/archive archive_zip -- -max_total_time=60 -rss_limit_mb=2048 -timeout=25`.
Аналогичные имена `archive_tar`, `archive_7z`.

Rust memory-контракт отдельно воспроизводит успешную распаковку, конфликт,
проверку опасной 7z-записи, усечённый ввод и лимит буфера. Вызов
`scripts/isolated_contracts.py --archives-only` проверяет системные вызовы
четырёх тестов после старта. Это не доказательство полного fuzz corpus и PR/nightly.
