# REQ-ENG-147 и REQ-ENG-149 • ctutils на кандидате Rust 1.99

НЕ ИНТЕГРИРОВАТЬ до отдельной приёмки MSRV и проверки зависимостей.
База 66599c2b7174b8749caf7809cfdb0167ce52d1b7, обновление 342c7cd8375cdcec45062a6e7b5be32beaf3df51.
Ветка feat/fast29-eng149-ctutils. Для воспроизведения корневого lock
в описании отдельного PR нужна строка

cargo update -p ctutils --precise 0.4.9

По [RUSTSEC-2026-0385](https://rustsec.org/advisories/RUSTSEC-2026-0385.html)
в локальной БД 9cf119a0fb78a6366f6b65fe71e6a8bdee3d52e8 исправление начинается с 0.4.4.
Cargo выбрал указанную 0.4.9 вместо 0.4.2. Версия требует Rust 1.87,
поэтому перенос на исходную 1.85 исключён. В sparse-индексе crates.io
версия не отозвана. SHA-256 архива совпал с индексом и обоими lock-файлами
`46e5308b8efe0682b61acf9a49226e64aadfad52dfe9d6e21566550b0bc3ae13`.

## Проверено в hics-files с изолированной копией индекса и архивов

```bash
for m in Cargo.toml fuzz/parsers/Cargo.toml; do
  cargo +1.99.0 update --offline --manifest-path "$m" -p ctutils --precise 0.4.9
  cargo +1.99.0 metadata --locked --offline --all-features --manifest-path "$m" --format-version 1
done
cargo +1.99.0 metadata --locked --offline --all-features --format-version 1 | python3 -B scripts/supply_licenses.py
PYTHONPATH=scripts python3 -B -c 'from supply_policy import contracts; contracts()'
```

В графах 588 и 561 пакет соответственно, единственная версия ctutils 0.4.9.
Сравнение TOML с базой подтвердило изменение только version и checksum
у ctutils. Лицензии, contracts, git diff --cached --check и штатный hook
прошли с прежним предупреждением REQ-OPS-130. Политики и исходники сохранены.

Полные audit и deny, сборки и тесты не запускались. На итоговой ревизии
нужны проверка обоих lock через cargo audit, четыре секции cargo deny,
тесты workspace со всеми функциями и сборка fuzz/parsers. Остальные
advisory, включая time на этой базе, не закрыты. Статус met не заявлен.
