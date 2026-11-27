# 29. Инженерные правила и процесс разработки

> Часть ТЗ «HICS Files». См. [README](README.md).
> Область: правила кода (Rust, QML), структура репозитория, тесты, git-процесс,
> зависимости, версионирование, локализация в процессе, инструменты, DoR/DoD.
> Зависит от: [CONVENTIONS](CONVENTIONS.md), [ARCH-SKELETON](ARCH-SKELETON.md),
> [04](04-architecture.md), [05](05-async-runtime.md), [19](19-performance.md),
> [25](25-roadmap.md).
> Влияет на: всё, что пишется руками, — то есть на весь код проекта.

## 1. Назначение и границы

Этот документ отвечает на вопрос «как здесь принято писать код и проводить
изменения». Он не описывает, **что** делает приложение (это
функциональные документы) и не обосновывает архитектуру (это
[04](04-architecture.md)). Он фиксирует только те правила, которых нет
в других документах, и на которые можно сослаться в ревью словом
«нарушает §4.3».

Правило, которого нет ни здесь, ни в другом документе ТЗ, — не правило.
Если при ревью возникает новое правило, оно (а) формулируется как
проверяемое, (б) попадает в этот документ в том же PR, (в) по возможности
получает автоматическую проверку.

### 1.1. Что здесь есть

| Блок | Что фиксируется |
|---|---|
| §3 | Структура репозитория: где что лежит, что куда класть нельзя |
| §4 | Rust: форматирование, линты, запреты, ошибки, именование, API, модули, async |
| §5 | QML: форматирование, порядок свойств, прагмы, делегаты, темизация |
| §6 | Комментарии и документация кода |
| §7 | Тесты: именование, расположение, фикстуры, детерминизм, property-тесты, бенчмарки |
| §8 | Git, коммиты, PR, ревью, блокеры merge |
| §9 | Политика зависимостей |
| §10 | Версионирование и релизы |
| §11 | Локализация как часть процесса, а не отдельная фаза |
| §12 | Инструменты разработчика и dev-скрипты |
| §13 | Definition of Ready и Definition of Done |
| §14 | Крайние случаи процесса |

### 1.2. Чего здесь нет

| Тема | Где искать | Почему не здесь |
|---|---|---|
| Правила оформления документов ТЗ | [CONVENTIONS](CONVENTIONS.md) | это про текст, а не про код |
| Имена крейтов, типов, QML-типов, D-Bus | [ARCH-SKELETON](ARCH-SKELETON.md) | единый источник имён |
| Границы слоёв и граф зависимостей | [04](04-architecture.md) §3.2 | архитектурное решение, не стиль |
| Пулы, таймауты, отмена, backpressure | [05](05-async-runtime.md) | там числа и обоснования |
| Бюджеты производительности | [19](19-performance.md) §4 | контракт по числам |
| Стратегия тестирования и матрица ФС | [22](22-testing-qa.md) | план QA, а не правила кода |
| Модель угроз, sandbox, права | [20](20-security.md) | безопасность — отдельный контракт |
| Порядок этапов и оценки | [25](25-roadmap.md) | планирование |
| Терминология продукта | [27](27-glossary.md) | глоссарий предметной области |

### 1.3. Приоритет правил при конфликте

| ID | Требование | Ур. |
|---|---|---|
| REQ-ENG-001 | При конфликте этого документа с функциональным документом ТЗ MUST действовать более строгое требование; конфликт MUST быть заведён как дефект в том же PR. | MUST |
| REQ-ENG-002 | Правило этого документа MUST NOT ослаблять ни один `MUST`/`MUST NOT` из [04](04-architecture.md), [05](05-async-runtime.md), [19](19-performance.md), [20](20-security.md). | MUST NOT |

## 2. Термины

| Термин | Значение |
|---|---|
| **Правило** | Проверяемое утверждение о коде или процессе. Непроверяемое — не правило, а пожелание. |
| **Гейт (gate)** | Автоматическая проверка в CI, без зелёного результата которой merge невозможен. |
| **Waiver** | Явное, ограниченное по времени исключение из правила, оформленное в коде или в конфиге линтера с ссылкой на issue. |
| **Библиотечный код** | Всё, что компилируется как `lib` (крейты `hics-fm-*`, кроме `-app` и `-cli`). |
| **Публичный крейт** | Крейт, объявленный публичным в [04](04-architecture.md) §3.3; на него распространяются гарантии SemVer. |
| **Горячий путь** | Код, исполняемый на каждый элемент/кадр/байт: листинг, `data()`, делегат, цикл копирования, сортировка. |
| **Bisectability** | Свойство истории: любой коммит в `main` собирается и проходит тесты. |
| **Trunk-based** | Модель ветвления: одна долгоживущая ветка `main`, остальные — короткоживущие. |
| **Conventional Commits** | Формат сообщения коммита `type(scope): description`. |
| **ADR-лайт** | Решение, зафиксированное абзацем в соответствующем документе ТЗ, без отдельного файла. |
| **DoR / DoD** | Definition of Ready / Definition of Done — критерии входа задачи в работу и её завершённости (§13). |

## 3. Структура репозитория

### 3.1. Полное дерево

```
hics-files/
├── Cargo.toml                     # workspace, resolver = "3", общие lints, профили
├── Cargo.lock                     # коммитится, единый для всего workspace
├── rust-toolchain.toml            # пин toolchain: 1.85.0 + rustfmt + clippy + llvm-tools
├── .rustfmt.toml                  # настройки форматирования (§4.1)
├── clippy.toml                    # пороги и списки для линтов (§4.2)
├── deny.toml                      # cargo-deny: advisories, bans, licenses, sources (§9)
├── .editorconfig                  # LF, UTF-8, indent 4 для QML/Rust, 2 для TOML/YAML
├── .gitattributes                 # -text для бинарных фикстур, eol=lf для всего текста
├── .gitignore                     # target/, build/, *.qmlc, compile_commands.json
├── qmlformat.ini                  # настройки qmlformat: отступ 4, ширина 100
├── CMakeLists.txt                 # внешний драйвер сборки: Qt, qmllint, lrelease, install
├── Justfile                       # dev-рецепты (§12.4)
├── CODEOWNERS                     # владельцы областей → обязательные ревьюеры (§8.4)
├── CHANGELOG.md                   # Keep a Changelog, английский (§10.3)
├── LICENSE                        # GPL-3.0-or-later (для приложения; см. §15)
├── README.md                      # как собрать и запустить (не дублирует docs/spec)
├── .gitlab-ci.yml                 # все гейты (§8.6), stages: lint → build → test → bench → pkg
│
├── crates/
│   ├── hics-fm-core/
│   │   ├── Cargo.toml
│   │   ├── src/
│   │   │   ├── lib.rs             # #![deny(missing_docs)], реэкспорты
│   │   │   ├── entry.rs           # EntryId, DirGeneration, EntryIndex
│   │   │   ├── name.rs            # EntryName (байты, не String)
│   │   │   ├── uri.rs             # Uri, разбор/сборка, нормализация
│   │   │   ├── sort.rs            # SortKey, natural sort, компараторы
│   │   │   ├── selection.rs       # Selection, range-выделение, якорь
│   │   │   └── nav.rs             # NavigationStack, история
│   │   └── benches/
│   │       └── sort.rs            # микробенчмарк компаратора
│   ├── hics-fm-vfs/
│   │   ├── src/
│   │   │   ├── lib.rs
│   │   │   ├── backend.rs         # trait VfsBackend, VfsCapabilities
│   │   │   ├── dir.rs             # DirStream, DirEntry, батчи
│   │   │   ├── error.rs           # VfsError (ARCH-SKELETON §F)
│   │   │   ├── registry.rs        # реестр бэкендов
│   │   │   ├── mount.rs           # таблица монтирований, кэш
│   │   │   └── watch.rs           # Watcher, события
│   │   └── tests/
│   │       └── backend_contract.rs # контракт-тесты для любого бэкенда
│   ├── hics-fm-backend-local/
│   │   ├── src/
│   │   │   ├── lib.rs
│   │   │   ├── backend.rs
│   │   │   ├── sys/               # единственное место, где разрешён unsafe
│   │   │   │   ├── mod.rs
│   │   │   │   ├── getdents.rs
│   │   │   │   ├── statx.rs
│   │   │   │   ├── openat.rs
│   │   │   │   └── uring.rs
│   │   │   └── meta.rs
│   │   └── tests/
│   ├── hics-fm-backend-gvfs/
│   │   └── src/{lib.rs, backend.rs, dbus.rs, error.rs}
│   ├── hics-fm-backend-kio/
│   │   └── src/{lib.rs, backend.rs, worker.rs}
│   ├── hics-fm-backend-archive/
│   │   └── src/{lib.rs, backend.rs, detect.rs, encoding.rs, extract.rs}
│   ├── hics-fm-backend-search/
│   │   └── src/{lib.rs, backend.rs, query.rs}
│   ├── hics-fm-ops/
│   │   ├── src/
│   │   │   ├── lib.rs
│   │   │   ├── engine.rs          # OperationEngine
│   │   │   ├── job.rs             # Job, JobHandle, Progress
│   │   │   ├── copy/{mod.rs, plan.rs, batch.rs, reflink.rs, sparse.rs}
│   │   │   ├── conflict.rs        # ConflictPolicy
│   │   │   ├── undo/{mod.rs, journal.rs, restore.rs}
│   │   │   └── error.rs
│   │   ├── benches/
│   │   │   └── copy.rs
│   │   └── tests/
│   │       ├── copy_matrix.rs
│   │       └── cancel.rs
│   ├── hics-fm-meta/
│   │   └── src/{lib.rs, mime.rs, icon.rs, xattr.rs, acl.rs, thumbnail.rs, ffi/}
│   ├── hics-fm-index/
│   │   └── src/{lib.rs, schema.rs, writer.rs, reader.rs, extract.rs, query.rs}
│   ├── hics-fm-config/
│   │   └── src/{lib.rs, settings.rs, view_props.rs, migrate.rs, error.rs}
│   ├── hics-fm-trash/
│   │   └── src/{lib.rs, spec.rs, info.rs, restore.rs}
│   ├── hics-fm-qt/
│   │   ├── build.rs               # cxx-qt-build
│   │   ├── cpp/
│   │   │   ├── folder_model_shim.h
│   │   │   ├── folder_model_shim.cpp
│   │   │   └── registration.cpp
│   │   └── src/
│   │       ├── lib.rs             # #[cxx_qt::bridge], register_qml_types
│   │       ├── model.rs           # FolderModelCore, RowSnapshot
│   │       ├── controller.rs      # AppController
│   │       ├── selection.rs       # SelectionController
│   │       └── image_provider.rs  # QQuickImageProvider для иконок/миниатюр
│   ├── hics-fm-app/
│   │   └── src/{main.rs, wiring.rs, lifecycle.rs, signals.rs, diagnose.rs}
│   ├── hics-fm-cli/
│   │   └── src/{main.rs, args.rs, output.rs, bench.rs}
│   └── hics-fm-testkit/
│       └── src/{lib.rs, fake_vfs.rs, tree_gen.rs, fault.rs, clock.rs, spawner.rs}
│
├── qml/
│   └── Hics/Files/
│       ├── qmldir
│       ├── HicsFileManager.qml
│       ├── Theme.qml              # pragma Singleton, только токены
│       ├── views/{FolderView.qml, IconsView.qml, DetailsView.qml,
│       │          TreeView.qml, MillerColumns.qml, GalleryView.qml}
│       ├── delegates/{EntryDelegate.qml, DetailsRow.qml, ColumnCell.qml}
│       ├── panels/{Sidebar.qml, InfoPanel.qml, PathBar.qml, StatusBar.qml}
│       ├── dialogs/{ProgressDialog.qml, ConflictDialog.qml, PropertiesDialog.qml}
│       ├── actions/{ActionRegistry.qml, ContextMenu.qml}
│       └── widgets/{Icon.qml, ElidedText.qml, Spinner.qml, Badge.qml}
│
├── data/
│   ├── org.hics.Files.desktop
│   ├── org.hics.Files.metainfo.xml
│   ├── org.hics.Files.service
│   ├── dbus/{org.hics.Files.Manager1.xml, org.hics.Files.Window1.xml}
│   ├── icons/                     # символические иконки, SVG 16/22/24
│   └── schemas/                   # документированные ключи конфига (JSON Schema)
│
├── i18n/
│   ├── hics-files_ru.ts
│   ├── hics-files_de.ts
│   ├── hics-files_zh_CN.ts
│   └── glossary.md                # как переводить термины (27-glossary)
│
├── tests/
│   ├── fixtures/                  # маленькие детерминированные деревья, в git
│   ├── list_smoke.rs              # сквозной: CLI → VFS → вывод
│   ├── fs_matrix.rs               # ext4/btrfs/xfs/tmpfs/vfat (через env)
│   ├── contract.rs                # контракт-тесты бэкендов на FakeVfs
│   ├── qt_smoke.rs                # поднимает QML-движок headless
│   ├── qml/                       # qmltestrunner, тема Hics.Test (22-testing-qa)
│   ├── keyboard/                  # карта клавиш из 14-keyboard.md
│   └── ui/                        # харнесс AT-SPI2 + скриншоты (LFS)
│
├── benches/
│   ├── list_100k.rs
│   ├── copy_small.rs
│   ├── scroll_frame.rs
│   ├── search_1m.rs
│   └── external/                  # hyperfine-сценарии против cp/rsync/tar
│
├── fuzz/                          # отдельный cargo-проект, исключён из workspace
│   ├── Cargo.toml
│   └── fuzz_targets/{uri_parse.rs, archive_names.rs, trashinfo.rs, mime_magic.rs}
│
├── packaging/
│   ├── deb/{control.in, rules}
│   ├── rpm/hics-fm.spec
│   ├── flatpak/{org.hics.Files.yml, org.hics.Files.metainfo.xml}
│   └── README.md
│
├── scripts/
│   ├── hooks/{pre-commit, commit-msg}
│   ├── check-req-ids.sh           # дубли REQ-* и ссылки на несуществующие
│   ├── check-i18n.sh              # строки без qsTr, diff .ts
│   ├── check-deps-graph.sh        # правила D1–D7 из 04 §3.2
│   ├── check-unsafe.sh            # блоки без // SAFETY:
│   ├── check-allow.sh             # #[allow] без обоснования
│   ├── check-todos.sh             # TODO/FIXME без issue
│   ├── check-commented-code.sh    # закомментированный код
│   ├── check-test-names.sh        # имена тестов-утверждений
│   ├── check-mod-depth.sh         # mod.rs и глубина модулей
│   ├── check-file-size.sh         # файлы > 1 000 строк
│   ├── check-workspace.sh         # edition/msrv/метаданные крейтов
│   ├── check-tools.sh             # версии инструментов
│   ├── check-qml-order.sh         # порядок свойств в QML
│   ├── check-qml-console.sh       # console.* в горячем пути
│   ├── check-qml-magic.sh         # числа и цвета вне Theme
│   ├── count-bindings.sh          # биндинги в делегате
│   └── bench-compare.sh           # baseline vs PR, порог 15 %
│
└── docs/
    └── spec/                      # этот комплект документов; код здесь запрещён
```

