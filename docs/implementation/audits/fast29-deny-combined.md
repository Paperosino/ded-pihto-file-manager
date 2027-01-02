# REQ-ENG-147 и REQ-ENG-149 • совместимость двух обновлений

База 5673c54d366723ac0579b5cdbb57859d51371272. Проверка кандидата в
частной копии графа, не приёмка базового коммита. На базе закреплён
Rust 1.85.0. Для ctutils 0.4.9 нужен 1.87, для time 0.3.55 нужен 1.88.
В рабочей ветке не менялись pin, политика, скрипты или lock.

## Воспроизведение из hics-files

Нужны частный CARGO_HOME с копиями индекса и архивов crates.io,
cargo-deny 0.22.3 и чистое дерево RustSec 9cf119a0fb78a6366f6b65fe71e6a8bdee3d52e8
в advisory-dbs. Временный каталог должен быть вне рабочего дерева.
Из кандидата MSRV 66599c2b берутся только манифесты и pin.

```bash
export CARGO_NET_OFFLINE=true RUSTUP_TOOLCHAIN=1.99.0
export PYTHONPATH="$PWD/scripts"
d=$(mktemp -d "$TMPDIR/combined.XXXXXXXX")
git archive 5673c54d Cargo.toml Cargo.lock crates vendor fuzz deny.toml rust-toolchain.toml | tar -x -C "$d"
git diff --relative 66599c2b^ 66599c2b -- Cargo.toml rust-toolchain.toml 'fuzz/*Cargo.toml' fuzz/Cargo.toml | (cd "$d" && git apply -)
cd "$d"
scan_graph() {
  cargo deny --locked --offline --workspace --all-features --format json check advisories bans licenses sources > "$1" 2>&1
}
scan_graph before || echo "before exit $?"
for m in Cargo.toml fuzz/archive/Cargo.toml fuzz/parsers/Cargo.toml; do
  cargo update --offline --manifest-path "$m" -p time --precise 0.3.55
  if [ "$m" != fuzz/archive/Cargo.toml ]; then
    cargo update --offline --manifest-path "$m" -p ctutils --precise 0.4.9
  fi
  cargo metadata --offline --locked --all-features --manifest-path "$m" --format-version 1 >/dev/null
done
scan_graph after || echo "after exit $?"
python3 -B - <<'PY'
from pathlib import Path
from supply_scan import deny
a,b = [deny(Path(f).read_text())[1] for f in ('before','after')]
assert len(a)==19 and len(b)==17 and all(row in a for row in b)
assert {row[2] for row in a if row not in b}=={'RUSTSEC-2026-0009','RUSTSEC-2026-0385'}
PY
```

## Результат и границы

Metadata прошла для 588, 177 и 561 пакета. Вторая копия трёх lock с
последовательно применёнными дельтами ef19548b и 342c7cd8 побайтово
совпала с генерацией Cargo. SHA-256 корневого lock
`909da3bc0ef0634116c317b0e085367f1ee03267c09c4f3680f617b723b878d3`.

Оба запуска deny вернули 1. Исчезли только RUSTSEC-2026-0009 и
RUSTSEC-2026-0385. Остались 15 уязвимостей в crypto-bigint, curve25519-dalek,
libsqlite3-sys, russh, sevenz-rust, zbus и zip, две ошибки прекращённой
поддержки chrono и sevenz-rust. В bans два предупреждения, в licenses
и sources ошибок и предупреждений нет. Штатный supply_scan.py отклонил отчёт.

Сначала нужна отдельная приёмка MSRV. Затем переносить только lock-дельты,
без слияния старых веток целиком. Требуются совместимые обновления SSH,
SQLite, zbus и zip, замены неподдерживаемых пакетов, сборки и тесты,
полный audit и успешный deny на актуальной БД в PR. Вторичные графы
fuzz проверены через metadata, отдельный скан их advisory не выполнялся.
