# Лицензионный состав поставки · REQ-UX-026

Основание — [глава 00 §4 ТЗ](../spec/00-vision.md): продукт распространяется
под **GPL-3.0-or-later**, все зависимости должны быть GPL-совместимыми.
Документ фиксирует фактический состав распространяемых компонентов, способ
проверки и границы выводов. Это инженерная инвентаризация, а не юридическое
заключение: спорные условия перечислены отдельно и не выдаются за решённые.

## Продукт

- `LICENSE` — полный текст GNU GPL v3, SHA-256
  `3972dc9744f6499f0f9b2dbf76696f2ae7ad8af9b23dde66d6af86c9dfb36986`.
- Корневой `Cargo.toml`: `[workspace.package] license = "GPL-3.0-or-later"`,
  все 17 участников наследуют лицензию (`license.workspace = true`).
- `packaging/arch/PKGBUILD`: `license=('GPL-3.0-or-later')`.
- CMake и `install.sh` устанавливают `LICENSE` в
  `${CMAKE_INSTALL_DATADIR}/licenses/hics-files/` вместе с текстами шрифтов,
  вендорных патчей и сгенерированным `THIRD_PARTY_NOTICES.md`
  (компонент `Licenses`).

## Rust-зависимости

`cargo metadata --locked --offline --all-features` на базе прохода даёт
граф, в котором у каждого пакета есть непустое поле `license` (SPDX). `deny.toml`
разрешает MIT, Apache-2.0, Apache-2.0 WITH LLVM-exception, BSD-2-Clause,
BSD-3-Clause, ISC, Zlib, Unicode-3.0, CC0-1.0, bzip2-1.0.6 и
GPL-3.0-or-later; `scripts/supply_licenses.py` проверяет граф и
точечные исключения CDLA и BSL-1.0. `scripts/check-licenses.py` дополнительно разбирает
SPDX-выражения (OR/AND/WITH, включая устаревшую запись через `/`) и
требует, чтобы в каждом выражении была допустимая альтернатива.

| Группа | Примеры деклараций | Как получена совместимость |
|---|---|---|
| Основные permissive | `MIT OR Apache-2.0`, `MIT`, `Apache-2.0 OR MIT` | FSF: MIT/Expat и Apache-2.0 совместимы с GPLv3; Apache-2.0 несовместим только с GPLv2 |
| BSD/ISC/Zlib | `BSD-3-Clause`, `BSD-2-Clause OR Apache-2.0 OR MIT`, `ISC`, `Zlib` | FSF: permissive, GPL-совместимы |
| Unicode/CC0 | `Unicode-3.0`, `CC0-1.0` | FSF: свободные, совместимые/публичное достояние |
| Двойные с Unlicense/MPL/0BSD | `Unlicense OR MIT`, `Unlicense/MIT`, `0BSD OR MIT OR Apache-2.0`, `Apache-2.0 / MIT / MPL-2.0` | выбирается совместимая альтернатива; Unlicense и MPL-2.0 сами по себе также совместимы с GPLv3 (MPL-2.0 — secondary license) |
| bzip2-1.0.6 | `bzip2-1.0.6` | разрешён политикой `deny.toml` |
| BSL-1.0 | только `xxhash-rust 0.8.21` через `notify` | Boost Software License 1.0, согласована владельцем проекта. Исходный текст сохранён в `vendor/xxhash-rust/LICENSE` и устанавливается компонентом Licenses. При смене версии нужна новая сверка. |
| CDLA-Permissive-2.0 | только `webpki-root-certs 1.0.12` | исключение данных: пакет подключён только как `cfg(target_arch = "wasm32")`-зависимость `rustls-platform-verifier`; текст в `vendor/webpki-root-certs/LICENSE`, на x86_64-сборку не входит |

Архивные патчи lopdf, qt-build-utils и suppaftp сохранены с лицензиями.
Основной граф на Rust 1.99 получает эти три пакета из реестра.