### 3.2. Директории: назначение и запреты

| Директория | Что внутри | Запрещено | Проверка |
|---|---|---|---|
| `crates/` | ровно те крейты, что перечислены в [ARCH-SKELETON](ARCH-SKELETON.md) §A | новый крейт без правки ARCH-SKELETON и [04](04-architecture.md); код вне крейтов | `check-deps-graph.sh`, ревью |
| `crates/*/src/sys/` | `unsafe`-обёртки syscall'ов, только `backend-local` | `unsafe` в любом другом месте, кроме `hics-fm-qt` (генерируется `cxx`) | `check-unsafe.sh`, `cargo geiger` |
| `crates/*/benches/` | микробенчмарки одного крейта | тяжёлые фикстуры в git; сеть; `sleep` | `cargo bench --no-run` |
| `qml/` | только `.qml`, `.js`, `qmldir` | Rust, C++, `.ui`, встроенные ресурсы `qrc` из крейтов | `find qml -type f` в гейте |
| `data/` | `.desktop`, `.service`, D-Bus `.xml`, иконки, схемы конфига | код, скрипты, устанавливаемые хуки | ревью, `desktop-file-validate` |
| `i18n/` | `.ts`, глоссарий перевода | правки `.ts` руками вместо `lupdate`+`lrelease` цикла | `check-i18n.sh` |
| `tests/` | межкрейтовые интеграционные тесты, фикстуры | юнит-тесты (они рядом с кодом); тесты, зависящие от `$HOME` пользователя | `cargo nextest run --tests` |
| `benches/` | сквозные бенчмарки против бюджетов [19](19-performance.md) | измерения без `Throughput`/единиц; ассерты по абсолютному времени без baseline | `bench` job на выделенном runner'е |
| `fuzz/` | цели `cargo-fuzz`, корпус | включение в workspace `members`; фаззинг с сетью | `cargo fuzz build` |
| `packaging/` | метаданные упаковки | скрипты, меняющие систему разработчика (`postinst`, лезущие в `$HOME`) | ревью, сборка пакета в контейнере |
| `scripts/` | проверки и dev-утилиты на shell/Python | бизнес-логика приложения; секреты | shellcheck в гейте |
| `docs/spec/` | документы ТЗ | код, бенчмарки, скриншоты > 200 КиБ | ревью |
| корень | `Cargo.toml`, `CMakeLists.txt`, линт-конфиги, `Justfile`, `LICENSE` | `src/` в корне; второй workspace; `target/` в git | `.gitignore` + ревью |

### 3.3. Требования к раскладке

| ID | Требование | Ур. | Почему | Проверка |
|---|---|---|---|---|
| REQ-ENG-003 | Новый крейт MUST появляться только вместе с правкой [ARCH-SKELETON](ARCH-SKELETON.md) §A и [04](04-architecture.md) §3.3 в том же PR. | MUST | иначе граф зависимостей расходится с ТЗ | ревью + `check-deps-graph.sh` |
| REQ-ENG-004 | `Cargo.lock` MUST быть в репозитории и MUST обновляться в PR, который меняет зависимости. | MUST | воспроизводимость сборки | `git diff --exit-code Cargo.lock` после `--locked` сборки |
| REQ-ENG-005 | Все крейты MUST использовать `edition = "2024"` и общий `[workspace.package]` для `version`, `license`, `rust-version`, `repository`. | MUST | единый MSRV и метаданные | `cargo metadata` + `check-workspace.sh` |
| REQ-ENG-006 | `unsafe` MUST находиться только в `crates/hics-fm-backend-local/src/sys/`, `crates/hics-fm-meta/src/ffi/` и в коде, сгенерированном `cxx`/`cxx-qt`; в остальных крейтах `unsafe` MUST NOT появляться. | MUST | локализация риска ([04](04-architecture.md) §3.8) | `check-unsafe.sh`, `cargo geiger` |
| REQ-ENG-007 | QML MUST NOT появляться внутри `crates/` (ни как строка, ни как `include_str!`, ни как `qrc`). | MUST NOT | один источник QML — `qml/`, иначе ломается `qmllint` и горячая перезагрузка | `grep -r "\.qml" crates/` в гейте |
| REQ-ENG-008 | Файлы больше 1 000 строк SHOULD разбиваться по ответственности; файл больше 1 500 строк — дефект ревью. | SHOULD | навигация и конфликты слияния | `scripts/check-file-size.sh` |
| REQ-ENG-009 | Секреты, токены, приватные ключи и абсолютные пути разработчика MUST NOT попадать в репозиторий, фикстуры и логи. | MUST NOT | утечка и невоспроизводимость | `gitleaks` в гейте |
| REQ-ENG-010 | Фикстуры в `tests/fixtures/` MUST быть детерминированными; данные больше 64 КиБ MUST генерироваться `hics-fm-testkit::TreeGen` по seed ([22](22-testing-qa.md) REQ-TEST-007), а не храниться в git. | MUST | размер репозитория, воспроизводимость | ревью + `du -sh tests/fixtures` в гейте |
| REQ-ENG-011 | `fuzz/` MUST быть исключён из workspace (`[workspace] exclude`) и собираться отдельной командой. | MUST | `cargo-fuzz` требует своего профиля | `cargo metadata` |
| REQ-ENG-012 | `packaging/` MUST NOT содержать скриптов, изменяющих файлы вне `$DESTDIR` при сборке пакета. | MUST NOT | воспроизводимость и безопасность поставки | `rpmlint`/`lintian` в гейте |

## 4. Rust: стиль и правила

### 4.1. Toolchain и форматирование

`rust-toolchain.toml` фиксирует версию. Обновление MSRV — отдельный PR,
не «попутно».

```toml
[toolchain]
channel = "1.85.0"
components = ["rustfmt", "clippy", "llvm-tools", "rust-src"]
targets = ["x86_64-unknown-linux-gnu"]
profile = "minimal"
```

`.rustfmt.toml`:

```toml
edition = "2024"
max_width = 100
use_small_heuristics = "Max"
import_granularity = "Module"
newline_style = "Unix"
reorder_imports = true
reorder_modules = true
match_block_trailing_comma = true
format_code_in_doc_comments = true
format_macro_matchers = true
```

| Опция | Значение | Почему |
|---|---|---|
| `max_width` | 100 | 80 ломает длинные сигнатуры с `impl Trait` и пути `crate::vfs::backend::…`; 120 ухудшает диффы при side-by-side ревью |
| `use_small_heuristics` | `Max` | при 100 колонках «мелкие» конструкции (`fn`, `struct`, вызовы) должны оставаться в одну строку, иначе формат раздувает дифф |
| `import_granularity` | `Module` | один `use` на модуль: `use std::{fs, io};` вместо пяти строк; меньше конфликтов при слиянии |
| `format_code_in_doc_comments` | `true` | примеры в `///` не расходятся с кодом |
| `format_macro_matchers` | `true` | макросы читаются одинаково во всех крейтах |

**Оговорка про unstable-опции.** Три опции из списка
(`import_granularity`, `format_code_in_doc_comments`, `format_macro_matchers`)
в rustfmt помечены как unstable и применяются только nightly-сборкой
rustfmt; на stable они молча игнорируются. Поэтому в CI два job'а:
`fmt` (`cargo fmt --check` на stable — проверяет остальные опции) и
`fmt-nightly` (`cargo +nightly fmt --check` — проверяет и эти три). Nightly
здесь используется **только для форматирования** и не влияет на артефакт
сборки; это единственное разрешённое применение nightly в проекте.
Если `fmt-nightly` окажется источником нестабильности CI, опции убираются
по одной, а не заменяются на «форматируем как получится».

| ID | Требование | Ур. | Почему | Проверка |
|---|---|---|---|---|
| REQ-ENG-013 | Весь Rust-код MUST быть отформатирован `rustfmt` с `.rustfmt.toml` из корня; ручное выравнивание запрещено. | MUST | диффы без шума | job `fmt` |
| REQ-ENG-014 | `rustfmt` MUST NOT отключаться на файл (`#[rustfmt::skip]` на модуль); точечный `#[rustfmt::skip]` на выражение допустим только для таблиц/матриц с комментарием. | MUST NOT | иначе файл выпадает из единого стиля | `grep -r "rustfmt::skip"` |
| REQ-ENG-015 | Nightly MUST использоваться только в job'е `fmt-nightly`; ни один артефакт сборки MUST NOT зависеть от nightly. | MUST NOT | нестабильность инструментов | `cargo build --locked` на stable 1.85 |
| REQ-ENG-016 | Порядок элементов в файле SHOULD быть: `//!` модуля, `use`, `const`/`static`, типы, `impl`, свободные функции, `#[cfg(test)] mod tests`. | SHOULD | предсказуемая навигация | ревью |

### 4.2. Clippy

Команда гейта:

```bash
cargo clippy --workspace --all-targets --all-features -- -D warnings
```

Уровни задаются не флагами командной строки, а таблицей
`[workspace.lints.clippy]` в корневом `Cargo.toml` — так политика линтов
видна в репозитории, а не в YAML CI, и применяется одинаково локально и в CI:

```toml
[workspace.lints.clippy]
# группа целиком
all = { level = "deny", priority = -1 }

# Отдельные линты — поимённо, независимо от того, в какой группе они живут:
# это защищает от «переезда» линта между группами при обновлении clippy.
cast_possible_truncation = "deny"   # потеря данных при сужении (§4.3)
cast_sign_loss           = "deny"   # отрицательное → беззнаковое
ptr_arg                  = "deny"   # &String/&Vec вместо &str/&[T]
exhaustive_enums         = "deny"   # публичный enum без #[non_exhaustive]
exhaustive_structs       = "deny"
unwrap_used              = "deny"   # REQ-ENG-021
expect_used              = "deny"
panic                    = "deny"
todo                     = "deny"
unimplemented            = "deny"
print_stdout             = "deny"   # ломает CLI --json и стоит денег в цикле
print_stderr             = "deny"
indexing_slicing         = "warn"   # REQ-ENG-046: [] → паника
```

Дополнительно в CI собираются две конфигурации: `--no-default-features`
(минимальная сборка, проверка D7 из [04](04-architecture.md)) и
`--all-features` (все опциональные бэкенды).

Группы линтов:

| Группа | Решение | Обоснование |
|---|---|---|
| `clippy::all` (correctness, suspicious, style, complexity, perf) | deny | базовый уровень; всё, что здесь, — либо баг, либо шум в ревью |
| `clippy::pedantic` | поимённо, а не группой | группа меняется между версиями toolchain и ломает сборку без нашего участия; отобранные линты поднимают качество API |
| `clippy::nursery` | не используется | нестабильны, ломают сборку при обновлении toolchain |
| `clippy::restriction` | не используется целиком; нужные линты включаются поимённо | группа содержит взаимоисключающие линты |

Линты, которые либо разрешены явно, либо осознанно не включаются:

| Линт | Решение | Почему | Где действует |
|---|---|---|---|
| `module_name_repetitions` | `allow` | `vfs::VfsError` и `ops::OpsError` читаются лучше, чем `vfs::Error`; это осознанное решение [ARCH-SKELETON](ARCH-SKELETON.md) §F | везде (workspace) |
| `must_use_candidate` | не включаем | требует `#[must_use]` на каждом геттере и создаёт шум; `#[must_use]` ставится осознанно по §4.6 | — |
| `missing_errors_doc` | не включаем | заменён правилом §6 (REQ-ENG-098): раздел `# Errors` обязателен только для публичных крейтов | — |
| `cast_precision_loss` | `allow` локально | в модуле прогресса `f64` достаточно; локальный allow, а не workspace, чтобы не открыть дверь приведениям в горячем пути (§4.3) | `hics-fm-ops/src/progress.rs` |
| `too_many_lines` | `allow` локально | отдельные функции разбора (MIME, archive) длиннее 100 строк по существу; вынос дробит таблицу на части | поимённо, с комментарием |

Правило: `allow` в `[workspace.lints.clippy]` — только те, что действуют на
весь проект; всё остальное — локально, рядом с местом нарушения.

| ID | Требование | Ур. | Почему | Проверка |
|---|---|---|---|---|
| REQ-ENG-017 | `clippy` MUST запускаться с `-D warnings` на весь workspace, включая тесты и бенчмарки. | MUST | иначе предупреждения накапливаются и перестают читаться | job `clippy` |
| REQ-ENG-018 | `#[allow(...)]` MUST сопровождаться комментарием с причиной и ссылкой на issue, если это waiver. | MUST | «глушение» линта без причины — скрытый дефект | `check-allow.sh` |
| REQ-ENG-019 | Глобальные `allow` MUST быть только в `[workspace.lints]` и только из таблицы выше; локальные — в месте нарушения. | MUST | один источник политики | ревью + `check-allow.sh` |
| REQ-ENG-020 | Новый глобальный `allow` MUST добавляться в эту таблицу в том же PR. | MUST | документ и код не расходятся | ревью |

