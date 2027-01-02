# Сборка DPFM

Предварительная версия для Linux x86-64 и Wayland. Сборку запускайте из
корня исходников от обычного пользователя. Для проверки используйте копии данных.

## Arch Linux и CachyOS

Установите base-devel, Git и Rust 1.99.0. При использовании rustup
выполните `rustup toolchain install 1.99.0 --profile minimal` и
`export RUSTUP_TOOLCHAIN=1.99.0`. Проверьте `rustc -V` и `cargo -V`.
Полный список системных зависимостей приведён в [PKGBUILD](packaging/arch/PKGBUILD).
Следующие команды устанавливают недостающие зависимости, собирают сам пакет
и затем передают его pacman.

```bash
cd packaging/arch
makepkg -s
sudo pacman -U ./dpfm-0.1.0-1-x86_64.pkg.tar.zst
```

Команда `makepkg -si` объединяет эти шаги. Пакет заменяет ded-pihto.
Модуль терминала собирается отдельно в bubblewrap из QMLTermWidget
8913504fa2ebd220ebe7c680c32954e1b3c035c5. Для локального зеркала задайте
HICS_TERM_SOURCE. Нужен доступ к зависимостям Cargo либо заполненный кэш.
Запуск интерфейса — `dpfm-app`, командной строки — `dpfm --help`.
Для удаления используйте `sudo pacman -R dpfm`.

## Сборка без установки

Нужны CMake 3.27+, Ninja, C++ и Clang, Python 3, pkg-config, Qt 6.9+
с Quick Controls, Declarative, Wayland, Multimedia и Shader Tools, ICU,
ACL, FFmpeg, FUSE 3, GLib, libmtp, LibRaw, libsecret, libseccomp,
Poppler, SQLite, Wayland и соответствующие заголовки. Список для
полнофункциональной сборки сверяйте с PKGBUILD.

```bash
export CARGO_BUILD_JOBS=3
cmake -S . -B build/native -G Ninja -DCMAKE_BUILD_TYPE=Release -DCMAKE_INSTALL_PREFIX=/usr
cmake --build build/native --parallel 3
build/native/cargo/release/dpfm-app --diagnose
DESTDIR="$PWD/build/stage" cmake --install build/native
```

CMake вызывает Cargo с закреплёнными версиями. Для встроенного терминала
используйте рецепт Arch. Для разработки в клоне включите хуки командой
`git config --local core.hooksPath .githooks`.

## Переход на новое имя

Закройте окна обеих версий и дождитесь завершения операций. До первого
запуска DPFM из корня исходников проверьте список каталогов командой
`python3 scripts/import-profile.py`. Для копирования доверенного локального
профиля выполните `python3 scripts/import-profile.py --apply`.
Старые каталоги остаются на месте. Переносятся настройки, данные и состояние
XDG, кроме кэша. При существующей цели, ссылке или специальном файле
проверка остановится до копирования. При прерывании записи проверьте частичную
копию вручную. Может потребоваться повторный вход в сетевые хранилища и
повторное закрепление ярлыка org.dpfm.DPFM.

## Другие форматы

На том же сборочном Arch-хосте нужны dpkg, rpm с rpmbuild, patchelf,
libarchive, xz, zstd, qt6-imageformats и qt6-svg. Используйте только собственный
доверенный пакет. Скрипт вызывает ldd для исполняемых файлов.

```bash
mkdir -p build/packages
bash packaging/linux/packages.sh packaging/arch/dpfm-0.1.0-1-x86_64.pkg.tar.zst build/packages
```

Это перепаковка одной сборки с частными библиотеками Qt и мультимедиа.
Целевые системы требуют glibc 2.44+, Linux 6.18+, совместимого процессора (на сборочном ПК Ryzen 5 5600 используется -march=native),
системных шрифтов, D-Bus, графических драйверов и сеанса Wayland.
Для изоляции предпросмотра установите bubblewrap, для порталов — xdg-desktop-portal
и подходящий backend. Выберите одну команду в каталоге пакетов.

| Система | Установка |
|---|---|
| Debian sid | `sudo apt install ./dpfm_0.1.0-1_amd64.deb` |
| Fedora 45 | `sudo dnf install ./dpfm-0.1.0-1.fc45.x86_64.rpm` |
| openSUSE Tumbleweed | `sudo zypper install ./dpfm-0.1.0-1.suse.x86_64.rpm` |
| Совместимый Slackware | `sudo installpkg dpfm-0.1.0-x86_64-1_local.txz` |

Архив tar.zst содержит дерево usr для сборщиков пакетов. Пути библиотек
абсолютные. Проверяйте целостность через `sha256sum -c SHA256SUMS`.
Эти локальные пакеты не подписаны. Перед публичной раздачей проверьте
лицензии и доступность исходников всех вложенных библиотек.

## Проверки предварительной сборки 0.1.0-1

Проверены установка DEB через dpkg в Debian sid и RPM через rpm в Fedora 45
и openSUSE Tumbleweed. Для локального неподписанного файла в тестовом
контейнере Fedora понадобился разовый флаг --nosignature. При запрете
локальных пакетов политикой системы используйте подписанную сборку.
Для каждого пакета проверены --diagnose и сценарий table-simple
из qa/experience/comparison.sh с Qt Quick offscreen, шрифтами хоста
и тестовой библиотекой Qt Test. Для Arch проверен исполняемый файл
из распакованного пакета. В контейнерах недоступно наблюдение за
каталогами XDG. Сеанс Wayland с аппаратным ускорением, порталы,
установка TXZ и обновление реального профиля этими тестами не проверены.