| Каталог | Версия | Лицензия | Тексты | Изменение HICS |
|---|---|---|---|---|
| `vendor/lopdf` | 0.42.0 | MIT | `LICENSE` | одна замена `let`-цепочки для Rust 1.85; `UPSTREAM.md` |
| `vendor/qt-build-utils` | 0.7.3 | MIT OR Apache-2.0 | `LICENSE-MIT`, `LICENSE-Apache-2.0` | фильтр пустых строк `qrc --list`; `UPSTREAM.md` |
| `vendor/suppaftp` | 6.3.0 | MIT OR Apache-2.0 | `LICENSE-MIT`, `LICENSE-APACHE` | TLS-поток с отменой, снятие трассировок и защита CRLF-инъекции; `HICS.md`. Ранее отсутствовавший `LICENSE-APACHE` добавлен из того же upstream-коммита `96cb46417e65ccb0f9f0b7ec8613c141c151c6b5` |
| `vendor/webpki-root-certs` | 1.0.12 | CDLA-Permissive-2.0 | `LICENSE` | только текст лицензии для wasm32-данных (не распространяются в Linux-пакете) |

`scripts/collect-notices.py` на этапе сборки формирует
`THIRD_PARTY_NOTICES.md`: все пакеты `cargo metadata` с SPDX-декларацией,
файлы лицензий из каталогов пакетов (дедупликация по SHA-256), шрифты и
вендорные патчи. Для 54 внешних пакетов апстрим не положил файл лицензии
в архив крейта (например, часть `cxx-qt*`); они перечислены отдельным
разделом с SPDX-декларацией, а не скрыты. Совпадающие тексты не теряют
имя пакета.

## Шрифты и ресурсы

| Ресурс | Лицензия | Текст | Где используется |
|---|---|---|---|
| `data/fonts/GoogleSansFlex.ttf` | SIL OFL 1.1 | `GoogleSansFlex-LICENSE` (`fb755fa3…`) | `qml/ui.qrc`, `Theme.qml` |
| `data/fonts/MaterialSymbolsRounded.ttf` | Apache-2.0 | `MaterialSymbols-LICENSE` (`58d1e17f…`) | `qml/ui.qrc`, `Theme.qml`; глифы иконок — из этого шрифта |

Оба шрифта встроены в Qt-ресурсы без модификации. Других растровых или
векторных ассетов в поставке нет; `crates/hics-fm-qt/tests/fixtures/external.svg`
— тестовая фикстура, не распространяется.

Оговорка по OFL 1.1: FSF относит её к свободным копилефт-лицензиям для
шрифтов и отдельно от списка GPL-совместимых лицензий для программ.
Шрифт является отдельным произведением (данными), а не связанной
программной зависимостью; OFL разрешает распространение шрифта вместе с
программой и не накладывает условий на лицензию самой программы.
Текст OFL устанавливается в пакет. Условия OFL для модифицированных
шрифтов (запрет использовать Reserved Font Name) к неизменённым
оригинальным файлам не применяются. Это граница анализа, а не
юридическое заключение.

## Системные и Qt-компоненты

Устанавливаемый пакет Arch (`packaging/arch/PKGBUILD`) объявляет
зависимости; все они линкуются динамически и не поставляются внутри
пакета HICS Files. Лицензии взяты из метаданных установленных пакетов
(`pacman -Qi`, поле Licenses) на базе прохода; это первичный источник
дистрибутива, а не пересказ Cargo-деклараций.