Пример корректного waiver'а:

```rust
// Парсер MIME-кеша по формату shared-mime-info 0.22: таблица переходов
// в одном месте читается лучше, чем 6 функций по 15 строк.
// waiver: слишком длинная функция, дробление ухудшает проверяемость.
#[allow(clippy::too_many_lines)]
fn parse_mime_cache(buf: &[u8]) -> Result<MimeCache, MimeCacheError> { /* … */ }
```

### 4.3. Запреты

| ID | Запрет | Ур. | Почему | Проверка |
|---|---|---|---|---|
| REQ-ENG-021 | `unwrap()`/`expect()` MUST NOT в библиотечном коде; допустимы в `#[cfg(test)]`, в `benches/`, `fuzz/` и в `main.rs` для инвариантов старта (с сообщением). | MUST NOT | паника в библиотеке = падение приложения на чужом вводе ([04](04-architecture.md) §3.7) | `#![deny(clippy::unwrap_used, clippy::expect_used)]` в каждом `lib.rs` |
| REQ-ENG-022 | `panic!`/`unreachable!`/`todo!`/`unimplemented!` MUST NOT в библиотечном коде; `unreachable!` допустим только при доказанном инварианте с комментарием. | MUST NOT | то же; `todo!` в проде — недоделанная ветка | `#![deny(clippy::panic, clippy::todo, clippy::unimplemented)]` |
| REQ-ENG-023 | `unsafe` MUST NOT появляться без блока `// SAFETY:` с перечислением инвариантов, ссылок на man-страницу и обоснования, почему безопасная альтернатива не подходит. | MUST NOT | недокументированный `unsafe` невозможно ревьюить | `check-unsafe.sh` (ищет `unsafe {` без предшествующего `// SAFETY:`) |
| REQ-ENG-024 | `#[allow(...)]` MUST NOT ставиться без комментария-обоснования. | MUST NOT | дубль правила §4.2 — без причины allow неотличим от признания долга | `check-allow.sh` |
| REQ-ENG-025 | `clone()` в горячем пути MUST NOT появляться без замера: комментарий `// PERF:` с номером бенчмарка либо ссылкой на замер в PR. | MUST NOT | клонирование строк/векторов на элемент — главный источник регрессий ([19](19-performance.md) §5) | ревью + бенчмарк горячего пути (`bench-compare.sh`) |
| REQ-ENG-026 | `String` MUST NOT использоваться там, где достаточно `&str` (параметры) или `SmolStr`/байтового типа (хранение имён). | MUST NOT | аллокация на каждый элемент каталога | ревью + бенчмарк листинга |
| REQ-ENG-027 | `Arc<Mutex<T>>` MUST NOT использоваться без обоснования: сначала рассматриваются канал, `RwLock`, владение по значению, `&self` + неизменяемое состояние. | MUST NOT | блокировки в горячем пути и риск дедлока | ревью, `clippy::mutex_atomic`/`mutex_integer` |
| REQ-ENG-028 | `as`-приведения с сужением (`u64 as u32`, `usize as u16`, `f64 as u8`) MUST NOT применяться; только `TryFrom`/`u32::try_from`. | MUST NOT | тихая потеря данных в размерах и смещениях | `clippy::cast_possible_truncation` = deny |
| REQ-ENG-029 | `dbg!`, `println!`, `eprintln!` MUST NOT в коде приложения; только `tracing` с полями. Исключение — `hics-fm-cli`, где stdout является контрактом. | MUST NOT | вывод в stdout ломает JSON-режим и производительность | `clippy::print_stdout`/`print_stderr` (deny в lib-крейтах) |
| REQ-ENG-030 | `std::mem::forget`, `ManuallyDrop` вне `sys/`, `Box::leak` MUST NOT использоваться. | MUST NOT | утечки и неявное владение | ревью + `cargo geiger` |
| REQ-ENG-031 | `Command::new("sh").arg("-c")` и любая shell-интерполяция MUST NOT использоваться; аргументы передаются массивом. | MUST NOT | инъекция через имена файлов ([20](20-security.md)) | `clippy::disallowed_methods` в `clippy.toml` |
| REQ-ENG-032 | `let _ = expr;` MUST NOT применяться к `Result`/`Option`, если ошибка имеет значение; отбрасывание MUST быть явным (`if let Err(e) = … { warn! }` или `.ok()` с комментарием). | MUST NOT | «проглатывание» ошибок — источник тихих отказов | `clippy::let_underscore_must_use` |
| REQ-ENG-033 | `thread::sleep` MUST NOT использоваться нигде — ни в приложении, ни в тестах (в тестах — событие, канал или `pause`-таймер, §7.3). | MUST NOT | блокирует поток пула | `clippy::disallowed_methods` |
| REQ-ENG-034 | Относительные пути, разрешаемые от CWD, MUST NOT использоваться в ядре (кроме CLI, где CWD — часть контракта). | MUST NOT | [ARCH-SKELETON](ARCH-SKELETON.md) §I, гонки с `chdir` | `clippy::disallowed_methods` на `Path::new`/`fs::*` со строкой без `/` |

Фрагменты `clippy.toml`:

```toml
disallowed-methods = [
  { path = "std::process::Command::new", reason = "только через ops::spawn с массивом аргументов" },
  { path = "std::thread::sleep",        reason = "в проде — таймеры tokio; в тестах — time::pause" },
  { path = "std::env::var",             reason = "только hics-fm-config читает окружение" },
]
disallowed-types = [
  { path = "std::sync::Mutex", reason = "parking_lot::Mutex: без poisoning (REQ-ASY-027)" },
]
too-many-arguments-threshold = 7
type-complexity-threshold = 250
```

### 4.4. Обработка ошибок

| Слой | Тип ошибки | Крейт | Что нельзя |
|---|---|---|---|
| Домен | `CoreError` | `hics-fm-core` | I/O, `std::io::Error` |
| VFS | `VfsError` ([ARCH-SKELETON](ARCH-SKELETON.md) §F) | `hics-fm-vfs` | текст для пользователя |
| Операции | `OpsError` | `hics-fm-ops` | паника на частичном отказе |
| UI-граница | `UiError` | `hics-fm-qt` | утечка внутренних типов в QML |
| Бинарь | `anyhow::Error` | `hics-fm-app`, `hics-fm-cli` | `anyhow` в библиотеках |

| ID | Требование | Ур. | Почему | Проверка |
|---|---|---|---|---|
| REQ-ENG-035 | Библиотечные крейты MUST использовать `thiserror`; `anyhow` MUST NOT появляться в `Cargo.toml` библиотечных крейтов. | MUST | типизированные ошибки нужны для UI-логики и тестов | `check-deps-graph.sh` (anyhow в `[dependencies]` lib-крейта = ошибка) |
| REQ-ENG-036 | `anyhow` MAY использоваться в `hics-fm-app`, `hics-fm-cli`, тестах, бенчмарках и примерах. | MAY | там не нужна машиночитаемая обработка | ревью |
| REQ-ENG-037 | Обёртка чужой ошибки MUST сохранять источник через `#[source]` или `#[from]`, а не превращать его в строку. | MUST | без цепочки `source()` диагностика бесполезна | ревью + тест `error_source_chain_preserved` |
| REQ-ENG-038 | Сообщения об ошибках в коде MUST быть на английском; локализация — только в UI по коду ошибки. | MUST | один текст — один смысл; перевод не должен ломать grep | ревью: кириллица в `#[error("…")]` = дефект |
| REQ-ENG-039 | Контекст MUST добавляться типизированно: поля варианта (`uri`, `op`, `path`) плюс `#[source]`; `.context()` из `anyhow` допустим только в бинарях. | MUST | контекст должен быть доступен программно | ревью |
| REQ-ENG-040 | Каждый вариант ошибки MUST отображаться в `UiError` с кодом и действием; `_ =>` в маппинге MUST NOT скрывать новые варианты. | MUST | новый вариант не должен «теряться» в UI | тест `all_error_variants_mapped` (exhaustive `match`) |
| REQ-ENG-041 | `enum`'ы ошибок MUST быть `#[non_exhaustive]` для публичных крейтов. | MUST | добавление варианта не должно ломать API | `clippy::exhaustive_enums` = deny в публичных крейтах |
| REQ-ENG-042 | Ошибка MUST NOT теряться при отмене: отмена — отдельный вариант (`Cancelled`), а не `Io`. | MUST NOT | UI различает «не удалось» и «отменили» | тест `cancel_maps_to_cancelled` |

```rust
// плохо: источник потерян, текст не разбирается программно, кириллица в коде
pub fn open(uri: &Uri) -> Result<File, String> {
    std::fs::File::open(uri.path()).map_err(|e| format!("не удалось открыть: {e}"))
}

// хорошо: типизировано, источник сохранён, контекст в полях
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum VfsError {
    #[error("i/o error")]
    Io {
        #[source]
        source: std::io::Error,
        uri: Option<Uri>,
    },
    #[error("permission denied: {uri}")]
    PermissionDenied { uri: Uri },
}
```

### 4.5. Именование

| Сущность | Стиль | Пример | Антипример |
|---|---|---|---|
| Тип, трейт, enum | `UpperCamelCase` | `EntryMeta`, `VfsBackend` | `entry_meta` |
| Функция, метод, поле | `snake_case` | `open_dir`, `size_hint` | `openDir` |
| Константа, `static` | `SCREAMING_SNAKE_CASE` | `MAX_BATCH_ENTRIES` | `maxBatch` |
| Локальная переменная | короткая, по смыслу | `n`, `uri`, `row` | `data2`, `tmp` |
| Lifetime | короткая, описательная | `'a`, `'src`, `'dir` | `'static1` |
| Модуль, файл | `snake_case` | `view_props.rs` | `ViewProps.rs` |
| Тест | предложение-утверждение | `copy_preserves_sparse_holes` | `test_copy_1` |
| Cargo feature | `kebab-case` | `io-uring`, `fanotify` | `io_uring` |
| Переменная окружения | `HICS_FM_*` | `HICS_FM_LOG` | `HICS_LOG` |
| QML-тип | `PascalCase`, файл = тип | `FolderView.qml` | `folderView.qml` |
| QML-сигнал | `camelCase`, глагол в прошедшем | `signal entryActivated(int row)` | `signal entry_activated` |
| QML-обработчик сигнала | `on` + имя сигнала | `onEntryActivated: { … }` | `onEntryActivatedSignal` |

Префиксы и суффиксы:

| Форма | Значение | Пример |
|---|---|---|
| `try_*` | может вернуть «не вышло» без ошибки-исключения | `try_lock`, `try_parse` |
| `into_*` | потребляет `self`, возвращает другое владение | `into_path`, `into_inner` |
| `as_*` | дешёвое заимствование, без аллокации | `as_str`, `as_bytes`, `as_index` |
| `to_*` | создаёт новое значение (аллокация/копия) | `to_string`, `to_uri` |
| `is_*` / `has_*` | предикат | `is_hidden`, `has_xattr` |
| `with_*` | конструктор с параметром / builder-шаг | `with_capacity`, `with_root` |
| `*_mut` | мутирующий доступ | `entries_mut` |
| `_unchecked` | нарушает инвариант при неверном входе; `unsafe` | `get_unchecked` |

| ID | Требование | Ур. | Почему | Проверка |
|---|---|---|---|---|
| REQ-ENG-043 | Имена MUST следовать таблицам §4.5; `as_` MUST NOT аллоцировать, `into_` MUST NOT брать `&self`. | MUST | имена — часть контракта, по ним пишут код без чтения тела | `clippy::wrong_self_convention` |
| REQ-ENG-044 | Аббревиатуры в именах MUST писаться как слова: `uri`, `http`, `mime`, `dir_id`; `URI`/`MIME` в `UpperCamelCase` — `Uri`, `Mime`. | MUST | поиск по коду и совместимость с [ARCH-SKELETON](ARCH-SKELETON.md) | ревью |
| REQ-ENG-045 | Тесты MUST называться утверждением о поведении, а не номером; имя MUST читаться как предложение. | MUST | упавший тест сам объясняет, что сломалось | ревью, `check-test-names.sh` (запрет `test_`, номеров) |
| REQ-ENG-046 | Для обхода коллекции MUST предпочитаться итераторы; индексация допустима только там, где границы доказаны локально (`debug_assert!` + `get`). | MUST | `[]` — паника; итераторы — оптимизация bounds check | `clippy::indexing_slicing` = warn |
| REQ-ENG-047 | `dyn Trait` MUST использоваться на границах слоёв (реестры, бэкенды, плагины); `impl Trait` — внутри слоя, где тип известен статически. | MUST | `dyn` даёт расширяемость, `impl` — мономорфизацию и скорость | ревью |
| REQ-ENG-048 | Публичные функции, принимающие строку/путь, MUST принимать `&str`, `&Path`, `impl AsRef<Path>` — но не `String`/`PathBuf`. | MUST | вызывающий не должен отдавать владение | `clippy::ptr_arg` |

### 4.6. Публичный API

