# REQ-KBD-131 и REQ-NAV-108 · SFTP

На 862b2a6c тест storage-auth проверяет форму, а smoke SFTP задаёт адрес программно. Для §8.2 добавлены два маршрута на настоящем loopback-сервере из crates/hics-fm-storage/examples/sftp_acceptance.rs.

* address — Ctrl+L, ввод полного URI с динамическим портом, проверка текста, Enter.
* cli — владелец org.hics.Files обязан иметь PID открытого приложения. Запускается hics-fm --open с тем же форматом URI. Требуется штатное завершение с кодом 0.
* Для каждого маршрута требуются точный адрес в диалоге, запрос signIn, клавиатурный ввод учётных данных фикстуры, завершённый онлайн-листинг SFTP, одна строка read me.txt в модели и видимом делегате, квота 81920/286720 и видимый remoteQuota. Rust-сервер принимает /docs/ и проверяет единственную парольную попытку.

Каждый запуск получает собственные bwrap --unshare-all, D-Bus, HOME и XDG. В пустом /callback относительное имя scripts/batch-rename-smoke.py, фиксированное в GUI-ветке Rust-примера, указывает на sftp-address.py. Рабочее дерево туда не монтируется. Обычная smoke-проверка здесь не запускается и не засчитывается. Ключ свежего сервера фиксируется в тестовом known_hosts. Приложение не наследует агент. Покрытие ограничено SFTP, без проверки первого доверия и других схем.

## Локальные проверки

Пройдены bash -n qa/keyboard/sftp-address.sh и python3 -B qa/keyboard/sftp-address.py --self-test (валидный маркер и восемь отказов), а также

```sh
g++ -std=c++20 -Wall -Wextra -Werror -fsyntax-only -fPIC qa/keyboard/sftp-address.cpp $(pkg-config --cflags Qt6Quick Qt6Test Qt6DBus)
```

## Очередь интегратора

Нужны bwrap с отдельной сетью, dbus-run-session, ssh-agent, Python 3, g++, pkg-config и Qt6 Quick/Test/DBus. Из hics-files на интеграционной ревизии со штатными зависимостями и отдельным новым выходным каталогом выполнить

```sh
set -e
export TMPDIR=/var/tmp/dpfm/tmp CARGO_TARGET_DIR=/var/tmp/dpfm/target-base CARGO_INCREMENTAL=0
cargo build --offline --locked -p hics-fm-app -p hics-fm-cli --bins
cargo build --offline --locked -p hics-fm-storage --example sftp_acceptance
d="$CARGO_TARGET_DIR/debug"
bash qa/keyboard/sftp-address.sh "$d/hics-fm-app" "$d/hics-fm" "$d/examples/sftp_acceptance" "/var/tmp/dpfm/sftp-address-$(git rev-parse --short HEAD)"
```

Нужны код 0, PASS keyboard SFTP address и PASS keyboard SFTP cli, журналы address.log и cli.log. Сборка, сервер, CLI и GUI здесь не запускались. Статус met не присваивался.