| Пакет | Версия на стенде | Лицензия пакета | Компонент HICS |
|---|---|---|---|
| `qt6-base` | 6.12.1 | GPL-3.0-only, LGPL-3.0-only, Qt-GPL-exception-1.0, Qt-Commercial | Qt6Core/Gui/DBus/Concurrent (динамически) |
| `qt6-declarative` | 6.12.1 | то же | Qt6Qml/Quick/QuickControls2 |
| `qt6-wayland` | 6.12.1 | то же | QtWaylandClient (xdg-toplevel-drag, DnD, активация) |
| `qt6-multimedia` | 6.12.1 | то же | медиа-превью/воспроизведение |
| `qt6-shadertools` | 6.12.1 | то же | только сборочная зависимость (qsb) |
| `glib2` | 2.90.3 | LGPL-2.1-or-later | GIO/GVfs-адаптер |
| `icu` | 78.3 | Unicode-3.0, BSD-2-Clause, BSD-3-Clause, NAIST-2003 | ICU uc (Qt/локали) |
| `libmtp` | 1.1.23 | LGPL-2.1-or-later | `hics-fm-mtp` импорт с камер (динамически) |
| `libsecret` | 0.21.8 | LGPL-2.1-or-later | libsecret crate (хранилище секретов) |
| `libseccomp` | 2.6.2 | LGPL-2.1-only | sandbox-фильтры |
| `fuse3` | 3.18.3 | GPL-2.0-only, LGPL-2.1-only | `hics-fm-fuse` (ссылается на LGPL-вариант libfuse3 динамически) |
| `acl` | 2.4.0 | LGPL-2.1-or-later AND GPL-2.0-or-later | libacl (права/ACL) |
| `sqlite` | 3.55.0 | LicenseRef-Sqlite (public domain) | системная libsqlite3 через `rusqlite` без `bundled` |
| `ffmpeg` | 9.1 | GPL-3.0-only | `hics-fm-media`: libavformat/libavcodec/libavutil/libswscale |
| `poppler` | 26.12.0 | GPL-2.0-only, GPL-3.0-or-later, LGPL-2.0-or-later, LGPL-2.1-or-later, MIT, HPND-sell-variant | `hics-fm-media`: libpoppler-cpp |
| `libraw` | 0.22.3 | CDDL-1.0, LGPL-2.1-only | `hics-fm-media`: libraw (берётся LGPL-2.1-only при динамической компоновке) |
| `ocl-icd` | 2.3.5 | BSD-2-Clause | провайдер `libOpenCL.so.1` в системе; явно в `depends` не входит, см. границы ниже |
| `wayland` | 1.26.0 | MIT | libwayland-client/server |
| `cmake`, `ninja`, `rust`, `clang`, `pkgconf`, `python` | — | сборочные инструменты | не входят в распространяемый пакет: `makedepends` |
| `desktop-file-utils` | — | проверка `.desktop` | `checkdepends`, не входит в пакет |

Совместимость: LGPL-2.1/LGPL-3.0 и GPL-2.0/GPL-3.0-библиотеки при
динамической компоновке не распространяют свою копилефтную лицензию на
приложение; FSF перечисляет LGPL-2.1 и LGPL-3.0 как совместимые с GPLv3,
Qt 6 доступен под GPL-3.0-only/LGPL-3.0-only, а приложение — под
GPL-3.0-or-later. Apache-2.0 совместим с GPLv3 (FSF). Qt-плагины
(включая platform plugin wayland, imageformat/multimedia plugins)
загружаются из системного пакета Qt и распространяются под той же
лицензией Qt; собственных встроенных копий Qt в пакете нет.

### Фактически связанные библиотеки

Проверка выполнена 28.12.2026 на собранных бинарниках прохода
(`hics-fm-app` ddff4d6e…, `hics-fm-cli`, `hics-fm-media`, `hics-fm-preview`,
`hics-fm-fuse`, `hics-fm-mtp`, `hics-copy-owner`): `ldd` → `pacman -Qoq`
по реальному пути библиотеки → поле Licenses установленного пакета.
Связывание динамическое; в пакет HICS Files входят только собственные
бинарники и перечисления выше.

Проверка выявила, что объявленная в PKGBUILD `libarchive` не входит ни в
один `ldd`-список (в коде используется собственный Rust-движок архивов).
Она удалена из `depends`, чтобы не заявлять неиспользуемую и неоднозначную
по лицензии зависимость (BSD-4-Clause-UC). CI-стенды продолжают ставить
libarchive для тестовых утилит отдельно.