| ID | Требование | Ур. | Почему | Проверка |
|---|---|---|---|---|
| REQ-ENG-049 | Каждый публичный крейт MUST иметь `#![deny(missing_docs)]` и `#![deny(rustdoc::broken_intra_doc_links)]`. | MUST | API без документации не существует ([04](04-architecture.md) REQ-ARC-003) | `cargo doc --no-deps` с `RUSTDOCFLAGS="-D warnings"` |
| REQ-ENG-050 | Публичные `enum` и структуры конфигурации MUST быть `#[non_exhaustive]`. | MUST | добавление варианта не должно ломать SemVer | `clippy::exhaustive_enums`, `exhaustive_structs` |
| REQ-ENG-051 | Функции, чей результат нельзя игнорировать (`open`, `spawn`, `write_all`), MUST быть `#[must_use]`. | MUST | игнорирование результата — тихая ошибка | `clippy::must_use_candidate` отключён, значит ревью + пример в doc |
| REQ-ENG-052 | Публичный элемент MUST иметь doc-комментарий с примером, который компилируется и запускается в `cargo test --doc`. | MUST | пример — единственная документация, которая не устаревает молча | job `test-doc` |
| REQ-ENG-053 | Экспериментальный API MUST жить в модуле `unstable` (или быть `#[doc(hidden)]`) и MUST быть включён feature-флагом `unstable`. | MUST | обещание стабильности не даётся случайно ([24](24-api-for-hics.md) REQ-API-060) | `cargo doc` + ревью |
| REQ-ENG-054 | `pub` MUST NOT использоваться по умолчанию: видимость начинается с `pub(crate)` и расширяется осознанно. | MUST NOT | меньше поверхности — меньше обещаний | ревью + дифф `cargo public-api` |
| REQ-ENG-055 | Изменение публичного API MUST быть видно в PR как дифф `cargo public-api`. | MUST | случайные breaking changes | job `public-api` (diff против `main`) |

### 4.7. Модули

| ID | Требование | Ур. | Почему | Проверка |
|---|---|---|---|---|
| REQ-ENG-056 | `mod.rs` MUST NOT использоваться; модуль — `name.rs` рядом с `name/`. | MUST NOT | в редакторах и `git blame` `mod.rs` неотличимы друг от друга | `find crates -name mod.rs` в гейте (исключение: сгенерированный код) |
| REQ-ENG-057 | Глубина вложенности модулей MUST NOT превышать 3 уровня от `src/`. | MUST NOT | глубже — признак того, что модуль не нашёл своё место | `scripts/check-mod-depth.sh` |
| REQ-ENG-058 | Всё, что не является частью публичного контракта крейта, MUST быть `pub(crate)` или приватным. | MUST | контроль поверхности API | `cargo public-api` |
| REQ-ENG-059 | Модуль SHOULD экспортировать через `pub use` плоский фасад; внутренняя раскладка файлов — деталь реализации. | SHOULD | путь импорта не должен меняться при рефакторинге | ревью |
| REQ-ENG-060 | Циклические зависимости модулей внутри крейта MUST NOT появляться; если появились — граница проведена неверно. | MUST NOT | цикл модулей = скрытая связанность | `cargo modules dependencies` |

### 4.8. Асинхронность

Числа и топология — [05](05-async-runtime.md). Здесь — правила написания.

| ID | Требование | Ур. | Почему | Проверка |
|---|---|---|---|---|
| REQ-ENG-061 | `block_on` MUST NOT использоваться в коде, достижимом из UI-потока или из runtime-потока. | MUST NOT | дедлок event loop ([05](05-async-runtime.md) REQ-ASY-024) | `clippy::disallowed_methods` на `Handle::block_on`, `Runtime::block_on` |
| REQ-ENG-062 | Любой блокирующий syscall MUST исполняться через `spawn_blocking`; синхронный `std::fs` на runtime-потоке — дефект. | MUST | голодание runtime ([05](05-async-runtime.md) REQ-ASY-020) | debug-хук «I/O в главном потоке» + ревью |
| REQ-ENG-063 | `async fn` в трейте MUST NOT появляться без обоснования: либо трейт синхронный и исполняется в blocking pool, либо `#[trait_variant::make]`, либо явный `Pin<Box<dyn Future>>` с комментарием. | MUST NOT | `async fn` в трейте ломает object safety и `dyn`-реестры | ревью + `cargo check` при попытке `dyn` |
| REQ-ENG-064 | Трейты VFS/операций MUST быть синхронными, если их тело — syscall; `async` — только там, где есть настоящая конкурентность (сеть, D-Bus, таймеры). | MUST | иначе `async` становится ритуалом без выигрыша | ревью |
| REQ-ENG-065 | Каждая долгая задача MUST принимать `CancellationToken` и проверять его на границе шага. | MUST | [05](05-async-runtime.md) §3.5 | тест на отмену для каждой операции |
| REQ-ENG-066 | `tokio::spawn` MUST NOT вызываться без сохранения `JoinHandle` или регистрации задачи в трекере. | MUST NOT | утечка задач (REQ-ASY-022) | `clippy::let_underscore_future` + тест `no_task_leaks` |
| REQ-ENG-067 | `.await` в цикле по элементам каталога MUST NOT использоваться; цикл — синхронный внутри одной блокирующей задачи. | MUST NOT | переключение контекста на элемент стоит дороже самого syscall | бенчмарк листинга |

Деление на два вида трейтов:

```rust
// Синхронный трейт: тело — syscall, исполняется в blocking pool.
pub trait VfsBackend: Send + Sync {
    fn list(&self, dir: &DirHandle, opts: &ListOptions, out: &mut DirSink) -> Result<(), VfsError>;
}

// Асинхронный трейт: настоящая конкурентность (сеть, D-Bus), object-safe через boxing.
pub trait RemoteSession: Send + Sync {
    fn connect(&self, cfg: &RemoteConfig) -> BoxFuture<'_, Result<Session, NetError>>;
}
```

### 4.9. Примеры «плохо / хорошо»

**1. `unwrap` в библиотеке.**

```rust
// плохо: паника на не-UTF-8 имени; на Linux это штатная ситуация
let name = entry.file_name().into_string().unwrap();

// хорошо: байты сохраняются, ошибка типизирована
let name = EntryName::from_os_string(entry.file_name());
// EntryName хранит байты (OsString-совместимо); UTF-8 требуется только для
// отображения, и там используется to_string_lossy() с флагом INVALID_UTF8.
```

**2. Клонирование в горячем пути.**

```rust
// плохо: аллокация на каждый вызов data() при скролле 100k строк
fn name(&self, row: usize) -> String { self.rows[row].name.clone() }

// хорошо: отдаём заимствование из арены, копирование — на стороне Qt
fn name(&self, row: usize) -> &str { &self.arena[self.rows[row].name_range()] }
```

**3. `String` вместо `&str`.**

```rust
// плохо: вызывающий обязан отдать владение или клонировать
fn resolve_mime(extension: String) -> Mime;

// хорошо: параметр — заимствование; владение не требуется
fn resolve_mime(extension: &str) -> Mime;
fn resolve_mime_path(path: impl AsRef<Path>) -> Mime;
```

**4. Потеря источника ошибки.**

```rust
// плохо: цепочка source() обрывается, диагностика невозможна
VfsError::Io { uri: None, source: io::Error::other(format!("{e}")) }

// хорошо: исходная ошибка сохранена как источник
VfsError::Io { uri: Some(uri.clone()), source: e }
```

**5. Сужение через `as`.**

```rust
// плохо: на 100k записей EntryIndex(u32) молча переполняется
let idx = self.rows.len() as u32;

// хорошо: переполнение обрабатывается явно
let idx = u32::try_from(self.rows.len()).map_err(|_| CoreError::TooManyEntries {
    max: u32::MAX as usize,
})?;
```

**6. `Arc<Mutex<…>>` без нужды.**

```rust
// плохо: мьютекс на каждый доступ к кэшу в data()
pub struct Cache(Arc<Mutex<HashMap<u64, Meta>>>);

// хорошо: чтение — RwLock, запись — через канал в один владелец;
// либо состояние принадлежит одному потоку и передаётся по значению.
pub struct Cache {
    read: RwLock<HashMap<u64, Arc<Meta>>>,   // много читателей
    writer: mpsc::Sender<CacheCmd>,          // один писатель
}
```

**7. Проглатывание ошибки.**

```rust
// плохо: конфиг не сохранился, пользователь не знает
let _ = config.save();

// хорошо: ошибка либо обрабатывается, либо логируется с контекстом
if let Err(e) = config.save() {
    tracing::warn!(error = %e, path = %config.path().display(), "config save failed");
    ui.notify(UiError::from(e));
}
```

**8. Индексация вместо итератора.**

```rust
// плохо: паника на пустом срезе и на гонке «каталог изменился»
for i in 0..entries.len() {
    if entries[i].is_dir() { dirs.push(entries[i].name.clone()); }
}

// хорошо: итератор и фильтр, без индексов и без клонов
for entry in entries.iter().filter(|e| e.is_dir()) {
    dirs.push(entry.name.as_str());
}
```

## 5. QML: стиль и правила

### 5.1. Файлы, модуль, именование

| ID | Требование | Ур. | Почему | Проверка |
|---|---|---|---|---|
| REQ-ENG-068 | Один QML-файл MUST содержать один компонент; имя файла MUST совпадать с именем типа (`EntryDelegate.qml` → `EntryDelegate`). | MUST | QML ищет тип по имени файла; иначе `qmllint` не видит связей | `qmllint`, ревью |
| REQ-ENG-069 | Все QML-типы MUST быть зарегистрированы в `qml/Hics/Files/qmldir` и импортироваться как `import Hics.Files 1.0`. | MUST | единая точка версии модуля ([04](04-architecture.md) §5.2) | `qmllint --import qml` |
| REQ-ENG-070 | `import Qt.labs.platform` MUST NOT использоваться нигде. | MUST NOT | системные диалоги не наши и не поддерживают места/URI ([19](19-performance.md) §7.4) | `qmllint` + `grep` в гейте |
| REQ-ENG-071 | QML MUST NOT обращаться к ФС, процессам, сети напрямую (`XMLHttpRequest` к `file://`, `FolderListModel`, `FileDialog`). | MUST NOT | [ARCH-SKELETON](ARCH-SKELETON.md) §D | `qmllint` + ревью |
| REQ-ENG-072 | `Qt.createQmlObject` и `eval` MUST NOT использоваться. | MUST NOT | непроверяемый код в рантайме | `qmllint`, `grep` |
| REQ-ENG-073 | Строковые литералы путей MUST NOT встречаться в QML: URI приходят из Rust. | MUST NOT | иначе появляется второй источник истины о ФС | `grep "file://" qml/` в гейте |

### 5.2. Форматирование и порядок свойств

Отступ — 4 пробела, ширина строки — 100, форматирование — `qmlformat`
(конфиг в корне `qmlformat.ini`, отступ 4). Табы запрещены.

Порядок внутри объекта — строго:

```qml
Item {
    id: root                          // 1. id
    required property var model       // 2. обязательные свойства (required)
    property bool selected: false     // 3. собственные свойства
    signal activated(int index)       // 4. сигналы
    function focusRow(i) { … }        // 5. функции
    onSelectedChanged: { … }          // 6. обработчики сигналов
    Component.onCompleted: { … }      //    (после своих обработчиков)

    width: parent.width               // 7. биндинги на чужие свойства
    height: Theme.row.height

    RowLayout { … }                   // 8. дочерние объекты
    states: [ … ]                     // 9. states/transitions в конце
}
```

| ID | Требование | Ур. | Почему | Проверка |
|---|---|---|---|---|
| REQ-ENG-074 | Отступ MUST быть 4 пробела; форматирование MUST выполняться `qmlformat`. | MUST | диффы без шума | job `qmlformat --check` |
| REQ-ENG-075 | Порядок элементов MUST соответствовать списку выше. | MUST | иначе `id` и обработчики «плавают» по файлу, ревью замедляется | ревью + `scripts/check-qml-order.sh` |
| REQ-ENG-076 | Делегаты и любые компоненты, использующие `model`/`required property`, MUST объявлять `required property` вместо обращения к контексту. | MUST | контекстные lookup ломаются в `ListView` с `reuseItems` | `qmllint` (unqualified access) |
| REQ-ENG-077 | Файл, использующий `required property` или `model`, MUST объявлять `pragma ComponentBehavior: Bound`. | MUST | без прагмы `required` в делегате не работает как ожидается | `qmllint` |
| REQ-ENG-078 | `console.log`/`console.debug` MUST NOT использоваться в горячем пути (делегаты, `data`-зависимые биндинги, `onPositionChanged`). | MUST NOT | ×10 к времени кадра ([19](19-performance.md) §7.4) | `scripts/check-qml-console.sh` (разрешено в `main.qml`-инициализации) |
| REQ-ENG-079 | Все цвета, радиусы, отступы, длительности, размеры шрифтов MUST браться из `Theme`; числовые литералы для них MUST NOT использоваться. | MUST NOT | «магические числа» не переживают смену темы и масштаба ([11](11-ui-architecture.md) REQ-UI-060) | `scripts/check-qml-magic.sh` |
| REQ-ENG-080 | `property alias` MUST NOT использоваться ни для чего, кроме проброса свойства/сигнала наружу; алиас на внутренний элемент ради «доступа» запрещён. | MUST NOT | алиасы ломают инкапсуляцию и создают скрытые зависимости | ревью |
| REQ-ENG-081 | `property var` MUST NOT использоваться там, где тип известен: `property int`, `property real`, `property string`, `property list<Entry>`. | MUST NOT | `var` отключает проверки и ускоряет только на вид | `qmllint`, ревью |
| REQ-ENG-082 | `anchors` и `Layout.*` MUST NOT смешиваться в одном контейнере. | MUST NOT | предупреждения Qt и непредсказуемая раскладка | `qmllint` |

### 5.3. Делегаты

Правила §3.9 из [11](11-ui-architecture.md) действуют без изменений; здесь —
процедурная обвязка и расшифровка для ревью.

