# Синхронизация двух независимых fuzz-графов

Ветка feat/fast29-fuzz-lock от 1c1a4565. Rust 1.85.0, MSRV 1.85,
манифесты и основной Cargo.lock оставлены без изменений. На этой базе
оба изолированных графа требовали перезаписи lock с кодом 101.
Выполнено через cargo update --workspace по REQ-ENG-151. Предварительный
--dry-run показал только добавления.

| Граф | Записей до и после | Строк diff | Пакетов metadata на каждом Cargo |
| --- | --- | --- | --- |
| fuzz/archive | 169 → 183 | +145, −0 | 177 |
| fuzz/parsers | 564 → 567 | +43, −0 | 561 |

Сравнение TOML с базой проверило для каждого прежнего пакета имя,
версию, источник, checksum и сохранение всех прежних рёбер зависимостей.
Все добавленные пакеты уже есть в основном Cargo.lock с теми же
версиями, источниками и контрольными суммами. Обновлений существующих
пакетов и удалений нет.

- archive добавляет зависимости backend-archive и функции aes-crypto
  у zip 2.4.2, включая aes, cipher, constant_time_eq, hmac, inout, pbkdf2,
  sha1, subtle, zeroize и zeroize_derive. Ещё четыре записи приходят через
  serde_json с itoa и zmij, а также tokio с signal-hook-registry.
- parsers добавляет constant_time_eq через zip, zeroize_derive через
  zeroize и локальный hics-fm-hics через hics-fm-qt. Появились рёбра
  к уже зафиксированным ring, hics-fm-vfs и зависимостям архивов.
  В обоих графах getrandom 0.3.4 включает js-sys и wasm-bindgen.

## Воспроизведение из hics-files

```bash
export TMPDIR=/var/tmp/dpfm/tmp CARGO_TARGET_DIR=/var/tmp/dpfm/tmp/fast29-msrv-unused-target
export CARGO_INCREMENTAL=0 CARGO_NET_OFFLINE=true
cargo +1.99.0 clippy --version
for m in fuzz/{archive,parsers}/Cargo.toml; do
    cargo +1.85.0 update --offline --workspace --manifest-path "$m" --dry-run
    cargo +1.85.0 update --offline --workspace --manifest-path "$m"
done
for v in 1.85.0 1.99.0; do
    for m in fuzz/{archive,parsers}/Cargo.toml qa/loom/Cargo.toml; do
        cargo +"$v" metadata --offline --locked --format-version 1 --manifest-path "$m" >/dev/null
    done
done
git diff --check
```

Получено clippy 0.1.99 (b940084d7e 2026-09-28). Все четыре проверки
fuzz завершились с кодом 0. У пакетов с объявленным rust_version нет
минимума выше 1.85. SHA-256 lock-файлов после обновления

- archive — `24fd3900c639a86c72086d02d4a87bf384043beffacf37d0a55fc230aae79b1e`
- parsers — `e458a310870f2e2fe2fb845e060f4da5629a72571853e82d4fdb8066b6475484`

Для qa/loom обе версии вернули 101 при отсутствии valuable 0.1.1
в кэше. Других ошибок до остановки не выведено. Повторить metadata
при наличии архива. Изменений Loom нет.

Интегратору на итоговом SHA повторить locked metadata с выбранным
toolchain и сборки из files-fuzz.yml для всех целей в изолированном
каталоге на диске. Здесь сборка, запуск fuzz и общая приёмка Rust
не выполнялись.

```bash
for m in fuzz/{archive,parsers}/Cargo.toml; do
    cargo +nightly-2026-12-23 build --offline --locked --release -j1 --manifest-path "$m" --bins
done
```