| Пакет Arch | Лицензия пакета | Связанные SONAME |
|---|---|---|
| `acl` | LGPL-2.1-or-later AND GPL-2.0-or-later | libacl.so.1 |
| `aom` | BSD-3-Clause | libaom.so.3 |
| `brotli` | MIT | libbrotlicommon.so.1, libbrotlidec.so.1, libbrotlienc.so.1 |
| `bzip2` | BSD | libbz2.so.1.0 |
| `cairo` | LGPL-2.1-only OR MPL-1.1 | libcairo.so.2 |
| `cjson` | MIT | libcjson.so.1 |
| `cuda` | LicenseRef-NVIDIA-CUDA | libOpenCL.so.1 |
| `curl` | curl | libcurl.so.4 |
| `dav1d` | BSD-2-Clause | libdav1d.so.7 |
| `dbus` | AFL-2.1 OR GPL-2.0-or-later | libdbus-1.so.3 |
| `double-conversion` | BSD-3-Clause | libdouble-conversion.so.3 |
| `duktape` | MIT | libduktape.so.207 |
| `e2fsprogs` | GPL  LGPL  MIT | libcom_err.so.2 |
| `expat` | MIT | libexpat.so.1 |
| `ffmpeg` | GPL-3.0-only | libavcodec.so.63, libavformat.so.63, libavutil.so.61, libswresample.so.7, libswscale.so.10 |
| `fontconfig` | HPND AND Unicode-DFS-2016 | libfontconfig.so.1 |
| `freetype2` | FTL OR GPL-2.0-or-later | libfreetype.so.6 |
| `fribidi` | LGPL-2.1-or-later | libfribidi.so.0 |
| `fuse3` | GPL-2.0-only  LGPL-2.1-only | libfuse3.so.4 |
| `gdk-pixbuf2` | LGPL-2.0-or-later | libgdk_pixbuf-2.0.so.0 |
| `glib2` | LGPL-2.1-or-later | libgio-2.0.so.0, libglib-2.0.so.0, libgmodule-2.0.so.0, libgobject-2.0.so.0 |
| `glibc` | GPL-2.0-or-later  LGPL-2.1-or-later | /lib64/ld-linux-x86-64.so.2, libc.so.6, libdl.so.2, libm.so.6, libmvec.so.1, libpthread.so.0, libresolv.so.2 |
| `glycin` | MPL-2.0 OR LGPL-2.1-or-later | libglycin-2.so.0 |
| `gmp` | GPL-2.0-or-later  LGPL-3.0-or-later | libgmp.so.10 |
| `gnutls` | GPL-3.0-or-later AND LGPL-2.1-or-later | libgnutls.so.30 |
| `gpgme` | GPL-2.0-or-later  LGPL-2.0-or-later  LGPL-2.1-or-later  MIT | libgpgme.so.45 |
| `gpgmepp` | LGPL-2.0-or-later | libgpgmepp.so.7 |
| `graphite` | LGPL-2.1-or-later OR MPL-2.0 OR GPL-2.0-or-later | libgraphite2.so.3 |
| `gsm` | custom | libgsm.so.1 |
| `harfbuzz` | MIT | libharfbuzz-subset.so.0, libharfbuzz.so.0 |
| `highway` | Apache-2.0 OR BSD-3-Clause | libhwy.so.1 |
| `icu` | LicenseRef-Unicode-3.0  BSD-2-Clause  BSD-3-Clause  NAIST-2003 | libicudata.so.78, libicui18n.so.78, libicuuc.so.78 |
| `jbigkit` | GPL-2.0-or-later | libjbig.so.2.2 |
| `keyutils` | GPL-2.0-or-later  LGPL-2.1-or-later | libkeyutils.so.1 |
| `krb5` | custom | libgssapi_krb5.so.2, libk5crypto.so.3, libkrb5.so.3, libkrb5support.so.0 |
| `lame` | LGPL-2.0-only | libmp3lame.so.0 |
| `lcms2` | MIT | liblcms2.so.2 |
| `leancrypto` | GPL-2.0-or-later  LicenseRef-BSDvariant  LicenseRef-leancrypto | libleancrypto.so.1.9 |
| `libassuan` | FSFULLR  GPL-2.0-or-later  LGPL-2.1-or-later | libassuan.so.9 |
| `libb2` | CC0-1.0 | libb2.so.1 |
| `libbluray` | LGPL-2.1-only | libbluray.so.4 |
| `libdatrie` | LGPL-2.1-or-later | libdatrie.so.1 |
| `libdeflate` | MIT | libdeflate.so.0 |
| `libdrm` | MIT | libdrm.so.2 |
| `libdvdnav` | GPL-2.0-or-later | libdvdnav.so.4 |
| `libdvdread` | GPL-2.0-or-later | libdvdread.so.8 |
| `libffi` | MIT | libffi.so.8 |
| `libgcc` | GPL-3.0-or-later WITH GCC-exception-3.1  GFDL-1.3-or-later | libgcc_s.so.1 |
| `libgcrypt` | BSD-3-Clause  BSD-3-Clause OR GPL-2.0-only  GPL-2.0-or-later  LGPL-2.0-or-later  LGPL-2.1-or-later  X11  LicenseRef-scancode-public-domain  LicenseRef-OCB1 | libgcrypt.so.20 |
| `libglvnd` | custom:BSD-like | libEGL.so.1, libGLX.so.0, libGLdispatch.so.0, libOpenGL.so.0 |
| `libgomp` | GPL-3.0-or-later WITH GCC-exception-3.1  GFDL-1.3-or-later | libgomp.so.1 |
| `libgpg-error` | LGPL-2.1-or-later  BSD-3-Clause OR LGPL-2.1-or-later  FSFULLR  GPL-2.0-or-later | libgpg-error.so.0 |
| `libidn2` | GPL2  LGPL3 | libidn2.so.0 |
| `libjpeg-turbo` | BSD-3-Clause  IJG | libjpeg.so.8 |
| `libjxl` | BSD-3-Clause | libjxl.so.0.13, libjxl_cms.so.0.13, libjxl_threads.so.0.13 |
| `libmodplug` | LicenseRef-PublicDomain | libmodplug.so.1 |
| `libmtp` | LGPL-2.1-or-later | libmtp.so.9 |
| `libnghttp2` | MIT | libnghttp2.so.14 |
| `libnghttp3` | MIT | libnghttp3.so.9 |
| `libngtcp2` | MIT | libngtcp2.so.16, libngtcp2_crypto_ossl.so.0 |
| `libogg` | BSD | libogg.so.0 |
| `libopenmpt` | BSD-3-Clause | libopenmpt.so.0 |
| `libp11-kit` | BSD-3-Clause | libp11-kit.so.0 |
| `libpgm` | LGPL-2.1-or-later | libpgm-5.3.so.0 |
| `libpng` | libpng-2.0 | libpng16.so.16 |
| `libproxy` | LGPL-2.1-or-later | libproxy.so.1, libpxbackend-1.0.so |
| `libpsl` | MIT | libpsl.so.5 |
| `libraw` | CDDL-1.0  LGPL-2.1-only | libraw.so.25 |
| `librist` | BSD-2-Clause | librist.so.4 |
| `librsvg` | LGPL-2.1-or-later | librsvg-2.so.2 |
| `libseccomp` | LGPL-2.1-only | libseccomp.so.2 |
| `libsecret` | LGPL-2.1-or-later | libsecret-1.so.0 |
| `libsodium` | custom:ISC | libsodium.so.26 |
| `libsoxr` | LGPL-2.1-only  LicenseRef-soxr | libsoxr.so.0 |
| `libssh` | LGPL-2.1-or-later | libssh.so.4 |
| `libssh2` | BSD-3-Clause | libssh2.so.1 |
| `libstdc++` | GPL-3.0-or-later WITH GCC-exception-3.1  GFDL-1.3-or-later | libstdc++.so.6 |
| `libtasn1` | GPL-3.0-or-later  LGPL-2.1-or-later  GFDL-1.3-or-later | libtasn1.so.6 |
| `libthai` | LGPL-2.1-or-later | libthai.so.0 |
| `libtheora` | BSD-3-Clause | libtheoradec.so.2, libtheoraenc.so.2 |
| `libtiff` | libtiff | libtiff.so.6 |
| `libunistring` | GPL-2.0-or-later  LGPL-3.0-or-later | libunistring.so.5 |
| `liburing` | GPL-2.0-only WITH Linux-syscall-note OR MIT  LGPL-2.0-or-later  MIT | liburing.so.2 |
| `libusb` | LGPL-2.1-or-later | libusb-1.0.so.0 |
| `libva` | MIT | libva-drm.so.2, libva-x11.so.2, libva.so.2 |
| `libvdpau` | MIT | libvdpau.so.1 |
| `libvorbis` | BSD-3-Clause | libvorbis.so.0, libvorbisenc.so.2, libvorbisfile.so.3 |
| `libvpl` | MIT | libvpl.so.2 |
| `libvpx` | custom:BSD | libvpx.so.12 |
| `libwebp` | BSD-3-Clause | libsharpyuv.so.0, libwebp.so.7, libwebpmux.so.3 |
| `libx11` | MIT AND X11 | libX11-xcb.so.1, libX11.so.6 |
| `libxau` | MIT-open-group | libXau.so.6 |
| `libxcb` | X11 | libxcb-dri3.so.0, libxcb-render.so.0, libxcb-shm.so.0, libxcb.so.1 |
| `libxdmcp` | MIT-open-group | libXdmcp.so.6 |
| `libxext` | LicenseRef-libxext | libXext.so.6 |
| `libxfixes` | MIT  HPND-sell-variant | libXfixes.so.3 |
| `libxkbcommon` | MIT | libxkbcommon.so.0 |
| `libxml2` | MIT | libxml2.so.16 |
| `libxrender` | HPND-sell-variant | libXrender.so.1 |
| `lz4` | GPL-2.0-or-later | liblz4.so.1 |
| `mbedtls3` | Apache-2.0 | libmbedcrypto.so.16 |
| `md4c` | MIT | libmd4c.so.0 |
| `mpg123` | LGPL-2.1-only | libmpg123.so.0 |
| `nettle` | LGPL-3.0-or-later OR GPL-2.0-or-later | libhogweed.so.7, libnettle.so.9 |
| `nspr` | MPL-2.0 | libnspr4.so, libplc4.so, libplds4.so |
| `nss` | MPL-2.0 | libnss3.so, libnssutil3.so, libsmime3.so |
| `numactl` | GPL-2.0-only  LGPL-2.1-only | libnuma.so.1 |
| `opencore-amr` | Apache | libopencore-amrnb.so.0, libopencore-amrwb.so.0 |
| `openjpeg2` | BSD-2-Clause  MIT | libopenjp2.so.7 |
| `openssl` | Apache-2.0 | libcrypto.so.4, libssl.so.4 |
| `opus` | BSD-3-Clause | libopus.so.0 |
| `pango` | LGPL-2.0-or-later | libpango-1.0.so.0, libpangocairo-1.0.so.0, libpangoft2-1.0.so.0 |
| `pcre2` | BSD-2-Clause  BSD-3-Clause WITH PCRE2-exception | libpcre2-16.so.0, libpcre2-8.so.0 |
| `pixman` | MIT | libpixman-1.so.0 |
| `poppler` | GPL-2.0-only  GPL-3.0-or-later  LGPL-2.0-or-later  LGPL-2.1-or-later  MIT  HPND-sell-variant | libpoppler-cpp.so.3, libpoppler.so.167 |
| `qt6-base` | GPL-3.0-only  LGPL-3.0-only  LicenseRef-Qt-Commercial  Qt-GPL-exception-1.0 | libQt6Core.so.6, libQt6DBus.so.6, libQt6Gui.so.6, libQt6Network.so.6, libQt6OpenGL.so.6, libQt6Test.so.6, libQt6WaylandClient.so.6 |
| `qt6-declarative` | GPL-3.0-only  LGPL-3.0-only  LicenseRef-Qt-Commercial  Qt-GPL-exception-1.0 | libQt6Qml.so.6, libQt6QmlMeta.so.6, libQt6QmlModels.so.6, libQt6QmlWorkerScript.so.6, libQt6Quick.so.6, libQt6QuickTemplates2.so.6 |
| `rav1e` | BSD-2-Clause | librav1e.so.0.8 |
| `snappy` | BSD-3-Clause | libsnappy.so.1 |
| `speex` | BSD-3-Clause | libspeex.so.1 |
| `sqlite` | LicenseRef-Sqlite | libsqlite3.so.0 |
| `srt` | MPL-2.0 | libsrt.so.1.5 |
| `svt-av1` | BSD  custom: Alliance for Open Media Patent License 1.0 | libSvtAv1Enc.so.4 |
| `systemd-libs` | LGPL-2.1-or-later  CC0-1.0  GPL-2.0-or-later WITH Linux-syscall-note | libsystemd.so.0, libudev.so.1 |
| `tpm2-tss` | BSD-2-Clause | libtss2-esys.so.0, libtss2-mu.so.0, libtss2-rc.so.0, libtss2-sys.so.1, libtss2-tctildr.so.0 |
| `util-linux-libs` | BSD-2-Clause  BSD-3-Clause  BSD-4-Clause-UC  GPL-2.0-only  GPL-2.0-or-later  GPL-3.0-or-later  ISC  LGPL-2.1-or-later  LicenseRef-PublicDomain | libblkid.so.1, libmount.so.1 |
| `wayland` | MIT | libwayland-client.so.0, libwayland-cursor.so.0 |
| `x264` | GPL-2.0-only | libx264.so.165 |
| `x265` | GPL-2.0-or-later | libx265.so.224 |
| `xvidcore` | GPL-2.0-only | libxvidcore.so.4 |
| `xz` | GPL  LGPL  custom | liblzma.so.5 |
| `zeromq` | MPL-2.0 | libzmq.so.5 |
| `zlib-ng-compat` | Zlib | libz.so.1 |
| `zstd` | BSD-3-Clause  GPL-2.0-only | libzstd.so.1 |