| ID | Требование | Ур. | Почему | Проверка |
|---|---|---|---|---|
| REQ-ENG-083 | Делегат MUST NOT выполнять I/O и MUST NOT создавать объекты дороже 100 мкс в `Component.onCompleted`. | MUST NOT | создание строки — самый частый путь при скролле | `qmlprofiler` в бенчмарке скролла |
| REQ-ENG-084 | В делегате SHOULD быть не более 12 биндингов; больше — выносить вычисление в роль модели. | SHOULD | каждый биндинг — зависимость и пересчёт | ревью + `scripts/count-bindings.sh` |
| REQ-ENG-085 | Иконки и миниатюры в делегате MUST идти через `QQuickImageProvider`/`Image.source` с `image://hics/…`, а не с `file://`. | MUST | декодирование в главном потоке ([11](11-ui-architecture.md) REQ-UI-053) | `grep "source: \"file://" qml/delegates` |
| REQ-ENG-086 | Анимации в делегате MUST ограничиваться `opacity`/`transform`; `Behavior` на каждом элементе MUST NOT использоваться. | MUST NOT | `Behavior` создаёт анимацию на каждую строку | ревью |
| REQ-ENG-087 | `Loader` внутри делегата MUST иметь `asynchronous: true`. | MUST | синхронная загрузка блокирует кадр | `qmllint`, ревью |
| REQ-ENG-088 | Делегат MUST NOT хранить собственное состояние, влияющее на корректность (выделение, фокус): источник истины — Rust-модель. | MUST NOT | расхождение UI и модели ([04](04-architecture.md) §5.3) | ревью, тест `selection_survives_scroll` |
| REQ-ENG-089 | Делегат MUST быть проверен на `reuseItems: true`: после переиспользования не должно оставаться состояния предыдущей строки. | MUST | переиспользование — главный источник «фантомных» данных | тест `delegate_reuse_no_stale_state` |

### 5.4. Темизация и строки

| ID | Требование | Ур. | Почему | Проверка |
|---|---|---|---|---|
| REQ-ENG-090 | `Theme` MUST быть синглтоном (`pragma Singleton`) и содержать только токены, без логики. | MUST | токены — единственный источник визуальных констант | ревью |
| REQ-ENG-091 | Компонент MUST NOT задавать цвета через `Qt.rgba`/`"#rrggbb"` вне `Theme.qml`. | MUST NOT | тема должна переключаться без правок компонентов | `scripts/check-qml-magic.sh` |
| REQ-ENG-092 | Все видимые человеку строки MUST быть обёрнуты в `qsTr()`; конкатенация строк для UI MUST NOT использоваться. `qsTrId()` — только если появится внешний процесс перевода по идентификаторам ([21](21-accessibility-i18n.md) §7), по умолчанию — нет. | MUST NOT | перевод не собирается из кусков; `lupdate` без контекста теряет строки | `check-i18n.sh` (§11) |
| REQ-ENG-093 | Строка без `qsTr` в видимом элементе (`text:`, `placeholderText:`, `title:`, `ToolTip.text:`) — дефект, а не замечание. | MUST | одна пропущенная строка = непереведённый UI | `check-i18n.sh` в гейте |

### 5.5. Пример «плохо / хорошо»

```qml
// плохо
import QtQuick
import Qt.labs.platform 1.1

Item {
    width: 300; height: 24
    Rectangle { color: "#26262c"; anchors.fill: parent }
    Text {
        text: "Name: " + model.name        // конкатенация + нет qsTr
        color: "#e6e6e9"
        font.pixelSize: 13                  // магическое число
        anchors.left: parent.left
        anchors.leftMargin: 8
    }
    Component.onCompleted: console.log("row", index)   // в горячем пути
}
```

Группы токенов `row` (высота строки по плотности) и `font` (размеры текста) —
расширение набора из [11](11-ui-architecture.md) §3.10, где перечислены
`color`, `radius`, `space`, `motion`; окончательный состав фиксируется при
реализации `Theme.qml` и становится обязательным для всех компонентов.

```qml
// хорошо
pragma ComponentBehavior: Bound
import QtQuick
import Hics.Files 1.0

Item {
    id: root
    required property string name
    required property int rowIndex
    required property bool selected

    implicitHeight: Theme.row.height

    Rectangle {
        anchors.fill: parent
        color: root.selected ? Theme.color.surfaceSelected : Theme.color.surface
    }

    Text {
        anchors.left: parent.left
        anchors.leftMargin: Theme.space.m
        anchors.verticalCenter: parent.verticalCenter
        text: root.name                       // имя уже пришло из модели
        color: Theme.color.text
        font.pixelSize: Theme.font.body
        elide: Text.ElideMiddle
    }
}
```

## 6. Комментарии и документация кода

Правило одно: комментарий объясняет **почему**, а не **что**. «Что» написано
кодом; если код не объясняет «что» — переименуй, а не комментируй.

| ID | Требование | Ур. | Почему | Проверка |
|---|---|---|---|---|
| REQ-ENG-094 | Комментарий MUST NOT пересказывать код (`// увеличиваем i на 1`). | MUST NOT | шум, который устаревает быстрее кода | ревью |
| REQ-ENG-095 | Закомментированный код MUST NOT храниться в репозитории; история есть в git. | MUST NOT | мёртвый код путает поиск | `scripts/check-commented-code.sh` |
| REQ-ENG-096 | «Исторические» комментарии («раньше было так», «добавил Вася 12.03») MUST NOT использоваться. | MUST NOT | история — в commit message | ревью |
| REQ-ENG-097 | Каждый публичный элемент MUST иметь `///`; модуль — `//!` с назначением и инвариантами. | MUST | `missing_docs` в публичных крейтах | `cargo doc` |
| REQ-ENG-098 | Doc-комментарий публичной функции, возвращающей `Result`, MUST содержать раздел `# Errors`; паникующей — `# Panics`; `unsafe` — `# Safety` с инвариантами. | MUST | читатель должен знать условия отказа без чтения тела | `clippy::missing_errors_doc` в публичных крейтах |
| REQ-ENG-099 | Комментарий длиннее 5 строк SHOULD быть перенесён в doc-комментарий модуля или в документ ТЗ со ссылкой. | SHOULD | длинные пояснения в теле функции устаревают | ревью |

Форматы маркеров:

| Маркер | Когда | Формат | Проверка |
|---|---|---|---|
| `// SAFETY:` | перед каждым `unsafe`-блоком | инварианты + почему безопасная альтернатива не подходит | `check-unsafe.sh` (обязателен) |
| `// TODO(#123):` | запланированная работа | номер issue обязателен | `check-todos.sh` (TODO без `#\d+` = ошибка) |
| `// FIXME(#123):` | известный дефект | номер issue или срок | то же |
| `// PERF:` | неочевидная оптимизация или измеренный компромисс | номер бенчмарка/замера | ревью |
| `// HACK:` | обход бага вне нашего контроля | ссылка на баг + условие снятия | ревью |
| `// NOTE:` | неочевидный инвариант | утверждение, а не пересказ | ревью |
| `// waiver:` | обоснование `#[allow(...)]` | причина + ссылка | `check-allow.sh` |
| `//:` (QML) | комментарий переводчику | текст для `lupdate` | `check-i18n.sh` |

```rust
// плохо
// Проверяем, что файл существует.
if !path.exists() { return Err(NotFound); }

// хорошо
// exists() следует за симлинком и гоняется с удалением; для решения
// «показывать ли элемент» нужен statx по dirfd, иначе TOCTOU (20 §4.3).
let meta = statx_at(dirfd, name)?;
```

## 7. Тесты

Стратегия и матрица ФС — [22](22-testing-qa.md); здесь — как писать тест,
чтобы он был полезен.

### 7.1. Именование и расположение

| ID | Требование | Ур. | Почему | Проверка |
|---|---|---|---|---|
| REQ-ENG-100 | Юнит-тесты MUST жить в `#[cfg(test)] mod tests` в том же файле; интеграционные — в `crates/<crate>/tests/` или корневом `tests/`. | MUST | юнит-тест рядом виден при правке; интеграционный не тянет приватные детали | `cargo nextest list` |
| REQ-ENG-101 | Имя теста MUST быть утверждением: `fn copy_preserves_sparse_holes()`, `fn sort_is_stable_for_equal_keys()`. | MUST | имя — диагностическое сообщение | `check-test-names.sh` |
| REQ-ENG-102 | Один тест SHOULD проверять одно утверждение; несколько `assert` допустимы, если они об одном инварианте. | SHOULD | падение должно указывать на причину | ревью |
| REQ-ENG-103 | Тест MUST NOT зависеть от `$HOME`, локали, часового пояса, текущего каталога и порядка обхода ФС. | MUST NOT | иначе он падает на CI и на чужой машине | прогон в контейнере с пустым `$HOME` |
| REQ-ENG-104 | Тест MUST NOT использовать `sleep` для синхронизации; ожидание — событие, канал или `tokio::time::pause`. | MUST NOT | sleep делает тесты медленными и флаки | `clippy::disallowed_methods` + ревью |
| REQ-ENG-105 | Каждый тест, работающий с ФС, MUST создавать собственный временный каталог (`tempfile::TempDir`) и MUST NOT убирать его руками. | MUST | параллельный запуск и отсутствие мусора | ревью |

### 7.2. Фикстуры

| ID | Требование | Ур. | Почему | Проверка |
|---|---|---|---|---|
| REQ-ENG-106 | Маленькие фикстуры MUST лежать в `tests/fixtures/` и быть детерминированными (фиксированные mtime, права). | MUST | сравнение «побайтово» требует стабильных метаданных | тест `fixtures_metadata_stable` |
| REQ-ENG-107 | Большие деревья MUST генерироваться `TreeGen` по явному seed; seed MUST быть частью сообщения об ошибке. | MUST | воспроизводимость падений | ревью + вывод ассерта |
| REQ-ENG-108 | Фикстуры с не-UTF-8 именами MUST создаваться программно (в git таких имён быть не может). | MUST | иначе тест не воспроизводится на checkout | ревью |
| REQ-ENG-109 | Фейковый VFS/Clock/Spawner MUST использоваться вместо реальных зависимостей там, где тестируется логика, а не ядро. | MUST | скорость и детерминизм | ревью |

### 7.3. Детерминизм

| Источник недетерминизма | Запрещено | Разрешено |
|---|---|---|
| Время | `SystemTime::now()` в коде под тестом | инъекция `Clock` из `testkit` |
| Случайность | `rand::thread_rng()` без seed | `StdRng::seed_from_u64(0x5EED)` + печать seed |
| Параллелизм | гонки «успеем/не успеем» | каналы, `Barrier`, `pause`-таймер |
| ФС | порядок `readdir` | сортировка перед сравнением |
| Локаль | зависимость от `LANG` | явный `setlocale` только там, где тестируем локаль |
| Сеть | реальные соединения | `FakeVfs`/локальный сервер в тесте с таймаутом |

### 7.4. Property-тесты

| ID | Требование | Ур. | Почему | Проверка |
|---|---|---|---|---|
| REQ-ENG-110 | Инварианты домена MUST проверяться `proptest`-тестами: тотальность порядка сортировки, roundtrip `Uri`↔строка, roundtrip `EntryName`↔байты, идемпотентность нормализации. | MUST | примеры не покрывают крайние случаи | job `test-prop` |
| REQ-ENG-111 | Property-тест SHOULD содержать явные граничные `prop_assume`/`proptest!`-кейсы, а не только случайные входы. | SHOULD | случайность не гарантирует углы | ревью |
| REQ-ENG-112 | Найденный падающий вход MUST сохраняться в `proptest-regressions/` и коммититься. | MUST | иначе регрессия вернётся | `git status` в гейте |

```rust
proptest! {
    #[test]
    fn natural_sort_is_total_order(names in prop::collection::vec(any_name(), 0..64)) {
        let mut a = names.clone();
        a.sort_by(natural_cmp);
        // 1) идемпотентность
        let mut b = a.clone();
        b.sort_by(natural_cmp);
        prop_assert_eq!(&a, &b);
        // 2) антисимметрия
        for w in a.windows(2) {
            prop_assert!(natural_cmp(&w[0], &w[1]) != Ordering::Greater);
        }
    }

    #[test]
    fn entry_name_roundtrips_arbitrary_bytes(bytes in prop::collection::vec(any::<u8>(), 1..64)) {
        prop_assume!(!bytes.contains(&b'/') && !bytes.contains(&0));
        let name = EntryName::from_bytes(&bytes);
        prop_assert_eq!(name.as_bytes(), &bytes[..]);
    }
}
```

### 7.5. Бенчмарки

| ID | Требование | Ур. | Почему | Проверка |
|---|---|---|---|---|
| REQ-ENG-113 | Бенчмарки MUST использовать `criterion` с `Throughput::Bytes`/`Throughput::Elements` и явной группой. | MUST | без единиц измерения числа несравнимы между прогонами | ревью, `cargo bench --no-run` |
| REQ-ENG-114 | Подготовка данных MUST быть вне измеряемого участка; результат MUST передаваться в `black_box`. | MUST | иначе измеряется оптимизатор, а не код | ревью |
| REQ-ENG-115 | Бенчмарк MUST иметь `sample_size` и `warm_up_time`, достаточные для стабильности (≥ 30 итераций, ≥ 3 с прогрева). | MUST | шум на мелких операциях | `bench` job |
| REQ-ENG-116 | Бюджетный бенчмарк MUST печатать машиночитаемый результат (`--message-format json`) для сравнения с baseline. | MUST | сравнение — автоматом, а не глазами | `scripts/bench-compare.sh` |

```rust
fn bench_copy_small(c: &mut Criterion) {
    let tree = TreeGen::small_many(5_000, 4 * 1024).materialize();
    let mut group = c.benchmark_group("copy/small_many");
    group.throughput(Throughput::Bytes(tree.total_bytes()));
    group.sample_size(30);
    group.warm_up_time(Duration::from_secs(3));
    group.bench_function("batch_local_to_local", |b| {
        b.iter_batched(
            || tree.fresh_dest(),
            |dst| black_box(engine.copy_batch(&tree.entries(), dst.as_path()).unwrap()),
            BatchSize::PerIteration,
        );
    });
    group.finish();
}
```

## 8. Git и код-ревью

### 8.1. Ветки

