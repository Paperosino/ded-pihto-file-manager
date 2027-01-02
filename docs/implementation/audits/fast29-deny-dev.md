# REQ-ENG-147 • проверка дубликатов dev-зависимостей

На базе 93502b91bd7ed27f087cf906b7ee066407e6cf79 с Rust 1.85.0
и cargo-deny 0.22.3 флаг workspace не включает dev-зависимости
в проверку multiple-versions по умолчанию. Включено
`multiple-versions-include-dev = true`. Валидатор отклоняет отсутствие
поля и false. Состав исключений и Cargo.lock не изменены.

## Контроль реальным сканером

В частном CARGO_HOME с копиями индекса и архивов, чистым деревом RustSec
9cf119a0fb78a6366f6b65fe71e6a8bdee3d52e8 из локального Git выполнены

```bash
cargo +1.85.0 deny --locked --offline --workspace --all-features --format json check advisories bans licenses sources > "$CARGO_HOME/final" 2>&1
python3 -B scripts/supply_scan.py deny "$?" "$CARGO_HOME/final"
python3 -B scripts/test-supply-scan.py
PYTHONPATH=scripts python3 -B -c 'from supply_policy import contracts; contracts()'
```

До и после изменения сканер вернул 1. Сравнение через supply_scan.deny
подтвердило идентичность 19 находок. Валидатор отклонил результат.
В licenses и sources нет ошибок или предупреждений. В bans ошибок нет,
число предупреждений снизилось с двух до одного. Временная копия новой
политики без строки itertools@0.10.5 выявила дубликат itertools
(код 2, одна ошибка), что подтверждает расширение проверки.

```bash
sed '/itertools@0.10.5/d' deny.toml > "$CARGO_HOME/probe.toml"
cargo +1.85.0 deny --locked --offline --workspace --all-features --format json --config "$CARGO_HOME/probe.toml" check bans
cargo +1.85.0 tree --locked --offline --workspace --all-features -i embedded-io@0.4.0 --target all
```

Последняя команда не нашла активной цепочки. Обе версии embedded-io
присутствуют в lock через postcard. Удаление записи 0.4.0 нарушило бы
контракт ENG-143 для полного lock. Предупреждение сохранено.

## Граница приёмки

17 уязвимостей в crypto-bigint, ctutils, curve25519-dalek, libsqlite3-sys,
russh, sevenz-rust, time, zbus и zip, ещё две ошибки прекращённой поддержки
chrono и sevenz-rust. Даже пороговые time 0.3.47 и ctutils 0.4.4 требуют
Rust 1.88 и 1.87 соответственно. Полный проход на исходном графе заблокирован.
Нужны отдельная приёмка MSRV, обновления и замены, повтор deny на итоговом
PR с актуальной БД. Локальная проверка не заменяет CI.

SHA-256 Cargo.lock `e4aa5f04aed1c04a54b75aed1ed6e380922eb83b594c1aa3fc2867cbde55904b`.
SHA-256 deny.toml `22c465f5afc5784e30bd5a429ff658a1013caf46fb61bad050731078abf9944f`.