Все 134 пакета из `ldd`-списка (включая транзитивные библиотеки системных мультимедиа-пакетов) имеют свободные лицензии, допускающие использование с GPL-3.0-or-later: permissive и
Apache-2.0 совместимы с GPLv3 по FSF; LGPL/LGPL-2.1/LGPL-3.0-библиотеки
линкуются динамически и не распространяют копилефт на приложение;
`libgcc`/`libgomp`/`libstdc++` несут GCC Runtime Library Exception;
`dbus`, `e2fsprogs`, `freetype2`, `graphite2`, `libgcrypt`, `libgpg-error`,
`libidn2`, `libunistring`, `liburing`, `numactl`, `util-linux-libs`, `zstd`
имеют двойные/множественные лицензии, из которых применима совместимая
альтернатива, а системные библиотеки распространяются дистрибутивом
отдельно. `qt6-multimedia` подключается как QML-модуль `QtMultimedia`
(QuickView.qml) и разделяет лицензию Qt; собственных копий Qt-плагинов в
пакете нет. `hics-fm-media` динамически компонуется с системными ffmpeg,
poppler и libraw; поэтому они добавлены в `depends` PKGBUILD.

Границы и неоднозначности (не выдаются за окончательное юридическое
заключение):

- Транзитивные библиотеки системного ffmpeg включают пакеты с GPL-2.0-only
  в метаданных дистрибутива (`x264`, `xvidcore`). HICS-бинарники не
  содержат их в `NEEDED` и не распространяют их; лицензирование сборочного
  варианта ffmpeg и его кодеков относится к дистрибутиву. Если продукт
  когда-либо будет поставляться с встроенным ffmpeg/кодеками, требуется
  отдельная сверка.