| ID | Требование | Ур. | Почему | Проверка |
|---|---|---|---|---|
| REQ-ENG-117 | Модель MUST быть trunk-based: `main` — единственная долгоживущая ветка; релизные ветки — только `release/<MAJOR>.<MINOR>`. | MUST | длинные ветки = болезненные слияния | ревью, `git branch -r` |
| REQ-ENG-118 | Ветка задачи MUST жить не дольше 3 рабочих дней; дольше — задача дробится. | MUST | конфликты и устаревший контекст ревью | отчёт по `git log --first-parent` |
| REQ-ENG-119 | Имя ветки MUST быть `<type>/<краткий-слаг>`, где `type` ∈ `feat`, `fix`, `perf`, `docs`, `refactor`, `test`, `build`, `ci`, `chore`. | MUST | тип виден в списке MR | hook `commit-msg`/`pre-push` |
| REQ-ENG-120 | Merge в `main` MUST выполняться rebase + fast-forward (без merge-коммитов). | MUST | линейная история и рабочий `bisect` | настройка проекта + `git log --merges` |

### 8.2. Коммиты

Формат (Conventional Commits):

```
<type>(<scope>): <summary до 72 символов>

<body: зачем, а не что>

<footers: Refs #123, Breaking-Change: …>
```

| ID | Требование | Ур. | Почему | Проверка |
|---|---|---|---|---|
| REQ-ENG-121 | Каждый коммит MUST соответствовать формату выше; `scope` — имя крейта без префикса (`ops`, `vfs`, `qml`) или область (`ci`, `spec`). | MUST | changelog и навигация генерируются из истории | `commitlint` в hook и в CI |
| REQ-ENG-122 | Каждый коммит MUST собираться и MUST проходить тесты (bisectability). | MUST | иначе `git bisect` не работает | прогон `cargo check` на каждом коммите PR (опционально `-- fork-point`) |
| REQ-ENG-123 | `summary` MUST быть в повелительном наклонении и описывать результат, а не процесс: `fix(vfs): keep dirfd open across batch`, а не `fixing bug`. | MUST | история читается как список изменений | `commitlint` (правило `subject-case` не спасает — ревью) |
| REQ-ENG-124 | Breaking change MUST помечаться `!` в заголовке и футером `BREAKING CHANGE:`. | MUST | триггер мажорной версии и миграционного гайда | `commitlint` |
| REQ-ENG-125 | Коммит MUST NOT содержать посторонних изменений (форматирование всего файла, случайные правки). | MUST NOT | ревью должно видеть смысл | ревью диффа |

Примеры:

```
feat(ops): batch local-to-local copy via copy_file_range
fix(vfs): keep dirfd open across a batch to avoid TOCTOU
perf(backend-local): drop redundant statx for DT_REG entries
docs(spec): clarify undo journal format in 07 §5.4
refactor(qt): move RowSnapshot arena into FolderModelCore
test(ops): cover cancel during batch stat phase
build: bump tokio to 1.44, resolver unchanged
ci: add cargo-deny job for license policy
```

### 8.3. Pull request

Шаблон описания (обязательные разделы):

```markdown
## Что
Одно-два предложения: какое поведение меняется.

## Зачем
Ссылка на REQ-* / issue. Если правила нет — почему его не нужно добавлять.

## Как проверено
Команды, тесты, ручные шаги. Для UI — скриншот до/после.

## Влияние на бюджеты
Таблица «метрика / baseline / PR / Δ» или «не затрагивает» + почему.

## Риск и откат
Что сломается, если это неверно; как откатить (revert безопасен? миграция?).

## Спецификация
[ ] ТЗ не меняется  [ ] ТЗ обновлено в этом PR (какие файлы)
```

| ID | Требование | Ур. | Почему | Проверка |
|---|---|---|---|---|
| REQ-ENG-126 | Дифф PR MUST быть ≤ 400 строк (без учёта сгенерированного кода, `Cargo.lock` и `.ts`); больше — дробится. | MUST | ревью деградирует после ~400 строк | отчёт CI по `git diff --numstat` |
| REQ-ENG-127 | PR MUST содержать все разделы шаблона; пустой раздел «Влияние на бюджеты» — блокер. | MUST | иначе регрессии производительности проходят молча | проверка шаблона в CI |
| REQ-ENG-128 | PR, меняющий поведение, MUST содержать тест, который падает без изменения. | MUST | иначе нет доказательства, что изменение нужно | ревью |
| REQ-ENG-129 | PR MUST NOT смешивать рефакторинг и изменение поведения; это два PR. | MUST NOT | ревью не может отличить смысл от перестановки | ревью |

### 8.4. Ревьюеры

| Область | Обязательных ревьюеров | Кто может быть ревьюером |
|---|---|---|
| Ядро (`core`, `vfs`, `backend-*`, `ops`, `trash`, `meta`, `index`) | 2 | владелец крейта + второй инженер ядра |
| UI (`qml/`, `hics-fm-qt`) | 1 | UI-ревьюер |
| CI, упаковка, зависимости | 1 (+1 для смены лицензии) | мейнтейнер сборки |
| Документы ТЗ | 1 | архитектор |
| `unsafe`, FFI, sandbox | 2, один — с опытом `unsafe`-ревью | список в `CODEOWNERS` |

| ID | Требование | Ур. | Почему | Проверка |
|---|---|---|---|---|
| REQ-ENG-130 | PR в ядро MUST получить 2 одобрения; UI — 1; `unsafe` — 2, включая `unsafe`-ревьюера. | MUST | цена ошибки в ядре выше | настройки проекта (approval rules) |
| REQ-ENG-131 | Автор PR MUST NOT сливать свой PR без одобрения, даже если CI зелёный. | MUST NOT | самопроверка не заменяет ревью | правила проекта |
| REQ-ENG-132 | Ревьюер SHOULD отвечать в течение одного рабочего дня; «нет времени» оформляется как переназначение, а не молчание. | SHOULD | простой блокирует всю очередь | метрика времени до первого ответа |

### 8.5. Чек-лист ревьюера (15 пунктов)

1. Соответствует ли изменение требованию `REQ-*` (или создаёт его)?
2. Есть ли тест, который падал бы без этого изменения?
3. Нет ли `unwrap`/`expect`/`panic!` в библиотечном коде?
4. Нет ли нового `unsafe` без `// SAFETY:` и без обоснования в описании?
5. Нет ли `clone()`/аллокации в горячем пути без `// PERF:` и замера?
6. Правильно ли типизированы ошибки: `#[source]`, `#[from]`, нет строковых обёрток?
7. Нет ли `let _ =` на `Result`, нет ли проглоченных ошибок?
8. Не нарушены ли границы слоёв ([04](04-architecture.md) §3.2): нет ли импорта
   Qt в L1–L3, нет ли `std::fs` в `core`?
9. Нет ли блокирующего вызова на runtime/UI-потоке?
10. Отменяется ли новая долгая работа по `CancellationToken` и убирает ли за собой?
11. Все ли новые видимые строки обёрнуты в `qsTr` и добавлены ли они в `.ts`?
12. Нет ли магических чисел в QML вместо `Theme`-токенов и в Rust вместо констант?
13. Обновлён ли документ ТЗ, если изменилось поведение, формат, число или API?
14. Понятно ли описание: что, зачем, как проверено, влияние на бюджеты, откат?
15. Можно ли откатить изменение одним revert без миграции данных?

### 8.6. Что блокирует merge

| Блокер | Гейт | Как проверяется |
|---|---|---|
| Красный CI | все job'ы | `.gitlab-ci.yml` |
| Падение покрытия нового кода ниже 70 % | `coverage` | `cargo llvm-cov --fail-under-lines` на диффе |
| Регрессия бюджета > 15 % по медиане | `bench` + `bench-compare.sh` | сравнение с baseline на `main` |
| Нарушение `cargo-deny` (лицензия, дубликат, advisory, источник) | `deny` | `cargo deny check` |
| Новый `unsafe` без `// SAFETY:` | `unsafe-audit` | `check-unsafe.sh` |
| Нарушение правил зависимостей D1–D7 | `deps-graph` | `check-deps-graph.sh` |
| Дубли `REQ-*` или ссылка на несуществующий ID | `req-id` | `check-req-ids.sh` |
| Строка без `qsTr` в видимом элементе | `i18n` | `check-i18n.sh` |
| Правка поведения без правки ТЗ | `spec-check` | ревью + шаблон PR |
| PR > 400 строк без обоснования | `pr-size` | `git diff --numstat` |
| Отсутствие одобрений по §8.4 | правила проекта | GitLab approvals |

### 8.7. PR, меняющий производительность

| ID | Требование | Ур. | Почему | Проверка |
|---|---|---|---|---|
| REQ-ENG-133 | PR, затрагивающий горячий путь, MUST содержать замер «до/после» на референсном железе ([19](19-performance.md) §3), медиану и p95. | MUST | без baseline число «стало быстрее» ничего не значит | раздел «Влияние на бюджеты» |
| REQ-ENG-134 | PR, меняющий бюджет или оптимизацию, MUST приложить flame graph (`perf record -g` + `flamegraph.pl`) до и после. | MUST | профиль объясняет, почему стало быстрее | файл в MR или ссылка |
| REQ-ENG-135 | Оптимизация SHOULD NOT приниматься без теста, доказывающего эффект, или без бенчмарка, который её защищает от регрессии. | SHOULD | иначе следующий рефакторинг всё отменит | ревью |
| REQ-ENG-136 | Замеры MUST выполняться на выделенном runner'е, не на общем CI-агенте. | MUST | шум ±40 % делает сравнение бессмысленным | тип runner'а в job |

### 8.8. PR, меняющий ТЗ

| ID | Требование | Ур. | Почему | Проверка |
|---|---|---|---|---|
| REQ-ENG-137 | Изменение поведения, формата, числа или API MUST сопровождаться правкой соответствующего документа ТЗ в том же PR. | MUST | иначе ТЗ перестаёт быть источником истины ([25](25-roadmap.md) §5) | `spec-check` |
| REQ-ENG-138 | Новый `REQ-*` MUST быть добавлен в таблицу владения [ID-REGISTRY](ID-REGISTRY.md) в том же PR. | MUST | защита от дублей номеров | `check-req-ids.sh` |
| REQ-ENG-139 | Удаление требования MUST NOT удалять номер: он помечается зачёркнутым с ссылкой на замену ([CONVENTIONS](CONVENTIONS.md) §2). | MUST NOT | внешние ссылки продолжают работать | `check-req-ids.sh` |

### 8.9. Технический долг

| ID | Требование | Ур. | Почему | Проверка |
|---|---|---|---|---|
| REQ-ENG-140 | Каждый `TODO`/`FIXME` MUST иметь issue; issue MUST попадать в текущий или следующий этап, иначе — в бэклог с меткой `debt`. | MUST | долг без владельца не возвращается | `check-todos.sh` + отчёт |
| REQ-ENG-141 | Долг, влияющий на бюджеты, SHOULD быть помечен `perf-debt` и виден в отчёте этапа ([25](25-roadmap.md) §5). | SHOULD | иначе он не попадает в план | отчёт этапа |

## 9. Политика зависимостей

### 9.1. Критерии добавления

Новая зависимость — это код, который мы не писали, но обязаны поддерживать.
Решение принимается по таблице; «удобно» не является критерием.

| Критерий | Порог / правило | Как проверить |
|---|---|---|
| Назначение | закрывает задачу, которую нельзя решить 100–200 строками своего кода | описание в PR |
| Зрелость | ≥ 1.0 либо широкое использование (≥ 10k обратных зависимостей на crates.io) | crates.io, `cargo tree -i` |
| Лицензия | в allow-списке §9.2 | `cargo deny check licenses` |
| Размер | не увеличивает release-бинарь больше чем на 1 МиБ без обоснования | `cargo bloat --release` |
| Время сборки | не больше +5 % к чистой сборке | сравнение в CI |
| `unsafe` | наличие `unsafe` фиксируется; `cargo geiger` не должен давать роста без ревью | `cargo geiger` |
| Активность | коммит за последние 12 месяцев либо явная передача мейнтейнерства | репозиторий |
| MSRV | не выше нашей (1.85) | `cargo msrv` / CI |
| Транзитивные зависимости | не тянет второй экземпляр уже используемого крейта | `cargo deny check bans` |

| ID | Требование | Ур. | Почему | Проверка |
|---|---|---|---|---|
| REQ-ENG-142 | Новая прямая зависимость MUST проходить критерии §9.1 и MUST быть обоснована в PR. | MUST | каждая зависимость — поверхность атаки и поддержки | ревью + `deny` |
| REQ-ENG-143 | Дублирующие крейты (две версии одного крейта в дереве) MUST NOT появляться без обоснования; исключения — в `deny.toml` с комментарием. | MUST NOT | размер, время сборки, расхождение типов | `cargo deny check bans` |
| REQ-ENG-144 | Версия зависимости MUST быть указана как совместимый диапазон (`"1.44"`), а `"*"` MUST NOT использоваться. | MUST NOT | `"*"` тянет любую будущую мажорную версию | `cargo deny check bans` (`wildcards`) |
| REQ-ENG-145 | Git-зависимости MUST NOT использоваться в релизной сборке; допустимы только с фиксированным `rev` и после ревью. | MUST NOT | невоспроизводимость, риск подмены | `cargo deny check sources` |
| REQ-ENG-146 | Тяжёлые нативные зависимости MUST включаться feature-флагом и MUST NOT попадать в минимальную сборку. | MUST | [04](04-architecture.md) D7 | `cargo build --no-default-features` |

### 9.2. `deny.toml`

```toml
[advisories]
db-path = "~/.cargo/advisory-db"
yanked = "deny"

[licenses]
allow = ["MIT", "Apache-2.0", "Apache-2.0 WITH LLVM-exception",
         "BSD-3-Clause", "ISC", "MPL-2.0", "Zlib", "Unicode-3.0", "CC0-1.0"]
confidence-threshold = 0.93

[bans]
multiple-versions = "deny"
wildcards = "deny"
deny = [
  # TLS только через rustls (17-network-remote.md §9.1): второй TLS-стек —
  # это второй набор CVE и второе хранилище корней.
  { name = "openssl-sys", reason = "TLS только rustls; FTPS-путь обязан включать rustls-фичу suppaftp" },
  # GTK запрещён в обязательных зависимостях (ARCH-SKELETON §I).
  { name = "gtk4", reason = "только Qt; GTK допустим лишь как внешний бэкенд GVfs" },
]

[sources]
unknown-registry = "deny"
unknown-git = "deny"
allow-registry = ["https://github.com/rust-lang/crates.io-index"]
```

| ID | Требование | Ур. | Почему | Проверка |
|---|---|---|---|---|
| REQ-ENG-147 | `cargo deny check` MUST проходить на каждый PR и MUST проверять все четыре секции. | MUST | [20](20-security.md) REQ-SEC-120 | job `deny` |
| REQ-ENG-148 | `cargo audit` MUST запускаться на каждый PR и ежедневно по расписанию. | MUST | новые advisory появляются без наших изменений | job `audit` + nightly schedule |
| REQ-ENG-149 | Advisory из `RUSTSEC` MUST быть либо исправлен, либо явно принят в `deny.toml` с датой и планом. | MUST | «молчаливое» игнорирование недопустимо | ревью `deny.toml` |

### 9.3. Обновление

| Событие | Действие | Кто | Периодичность |
|---|---|---|---|
| Patch-обновления | автоматический MR, только `Cargo.lock` | бот | еженедельно |
| Minor-обновления | MR с прогоном полного CI | дежурный | раз в месяц |
| Major-обновления | отдельный PR с миграцией и записью в changelog | владелец крейта | по необходимости |
| Обновление MSRV/toolchain | отдельный PR, только `rust-toolchain.toml` + фиксы | мейнтейнер | раз в квартал |
| Аудит лицензий | пересмотр `deny.toml` | мейнтейнер | при каждом новом крейте |

| ID | Требование | Ур. | Почему | Проверка |
|---|---|---|---|---|
| REQ-ENG-150 | Обновление зависимостей MUST быть отдельным PR, не смешанным с функциональными изменениями. | MUST | изоляция причины регрессии | ревью |
| REQ-ENG-151 | `Cargo.lock` MUST обновляться только командой `cargo update`, а не правкой руками. | MUST | корректные контрольные суммы | ревью |
| REQ-ENG-152 | Каждое обновление major-версии MUST проходить полный набор тестов и бенчмарков; обновление, ломающее бюджет, откатывается. | MUST | новые версии часто медленнее | `bench` job |

## 10. Версионирование и релизы

### 10.1. Схема версий

| Артефакт | Схема | Пример | Что означает |
|---|---|---|---|
| Приложение (`hics-fm`) | SemVer `MAJOR.MINOR.PATCH` | `1.4.2` | пользовательская совместимость и формат конфига |
| Публичные крейты | SemVer, инкремент независим от приложения | `hics-fm-vfs 1.3.0` | API-совместимость ([24](24-api-for-hics.md) §5) |
| QML-модуль `Hics.Files` | `MAJOR.MINOR` | `1.4` | `import Hics.Files 1.4` |
| API плагинов | `api_version` = `MAJOR.MINOR` | `"1.0"` | мажор решает загрузку |
| Формат конфига | целое `config.version` | `3` | миграции |
| D-Bus | суффикс интерфейса `Manager1` | `Manager1` | новый мажор — новый интерфейс |

| ID | Требование | Ур. | Почему | Проверка |
|---|---|---|---|---|
| REQ-ENG-153 | Версия приложения MUST увеличиваться по SemVer: MAJOR — несовместимый формат конфига/плагинов/API; MINOR — новая функциональность; PATCH — только исправления. | MUST | обещание пользователю | ревью релиза |
| REQ-ENG-154 | Версии всех крейтов workspace MUST брать из `[workspace.package].version` для релизной сборки; расхождение — только для крейтов, публикуемых отдельно. | MUST | иначе «версия приложения» и «версия крейта» расходятся непредсказуемо | `cargo metadata` в гейте |
| REQ-ENG-155 | Breaking change в публичном крейте MUST увеличивать его MAJOR и MUST сопровождаться миграционным гайдом. | MUST | [24](24-api-for-hics.md) REQ-API-062 | `cargo public-api` дифф |

### 10.2. Ветки релизов и freeze

| ID | Требование | Ур. | Почему | Проверка |
|---|---|---|---|---|
| REQ-ENG-156 | Релиз MUST собираться из ветки `release/<MAJOR>.<MINOR>`, созданной от `main` в момент freeze. | MUST | стабилизация без блокировки `main` | ревью |
| REQ-ENG-157 | В релизную ветку MUST NOT попадать `feat`/`refactor`/`test`/`build`/`ci`; допустимы только `fix`/`perf`/`docs` и только через cherry-pick из `main`. | MUST NOT | иначе релиз расходится с `main` | ревью, `git log` |
| REQ-ENG-158 | Freeze API MUST происходить не позже M7 ([25](25-roadmap.md) REQ-PLAN-006); после freeze новые публичные элементы — только в `unstable`. | MUST | обещание стабильности даётся один раз | ревью |
| REQ-ENG-159 | Экспериментальное API MUST жить в `unstable` и MUST NOT попадать в changelog как стабильное. | MUST | пользователь не должен строить на нестабильном | `cargo doc`, ревью |

### 10.3. Changelog

Формат — Keep a Changelog, разделы фиксированы:

```markdown
# Changelog

## [Unreleased]
### Added
### Changed
### Deprecated
### Removed
### Fixed
### Security

## [1.4.0] — 2026-11-27
### Added
- Miller columns: ленивая загрузка колонок глубже 3 уровней (#412).
### Fixed
- Копирование на btrfs больше не материализует дыры (#388).
### Security
- Обновлён `libarchive` до 3.8.1 (RUSTSEC-2026-0123).
```

| ID | Требование | Ур. | Почему | Проверка |
|---|---|---|---|---|
| REQ-ENG-160 | Каждый релиз MUST иметь запись в `CHANGELOG.md` в формате Keep a Changelog с датой и ссылками на issue. | MUST | пользователь должен видеть, что изменилось | гейт `changelog` (запись для тега существует) |
| REQ-ENG-161 | Запись SHOULD быть на английском (файл в репозитории) и SHOULD NOT дублировать текст коммитов дословно. | SHOULD | changelog — для пользователя, коммиты — для нас | ревью |

### 10.4. Совместимость конфига и плагинов

| ID | Требование | Ур. | Почему | Проверка |
|---|---|---|---|---|
| REQ-ENG-162 | Новая версия MUST читать конфиг предыдущей MAJOR-версии (минимум одну) через миграцию; миграция MUST быть покрыта тестом на реальном файле. | MUST | потеря настроек — дефект уровня «потеря данных» | тест `migrate_from_previous_major` |
| REQ-ENG-163 | Неизвестные ключи конфига MUST сохраняться при перезаписи (forward compatibility, [04](04-architecture.md) REQ-CFG-005). | MUST | смешанный парк версий | тест `unknown_keys_survive_roundtrip` |
| REQ-ENG-164 | Плагин с `api_version` другого мажора MUST NOT загружаться и MUST отображаться в списке плагинов с причиной. | MUST | [24](24-api-for-hics.md) §6 | тест `plugin_major_mismatch_rejected` |

## 11. Локализация в процессе

Локализация — не фаза перед релизом, а свойство каждого коммита.

| ID | Требование | Ур. | Почему | Проверка |
|---|---|---|---|---|
| REQ-ENG-165 | Исходные строки в коде MUST быть на английском; `qsTr()` обязателен для всего видимого текста; `qsTrId()` по умолчанию не используется ([21](21-accessibility-i18n.md) §7). | MUST | один источник для всех переводов | `check-i18n.sh` |
| REQ-ENG-166 | `.ts`-файлы MUST лежать в `i18n/` и MUST обновляться `lupdate` в CI, а не вручную. | MUST | ручные правки `.ts` ломают нумерацию | job `lupdate` |
| REQ-ENG-167 | CI MUST проверять, что в `.ts` нет «исчезнувших» (`vanished`) строк и что `lupdate` не даёт диффа без коммита. | MUST | иначе переводы тихо отваливаются | `lupdate -no-obsolete` + `git diff --exit-code` |
| REQ-ENG-168 | Строка без `qsTr` в видимом элементе MUST считаться дефектом (не «замечанием»). | MUST | непереведённый UI в релизе | `check-i18n.sh` |
| REQ-ENG-169 | Строки MUST NOT собираться конкатенацией; для чисел и склонений MUST использоваться `%n`/`%1`-плейсхолдеры. | MUST NOT | порядок слов в других языках другой | `check-i18n.sh` (поиск `+ " "` рядом с `text:`) |
| REQ-ENG-170 | Для строк с неоднозначным смыслом SHOULD использоваться второй аргумент `qsTr("Open", "verb")`. | SHOULD | «Open» как глагол и прилагательное переводятся по-разному | ревью |
| REQ-ENG-171 | Перед каждой строкой, требующей пояснения, SHOULD стоять `//:`-комментарий для переводчика. | SHOULD | контекст без комментария переводчик восстанавливает неверно | `lupdate` включает комментарии |
| REQ-ENG-172 | Термины MUST переводиться по `i18n/glossary.md`, который ведётся вместе с [27](27-glossary.md). | MUST | «папка/каталог/директория» в одном UI — дефект | ревью перевода |
| REQ-ENG-173 | Псевдолокализация SHOULD прогоняться в CI на каждом PR, меняющем QML: расширение строк на 30–40 % не должно ломать раскладку. | SHOULD | иначе немецкий UI обрезает кнопки | job `pseudo-l10n` |

## 12. Инструменты разработчика

### 12.1. Обязательный набор

| Инструмент | Версия | Зачем | Где используется |
|---|---|---|---|
| `rustfmt` | из toolchain 1.85 | форматирование Rust | гейт `fmt`, pre-commit |
| `clippy` | из toolchain 1.85 | линты | гейт `clippy`, pre-commit |
| `cargo-nextest` | ≥ 0.9.8 | быстрый и параллельный запуск тестов | гейты `test-*` |
| `cargo-deny` | ≥ 0.16 | лицензии, дубликаты, advisory, источники | гейт `deny` |
| `cargo-audit` | ≥ 0.21 | RUSTSEC advisories | гейт `audit` |
| `cargo-llvm-cov` | ≥ 0.6 | покрытие, в т.ч. по диффу | гейт `coverage` |
| `cargo-fuzz` | ≥ 0.12 | фаззинг парсеров | nightly job `fuzz-smoke` |
| `criterion` | ≥ 0.5 | бенчмарки | `benches/`, гейт `bench` |
| `cargo-geiger` | ≥ 0.13 | `unsafe` в зависимостях | гейт `geiger` |
| `cargo-bloat` | ≥ 0.12 | размер бинаря | отчёт релиза |
| `qmllint` | Qt 6.8 | проверка QML | гейт `qmllint`, pre-commit |
| `qmlformat` | Qt 6.8 | форматирование QML | гейт `qmlformat` |
| `qmltestrunner` | Qt 6.8 | QML-юнит-тесты | гейт `test-qml` |
| `lupdate`/`lrelease` | Qt 6.8 | `.ts` из кода, `.qm` из `.ts` | гейт `lupdate`, сборка |
| `heaptrack` | ≥ 1.5 | профиль памяти | разбор регрессий RSS |
| `perf` | из ядра (≥ 6.6) | CPU/off-CPU профиль, flame graph | perf-разбор, PR по производительности |
| `bpftrace` | ≥ 0.20 | латентности syscall, I/O | разбор операций |
| `strace` | ≥ 6.0 | число syscall на листинг/копирование | приёмка бюджетов |
| `hyperfine` | ≥ 1.19 | сравнение с `cp`/`rsync` | эталонные замеры |
| `just` | ≥ 1.36 | dev-рецепты | локально и в CI |

| ID | Требование | Ур. | Почему | Проверка |
|---|---|---|---|---|
| REQ-ENG-174 | Версии всех инструментов MUST быть зафиксированы (toolchain-файл, `Justfile`, образ CI); «поставь последнюю» — не инструкция. | MUST | воспроизводимость гейтов | `scripts/check-tools.sh` |
| REQ-ENG-175 | Разработчик MUST иметь возможность прогнать все гейты локально одной командой (`just check`). | MUST | иначе гейты обходятся | ревью, README |
| REQ-ENG-176 | Инструменты, требующие привилегий (`bpftrace`, `perf` с `perf_event_paranoid`), MUST NOT входить в обязательный локальный минимум. | MUST NOT | разработка не должна требовать root | README |

### 12.2. IDE

| Редактор | Настройка | Обязательные пункты |
|---|---|---|
| rust-analyzer | конфиг в репозитории (`rust-analyzer`-секция `.vscode/settings.json`), не в `.gitignore` | `checkOnSave = true`, `clippy` как checker, `linkedProjects` включает `fuzz/`, `cargo.features = "all"` |
| Qt Creator | `compile_commands.json` из `build/` | открывать `CMakeLists.txt`, а не `Cargo.toml`, для QML |
| любой | `.editorconfig` | LF, UTF-8, 4 пробела, обрезка пробелов |

| ID | Требование | Ур. | Почему | Проверка |
|---|---|---|---|---|
| REQ-ENG-177 | `compile_commands.json` MUST генерироваться (`-DCMAKE_EXPORT_COMPILE_COMMANDS=ON`) и MUST NOT коммититься. | MUST | навигация по C++ и `cxx`-мосту | `.gitignore` |
| REQ-ENG-178 | Настройки редакторов MUST NOT содержать машинно-зависимых путей. | MUST NOT | иначе ломается у всех остальных | ревью |

### 12.3. Pre-commit hooks

Хук ставится `just hooks` и проверяет только изменённые файлы (быстро):

```bash
# .git/hooks/pre-commit (ставится из scripts/hooks/pre-commit)
cargo fmt --check                       # или rustfmt на изменённых файлах
cargo clippy -p "$changed_crates" -- -D warnings
qmlformat --check $(git diff --cached --name-only -- '*.qml')
qmllint $(git diff --cached --name-only -- '*.qml')
scripts/check-unsafe.sh
scripts/check-allow.sh
commitlint --edit                       # commit-msg hook
```