- `libOpenCL.so.1` не входит в `NEEDED` HICS-бинарников напрямую (он
  транзитивен через системные мультимедиа-библиотеки). На стенде
  `ldconfig` разрешал его в `/opt/cuda/lib64/libOpenCL.so.1` (пакет `cuda`,
  LicenseRef-NVIDIA-CUDA) раньше `/usr/lib/libOpenCL.so.1` (пакет
  `ocl-icd`, BSD-2-Clause). HICS не поставляет OpenCL-загрузчик и не
  выбирает провайдера; при поставке пакета на системах с CUDA-загрузчиком
  выбор GPL-совместимого провайдера должен контролироваться упаковщиком.
  Это ограничение стенда, а не решение о совместимости.

## Воспроизводимая проверка

```sh
python3 -B scripts/check-licenses.py
python3 -B scripts/collect-notices.py --output /var/tmp/dpfm/notices.md
python3 -B scripts/test-license-inventory.py
python3 -B scripts/test-license-install.py <cmake> <build> <source> share
python3 -B scripts/test-supply.py
```

`check-licenses.py` проверяет: GPL-текст и SPDX продукта, совместимость
каждого SPDX-выражения, наличие первичных текстов шрифтов и вендорных
патчей, правила установки CMake, документирование всех `depends` и
полноту сгенерированного пакета уведомлений. `--staged DESTDIR`
проверяет реальный результат `cmake --install --component Licenses`.
`test-license-inventory.py` содержит положительные и отрицательные
контроли (запрещённая лицензия, удалённый текст шрифта, удалённое
правило установки, недокументированный системный пакет, пакет без файла
лицензии).

## Границы

- Проверка охватывает Cargo-граф на базе прохода, вендорные патчи,
  встроенные шрифты и объявленные системные зависимости. Она не заменяет
  юридическую оценку конкретных договорных условий и не проверяет
  лицензии транзитивных системных библиотек, не заявленных в PKGBUILD
  (они поставляются дистрибутивом отдельно).
- Проверка `cargo-deny` секции licenses закрывает SPDX-декларации, но не
  заменяет анализ системных библиотек и данных (шрифты, корневые
  сертификаты).
- Реальный PR с прогоном CI и подписанный релизный пакет остаются
  подтверждением поставки; локальный отчёт не является публикацией.

## История проверки

- 28.12.2026: добавлены установка `LICENSE`, текстов шрифтов и вендорных
  лицензий, генератор `THIRD_PARTY_NOTICES.md`, `LICENSE-APACHE` для
  расщеплённого upstream-ом suppaftp, `check-licenses.py` и тесты.
  База `5167a9b9`.