| ID | Требование | Ур. | Почему | Проверка |
|---|---|---|---|---|
| REQ-ENG-179 | Pre-commit MUST выполняться ≤ 10 с на типичном изменении; всё, что дольше, — в CI. | MUST | медленный хук обходят через `--no-verify` | замер |
| REQ-ENG-180 | Обход хука (`--no-verify`) MUST NOT быть способом пройти CI: те же проверки есть в CI. | MUST NOT | хук — удобство, CI — контракт | `.gitlab-ci.yml` |

### 12.4. Dev-скрипты

Выбран `just` (один бинарь, не cargo-плагин, без `cargo-make`-специфики
и без скрытых зависимостей от окружения).

```just
# Justfile
check: fmt lint test qml            # всё, что требует CI, локально
fmt:                                # cargo fmt --check + qmlformat --check
lint:                               # clippy + check-unsafe + check-allow + check-req-ids
test:                               # cargo nextest run --workspace
qml:                                # qmllint + qmltestrunner
bench:                              # cargo bench --bench '*' + bench-compare
i18n:                               # lupdate + check-i18n
hooks:                              # установка pre-commit и commit-msg
run:                                # собрать и запустить приложение
prof:                               # perf record + flamegraph
```

| ID | Требование | Ур. | Почему | Проверка |
|---|---|---|---|---|
| REQ-ENG-181 | Каждая проверка CI MUST иметь эквивалентный рецепт в `Justfile` с тем же набором флагов. | MUST | локально и в CI — одинаковый результат | ревью `.gitlab-ci.yml` vs `Justfile` |
| REQ-ENG-182 | Рецепты MUST NOT изменять файлы вне `target/`, `build/` и временных каталогов. | MUST NOT | скрипт, меняющий исходники, ломает доверие к `just check` | ревью |

## 13. Definition of Ready и Definition of Done

### 13.1. Definition of Ready (6 пунктов)

Задача не берётся в работу, пока не выполнено всё:

1. Есть требование `REQ-*` (или явное решение, что правило нужно добавить).
2. Описан пользовательский сценарий: что человек делает и что видит.
3. Определён критерий приёмки: тест, метрика или ручной шаг с ожидаемым результатом.
4. Известны затрагиваемые крейты/файлы и границы изменения.
5. Известно влияние на бюджеты ([19](19-performance.md)): какие метрики могут измениться.
6. Оценка ≤ 3 дней работы; иначе задача дробится.

| ID | Требование | Ур. | Почему | Проверка |
|---|---|---|---|---|
| REQ-ENG-183 | Задача MUST NOT браться в работу без всех шести пунктов §13.1; исключение — P0-инцидент (§14.1). | MUST NOT | незакрытый DoR даёт переделки вдвое дороже | ревью доски, чек-лист задачи |

### 13.2. Definition of Done (10 пунктов)

1. Код собран, `cargo clippy -- -D warnings` чист, `cargo fmt --check` чист.
2. Тесты: новые покрывают изменение, прежние зелёные; property-тест добавлен,
   если менялся домен.
3. Покрытие нового кода ≥ 70 %, ядра — не ниже целевого ([25](25-roadmap.md) §7).
4. Бюджеты производительности не ухудшились; при улучшении — есть замер до/после.
5. Ошибки типизированы и отображаются в UI с кодом и действием; нет `unwrap` в библиотечном коде.
6. Отмена и очистка реализованы для новой долгой работы; тест на отмену есть.
7. Все видимые строки — в `qsTr`, `.ts` обновлён, `lupdate` не даёт диффа.
8. Документация: doc-комментарии на публичном API, правка ТЗ в том же PR,
   запись в changelog при пользовательском изменении.
9. Ревью пройдено по §8.4; все замечания закрыты или оформлены как issue с меткой `debt`.
10. Демо-сценарий пройден вручную на референсной конфигурации (Wayland, Hyprland, эталонное железо).

| ID | Требование | Ур. | Почему | Проверка |
|---|---|---|---|---|
| REQ-ENG-184 | Задача MUST NOT считаться выполненной, если хотя бы один пункт §13.2 не выполнен. | MUST NOT | «почти готово» накапливается как долг | ревью, чек-лист этапа |
| REQ-ENG-185 | Исключение из пункта DoD MUST быть оформлено как waiver с issue и сроком. | MUST | иначе исключения становятся нормой | ревью |

## 14. Крайние случаи процесса

### 14.1. Хотфикс в релизной ветке

| Шаг | Действие |
|---|---|
| 1 | Ветка `fix/<slug>` создаётся от `release/<MAJOR>.<MINOR>`, не от `main`. |
| 2 | Минимальный дифф: только исправление + тест, воспроизводящий дефект. |
| 3 | Один ревьюер (владелец затронутого крейта) + мейнтейнер релиза. |
| 4 | CI: полный набор тестов, `deny`, `bench` (сравнение с baseline релиза). |
| 5 | PATCH-версия, запись в changelog в разделе `Fixed`, тег. |
| 6 | Cherry-pick в `main` в тот же день; расхождение веток ≤ 1 коммит. |

| ID | Требование | Ур. | Почему | Проверка |
|---|---|---|---|---|
| REQ-ENG-186 | Хотфикс MUST NOT содержать рефакторинга, новых зависимостей и изменений API. | MUST NOT | хотфикс должен быть минимальным и обратимым | ревью |
| REQ-ENG-187 | Хотфикс MUST быть перенесён в `main` в течение одного рабочего дня. | MUST | иначе исправление теряется в следующем релизе | `git branch --contains` |

### 14.2. Откат релиза

| Ситуация | Действие |
|---|---|
| Дефект «потеря данных» | отозвать релиз (снять пакеты, пометить в changelog), выпустить PATCH с фиксом, опубликовать инструкцию восстановления |
| Дефект «падение при старте» у части пользователей | PATCH в течение 24 ч; в changelog — раздел `Fixed` с причиной |
| Ошибка в метаданных пакета | переиздать пакет с тем же кодом и новой `PATCH`-версией пакета; changelog с пометкой `Packaging` |

| ID | Требование | Ур. | Почему | Проверка |
|---|---|---|---|---|
| REQ-ENG-188 | Отзыв релиза MUST сопровождаться записью в `CHANGELOG.md` и обновлением `data/org.hics.Files.metainfo.xml` (release notes). | MUST | пользователь должен узнать, что произошло | ревью релиза |
| REQ-ENG-189 | Откат MUST NOT удалять тег; поверх ставится новый тег с исправлением. | MUST NOT | удалённый тег ломает воспроизводимость | ревью |

### 14.3. Срочная правка бюджета производительности

| Шаг | Действие |
|---|---|
| 1 | PR с меткой `perf-budget` и разделом «почему бюджет недостижим» + замер. |
| 2 | Два одобрения: владелец крейта и владелец [19](19-performance.md). |
| 3 | Правка числа в [19](19-performance.md) и в тесте-гейте в том же PR. |
| 4 | Запись в §«История бюджетов» с датой и причиной. |
| 5 | Временный waiver (≤ 2 релиза) вместо постоянного изменения, если причина — известный баг ОС/ФС. |

| ID | Требование | Ур. | Почему | Проверка |
|---|---|---|---|---|
| REQ-ENG-190 | Изменение бюджета MUST быть отдельным PR и MUST NOT прятаться внутри функционального. | MUST | иначе «подкрутка» бюджета незаметна | ревью, метка |
| REQ-ENG-191 | Временное ослабление бюджета MUST иметь срок и владельца возврата. | MUST | иначе ослабление становится постоянным | отчёт этапа |

### 14.4. Конфликт «быстро vs правильно»

| ID | Требование | Ур. | Почему | Проверка |
|---|---|---|---|---|
| REQ-ENG-192 | Корректность данных MUST иметь приоритет над сроком: код, затрагивающий копирование/удаление/перемещение, MUST NOT мержиться с известным риском потери данных. | MUST | цена ошибки — данные пользователя | ревью, [25](25-roadmap.md) REQ-PLAN-005 |
| REQ-ENG-193 | Ускорение MUST NOT достигаться ценой молчаливого изменения семантики (материализация дыр, потеря xattr/ACL, изменение порядка). | MUST NOT | «быстро, но неправильно» хуже, чем медленно | матричные тесты [07](07-file-operations.md) |
| REQ-ENG-194 | Если правильное решение не влезает в срок, MUST выбираться один из вариантов: (а) урезать объём, (б) отложить фичу, (в) выпустить за feature-флагом — но не «сделать неправильно и забыть». | MUST | решение должно быть явным | решение в PR/issue |
| REQ-ENG-195 | Компромисс MUST быть записан: issue с меткой `debt`, срок, владелец. | MUST | иначе компромисс превращается в архитектуру | `check-todos.sh` |

## 15. Открытые вопросы

1. **Лицензия.** `LICENSE` предполагает GPL-3.0-or-later для приложения.
   Совместимо ли это с планами публикации публичных крейтов как библиотек
   (LGPL/MPL-2.0 для `hics-fm-core`/`-vfs`)? Нужно решение до 1.0, иначе
   менять лицензию придётся через согласие всех авторов.
2. **`REQ-ENG` в реестре.** [ID-REGISTRY](ID-REGISTRY.md) не содержит области
   `ENG`. Требуется добавить строку «`ENG` | 29 | 001–099 | 29» в §2 реестра
   в том же PR, где этот документ попадает в `main`. До этого `check-req-ids.sh`
   не должен считать `REQ-ENG-*` дублями.
3. **`unrar` и несвободные зависимости.** [20](20-security.md) §«Открытые
   вопросы» оставляет вопрос открытым; от ответа зависит строка `deny.toml`
   и, следовательно, правило §9.2. До решения — feature-флаг и отдельный пакет.
4. **Порог покрытия на диффе (70 %).** Для модулей `sys/` и `ffi/` он
   недостижим без моков; нужно ли вводить per-crate исключения и как их
   не превратить в дыру?
5. **`import_granularity` и nightly.** Использование nightly-rustfmt ради
   трёх unstable-опций — единственное место, где nightly присутствует.
   Альтернатива — отказаться от этих опций и жить с одним `use` на строку.
   Решение — после первого месяца работы, по ощущениям от диффов.
6. **Срок жизни ветки ≤ 3 дней** реалистичен не для всех задач (например,
   миграция индекса). Нужен ли механизм «feature-ветка с обязательным
   регулярным ребейзом и прогоном CI», и как его не превратить в
   долгоживущую ветку?
7. **`cargo-nextest` и doctests.** `nextest` не запускает doc-тесты; нужен ли
   отдельный job `test-doc` на каждый крейт или достаточно `--workspace`?
8. **Автоматическая проверка «нет I/O в главном потоке».** Debug-хук через
   `LD_PRELOAD` ([04](04-architecture.md) §7) даёт ложные срабатывания на
   `malloc`. Нужно ли заменить его на `#[cfg(debug_assertions)]`-проверку
   `thread::current().name()` в обёртках `sys/`?
9. **Формат `CHANGELOG.md` для переводов.** Нужны ли release notes на языках
   интерфейса в `metainfo.xml` (AppStream) или достаточно английского?

## 16. Ссылки

Внутренние:

- [CONVENTIONS](CONVENTIONS.md) — правила документов ТЗ.
- [ARCH-SKELETON](ARCH-SKELETON.md) — имена крейтов, типов, потоков, ошибок.
- [04](04-architecture.md) — слои, граф зависимостей, `unsafe`, конфиг, плагины.
- [05](05-async-runtime.md) — пулы, отмена, таймауты, backpressure.
- [07](07-file-operations.md) — движок операций и его тесты.
- [11](11-ui-architecture.md) — мост Rust↔QML, делегаты (§3.9), темизация.
- [19](19-performance.md) — бюджеты и методология измерений.
- [20](20-security.md) — модель угроз, зависимости, sandbox.
- [22](22-testing-qa.md) — стратегия тестирования, матрица ФС, fuzzing.
- [24](24-api-for-hics.md) — SemVer, плагины, D-Bus, CLI.
- [25](25-roadmap.md) — этапы, DoD этапов, приёмка.
- [ID-REGISTRY](ID-REGISTRY.md) — владение номерами `REQ-*`.
- [`research/facts.md`](../../research/facts.md) — `F-01`…`F-10`.

Внешние:

- rustfmt, конфигурация: <https://rust-lang.github.io/rustfmt/>
- Clippy, список линтов: <https://rust-lang.github.io/rust-clippy/master/>
- Rust API Guidelines: <https://rust-lang.github.io/api-guidelines/>
- `thiserror`: <https://docs.rs/thiserror/>
- `anyhow`: <https://docs.rs/anyhow/>
- Conventional Commits 1.0.0: <https://www.conventionalcommits.org/en/v1.0.0/>
- Keep a Changelog 1.1.0: <https://keepachangelog.com/en/1.1.0/>
- Semantic Versioning 2.0.0: <https://semver.org/lang/ru/>
- `cargo-deny`: <https://embarkstudios.github.io/cargo-deny/>
- `cargo-audit`/RustSec: <https://rustsec.org/>
- `cargo-nextest`: <https://nexte.st/>
- `criterion.rs`: <https://bheisler.github.io/criterion.rs/book/>
- `proptest`: <https://proptest-rs.github.io/proptest/>
- `cargo-fuzz`: <https://rust-fuzz.github.io/book/cargo-fuzz.html>
- `trait-variant`: <https://docs.rs/trait-variant/>
- Qt QML Coding Conventions: <https://doc.qt.io/qt-6/qmlcodingconventions.html>
- `qmllint`: <https://doc.qt.io/qt-6/qtqml-tooling-qmllint.html>
- `lupdate`/`lrelease`: <https://doc.qt.io/qt-6/linguist-internationalization.html>
- GitLab CI YAML: <https://docs.gitlab.com/ee/ci/yaml/>
- `just`: <https://just.systems/man/en/>
- `cargo-llvm-cov`: <https://github.com/taiki-e/cargo-llvm-cov>
- `cargo-geiger`: <https://github.com/geiger-rs/cargo-geiger>