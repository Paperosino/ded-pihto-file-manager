# 24. API для HICS: библиотека, плагины, D-Bus, CLI

> Часть ТЗ «HICS Files». См. [README](README.md).
> Область: как продукт переиспользуется как зависимость и как расширяется.
> Зависит от: [04](04-architecture.md), [ARCH-SKELETON](ARCH-SKELETON.md).
> Влияет на: [03](03-tech-radar.md), [25](25-roadmap.md).

## 1. Назначение и границы

По требованию заказчика файловый менеджер «пойдёт как зависимость в будущем,
но не сейчас». Значит: **архитектура обязана быть готовой к встраиванию
сегодня, а публичный контракт — стабилизирован до 1.0.**

Документ определяет четыре поверхности:

| Поверхность | Кому | Стабильность |
|---|---|---|
| Rust-библиотека (crates) | Rust-приложения HICS | SemVer, гарантии §5 |
| QML-модуль `Hics.Files` | QML-приложения HICS | SemVer, гарантии §5 |
| Плагины (действия, виды, колонки, бэкенды, провайдеры поиска) | сторонние разработчики | ABIVer, гарантии §6 |
| D-Bus + CLI | скрипты, оболочка, браузеры | стабильные имена, гарантии §7 |

Границы: внутреннее устройство крейтов — [04](04-architecture.md); UI —
[11](11-ui-architecture.md), [12](12-views.md).

## 2. Термины

| Термин | Значение |
|---|---|
| **Хост** | Приложение, встраивающее нашу библиотеку. |
| **Embedded-режим** | Библиотека работает внутри чужого процесса без своего окна. |
| **Standalone-режим** | Обычное приложение. |
| **API-версия** | Версия публичного контракта (`hics-fm-api`). |
| **ABI-версия** | Версия бинарного контракта плагинов. |
| **Фасад** | Упрощённый API для типовых задач (open folder, copy, watch). |

## 3. Модель

### 3.1. Три уровня API

```mermaid
graph TD
  A[Уровень 3 · QML-компоненты<br/>FolderView, PlacesSidebar, FilePicker] --> B
  B[Уровень 2 · QML-модуль Hics.Files<br/>AppController, FolderModel, ...] --> C
  C[Уровень 1 · Rust-крейты<br/>vfs, ops, meta, index] --> D
  D[Уровень 0 · Домен<br/>core]
```

Хост выбирает уровень:

| Хосту нужно | Уровень | Что подключает |
|---|---|---|
| «Покажи папку в своём окне» | 3 | QML-компонент `FolderView` |
| «Дай модель каталога для своего вида» | 2 | `FolderModel` + `AppController` |
| «Скопируй файлы с прогрессом, без UI» | 1 | `hics-fm-ops` |
| «Дай мне VFS для моих операций» | 1 | `hics-fm-vfs` + бэкенды |
| «Мне нужен только MIME и иконки» | 1 | `hics-fm-meta` |

### 3.2. Главный принцип: без глобального состояния

Библиотека **не** имеет синглтонов, статических `OnceLock` с рантаймом и
глобального `Runtime`. Всё создаётся явно.

```rust
pub struct FileManager {
    runtime: Arc<Runtime>,
    registries: Arc<Registries>,
    config: Arc<ConfigStore>,
    engine: Arc<OperationEngine>,
    vfs: Arc<Vfs>,
    meta: Arc<MetadataService>,
}

impl FileManager {
    pub fn builder() -> FileManagerBuilder;
    /// Открыть каталог: возвращает поток записей и хэндл для отмены.
    pub fn open_dir(&self, uri: &Uri, opts: ListOptions) -> Result<DirSession>;
    /// Запустить операцию без UI.
    pub fn operate(&self, op: Operation) -> Result<JobHandle>;
    /// Подписаться на изменения дерева.
    pub fn watch(&self, uri: &Uri, opts: WatchOptions) -> Result<WatchHandle>;
    /// Метаданные одного файла (кэшируется).
    pub fn stat(&self, uri: &Uri) -> Result<EntryMeta>;
    /// Поиск.
    pub fn search(&self, q: SearchQuery) -> Result<SearchSession>;
}
```

Требования:

| ID | Требование | Ур. |
|---|---|---|
| REQ-API-010 | Библиотека MUST NOT создавать глобальный tokio runtime; runtime передаётся хостом или создаётся в `FileManager`. | MUST |
| REQ-API-011 | Библиотека MUST NOT регистрировать глобальные обработчики сигналов, `panic::set_hook`, `atexit`. | MUST |
| REQ-API-012 | Библиотека MUST NOT писать в `$XDG_*` без явно переданного пути конфигурации. | MUST |
| REQ-API-013 | Все публичные типы MUST быть `Send + Sync`, если не указано обратное. | MUST |
| REQ-API-014 | Все публичные ошибки MUST быть типизированы и MUST NOT содержать `Box<dyn Error>` в публичной поверхности. | MUST |
| REQ-API-015 | Время жизни хэндлов MUST быть явным; `Drop` MUST освобождать ресурсы и отменять задачи. | MUST |

### 3.3. Embedded-режим

Хост хочет встроить файловый менеджер в своё окно (например, панель в
оболочке HICS).

```rust
pub struct EmbeddedFiles {
    fm: FileManager,
    qml_component: QQmlComponent,
}

impl EmbeddedFiles {
    /// Создаёт QML-компонент, привязанный к нашему FileManager.
    pub fn create_view(&self, parent_item: &QQuickItem, uri: &Uri) -> Result<QQuickItem>;
    /// Освобождает все ресурсы, связанные с видом.
    pub fn destroy_view(&self, view: QQuickItem);
}
```

Ограничения embedded-режима (MUST):

- Не показывать свои окна, кроме модальных диалогов, привязанных к `parent_item`.
- Не создавать пункты меню в глобальном меню хоста без запроса.
- Не перехватывать глобальные горячие клавиши; только локальные для своего виджета.
- Не использовать `QQuickWindow` хоста для полноэкранных оверлеев.
- Все диалоги — через `parent` окна хоста, чтобы не нарушать модальность.

### 3.4. `FilePicker` — переиспользуемый диалог выбора файлов

Отдельный, потому что это самая частая точка встраивания.

```rust
pub struct FilePickerOptions {
    pub mode: PickerMode,            // OpenFile|OpenFiles|SaveFile|SelectFolder
    pub start: Option<Uri>,
    pub filters: Vec<MimeFilter>,
    pub default_name: Option<String>,
    pub show_hidden: bool,
    pub confirm_overwrite: bool,
}

pub fn pick_file(parent: QWindowRef, opts: FilePickerOptions) -> Result<Option<Vec<Uri>>>;
```

Требования:

| ID | Требование | Ур. |
|---|---|---|
| REQ-API-020 | `FilePicker` MUST использовать те же модели и бэкенды, что основное приложение (никакого дублирующего кода). | MUST |
| REQ-API-021 | `FilePicker` MUST поддерживать все схемы URI, доступные приложению (включая архивы и сеть). | MUST |
| REQ-API-022 | `FilePicker` MUST работать как `xdg-desktop-portal`-провайдер (см. [18](18-system-integration.md)). | SHOULD |
| REQ-API-023 | `FilePicker` MUST запоминать последнюю папку по категории (документы/изображения/…). | SHOULD |

### 3.5. Плагины

Четыре вида расширений, один механизм.

```rust
pub trait FileAction: Send + Sync {
    fn id(&self) -> &'static str;
    fn title(&self) -> LocalizedString;
    fn icon(&self) -> Option<&'static str>;
    /// Когда показывать действие.
    fn applies(&self, ctx: &ActionContext) -> bool;
    /// Выполнить. Возвращает либо управление операцией, либо запуск процесса.
    fn invoke(&self, ctx: &ActionContext) -> Result<ActionOutcome>;
    fn shortcut(&self) -> Option<&'static str> { None }
}

pub struct ActionContext {
    pub selection: Vec<Uri>,
    pub current_dir: Uri,
    pub mime: Vec<MimeType>,
    pub capabilities: VfsCapabilities,
}

pub enum ActionOutcome {
    Done,
    Operation(Operation),       // передаём в наш движок с прогрессом/undo
    Spawn(CommandSpec),         // запуск внешнего процесса
    Ui(Box<dyn FnOnce(&mut ActionUi)>),
}
```

| ID | Требование | Ур. |
|---|---|---|
| REQ-API-030 | Действие MUST NOT выполнять файловые операции напрямую; оно MUST возвращать `Operation`, чтобы получить прогресс, отмену и undo. | MUST |
| REQ-API-031 | `CommandSpec` MUST передавать аргументы массивом, MUST NOT использовать shell-интерполяцию. | MUST |
| REQ-API-032 | Плагин MUST объявлять, какие MIME/схемы он поддерживает, для фильтрации меню. | MUST |
| REQ-API-033 | Плагин MUST NOT блокировать UI: `invoke` вызывается в фоне, кроме `Ui`-варианта. | MUST |
| REQ-API-034 | Падение плагина MUST изолироваться (`catch_unwind`) и MUST отключать плагин после 3 падений. | MUST |
| REQ-API-035 | Для внешних плагинов MUST быть манифест `plugin.toml` с `api_version`, `name`, `permissions`. | MUST |

Манифест:

```toml
[plugin]
id = "org.example.git-actions"
name = "Git actions"
api_version = "1.0"
entry = "libgit_actions.so"
permissions = ["read:files", "spawn:git"]

[[action]]
id = "git.commit"
title = "Commit…"
icon = "git-commit"
mime = ["inode/directory"]
```

### 3.6. D-Bus

Три интерфейса, все на шине сессии.

```
org.hics.Files
  /org/hics/Files
    org.hics.Files.Manager1
      Open(uri, options) -> window_id
      OpenInNewWindow(uri) -> window_id
      OpenInNewTab(window_id, uri) -> tab_id
      ListWindows() -> a(u, s)         # id, uri
      GetVersion() -> s
      Quit()
  /org/hics/Files/window/N
    org.hics.Files.Window1
      SetUri(uri)
      GetUri() -> s
      Select(au items)
      Close()
  /org/hics/Files
    org.freedesktop.FileManager1        # обязательный, для совместимости
      ShowItems(as uris, s startup_id)
      ShowFolders(as uris, s startup_id)
      ShowItemProperties(as uris, s startup_id)
```

| ID | Требование | Ур. |
|---|---|---|
| REQ-API-040 | `org.freedesktop.FileManager1` MUST быть реализован полностью; это контракт, которым пользуются браузеры и мессенджеры. | MUST |
| REQ-API-041 | `ShowItems` MUST открыть окно с подсвеченными элементами; если URI на другой схеме — открыть соответствующий бэкенд. | MUST |
| REQ-API-042 | Все методы MUST иметь таймаут и MUST NOT блокировать шину дольше 5 с. | MUST |
| REQ-API-043 | Регистрация имени MUST быть single-instance: второй процесс активирует первый и выходит. | MUST |
| REQ-API-044 | D-Bus-интерфейсы MUST быть описаны в `.xml` в репозитории и использоваться для генерации кода. | MUST |
| REQ-API-045 | Недоступность D-Bus MUST NOT мешать работе приложения (REQ-ARC-023). | MUST |

### 3.7. CLI

Для скриптов, CI и тестирования. Не заменяет GUI, но даёт полный доступ
к движку операций.

```
hics-fm [--uri URI] [--new-window] [--tab] [--select PATH] [--profile NAME]
hics-fm --op copy   SRC... DST [--conflict=ask|overwrite|skip|rename] [--dry-run]
hics-fm --op move   SRC... DST [...]
hics-fm --op delete SRC... [--trash] [--yes]
hics-fm --op rename SRC NEWNAME
hics-fm --op extract ARCHIVE DST
hics-fm --op archive DST SRC...
hics-fm --search QUERY [--path DIR] [--json]
hics-fm --bench NAME [--iterations N] [--json]
hics-fm --diagnose
```

| ID | Требование | Ур. |
|---|---|---|
| REQ-API-050 | CLI MUST использовать тот же движок операций, что GUI (никаких параллельных реализаций). | MUST |
| REQ-API-051 | CLI MUST возвращать коды выхода: 0 успех, 1 частичный успех, 2 ошибка использования, 3 операция не удалась. | MUST |
| REQ-API-052 | CLI MUST поддерживать `--json` для машинного вывода прогресса и результата. | MUST |
| REQ-API-053 | CLI MUST NOT требовать GUI/дисплея для `--op`/`--search`/`--bench`. | MUST |
| REQ-API-054 | CLI MUST NOT выводить пароли/токены в вывод и логи. | MUST |

## 4. Требования к публичному контракту

| ID | Требование | Ур. |
|---|---|---|
| REQ-API-060 | Публичные крейты MUST помечать экспериментальные API атрибутом `#[doc(hidden)]` или отдельным модулем `unstable`, и MUST NOT обещать их стабильность. | MUST |
| REQ-API-061 | Каждый публичный тип MUST иметь пример использования в doc-комментарии, покрытый `cargo test --doc`. | MUST |
| REQ-API-062 | Breaking changes MUST сопровождаться миграционным гайдом и, где возможно, `#[deprecated]` на один минорный релиз. | MUST |
| REQ-API-063 | Семантическое версионирование MUST применяться к `hics-fm-core`, `-vfs`, `-ops`, `-meta`, `-index`, `-config`, `-trash`. | MUST |
| REQ-API-064 | Внутренние крейты (`-backend-local` и т.п.) MAY ломаться в минорных версиях, но MUST быть помечены как внутренние. | MAY |

## 5. Гарантии стабильности

| Что | Гарантия |
|---|---|
| Имена Rust-типов и трейтов публичных крейтов | не меняются в минорных версиях |
| Сигнатуры публичных функций | не меняются в минорных версиях (допустимо добавление параметров через builder/`Default`) |
| Варианты публичных `enum` | `#[non_exhaustive]`; добавление варианта — не breaking |
| QML-типы и их свойства | не удаляются в минорных версиях; добавление — можно |
| QML-модуль версия | `import Hics.Files 1.x` продолжает работать |
| D-Bus интерфейсы | не меняются; расширение — новыми методами/свойствами |
| Формат конфигурации | старые ключи читаются; новые игнорируются старыми версиями |
| Формат плагинов | `api_version` мажор; несовместимые не загружаются |

Политика: **минорный релиз не ломает хостов.** Если очень нужно — новая
мажорная версия модуля (`Hics.Files 2.0`), которая может сосуществовать.

## 6. Политика плагинов

| ID | Требование | Ур. |
|---|---|---|
| REQ-API-070 | Плагины MUST по умолчанию быть выключены и требовать явного включения пользователем. | MUST |
| REQ-API-071 | Плагин MUST объявлять разрешения (`permissions`), и они MUST проверяться на уровне API (не только декларативно). | SHOULD |
| REQ-API-072 | Внешние плагины MUST загружаться из `$XDG_DATA_HOME/hics-fm/plugins/` и `/usr/lib/hics-fm/plugins/`. | MUST |
| REQ-API-073 | Плагин MUST NOT получать доступ к `VfsBackend` напрямую; только через фасад с проверкой разрешений. | MUST |
| REQ-API-074 | Диалог управления плагинами MUST показывать разрешения, версию, автора и источник. | MUST |

## 7. Примеры

### 7.1. Встроить просмотр папки (QML)

```qml
import QtQuick
import Hics.Files 1.0

HicsFolderView {
    uri: "file:///home/user"
    viewMode: HicsFolderView.Details
    onActivated: (uri) => console.log("open", uri)
}
```

### 7.2. Скопировать с прогрессом (Rust)

```rust
use hics_fm_core::{Uri, OpPolicy};
use hics_fm_ops::{FileManager, Operation, OpKind, Progress};

let fm = FileManager::builder().build()?;
let op = Operation::new(OpKind::Copy { mode: Default::default() })
    .sources(vec![Uri::from_path("/data/a")?])
    .target(Uri::from_path("/backup/a")?)
    .policy(OpPolicy::default());

let job = fm.operate(op)?;
for p in job.progress() {          // Stream<Item = Progress>
    println!("{} / {:?}", p.bytes_done, p.bytes_total);
}
job.wait()?;                        // ждёт завершения, уважает отмену
```

### 7.3. Действие-плагин (Rust)

```rust
pub struct OpenInEditor;

impl FileAction for OpenInEditor {
    fn id(&self) -> &'static str { "org.hics.actions.open-in-editor" }
    fn title(&self) -> LocalizedString { t!("action.open_in_editor") }
    fn icon(&self) -> Option<&'static str> { Some("accessories-text-editor") }
    fn applies(&self, ctx: &ActionContext) -> bool {
        ctx.selection.len() == 1 && ctx.mime[0].is_text()
    }
    fn invoke(&self, ctx: &ActionContext) -> Result<ActionOutcome> {
        Ok(ActionOutcome::Spawn(CommandSpec::new("hics-edit")
            .arg(ctx.selection[0].to_path()?)))
    }
}
```

## 8. Крайние случаи

| Ситуация | Поведение |
|---|---|
| Хост уничтожил `FileManager` при активных заданиях | `Drop` отменяет задания, ждёт ≤ 500 мс, логирует незавершённые |
| Хост создал два `FileManager` в одном процессе | Разрешено, но общие кэши и индекс — через `SharedServices`, иначе двойная память и конфликт за индекс (блокировка файла) |
| Плагин загружен дважды | Отказ по `id` |
| Плагин с несовместимым `api_version` | Не загружается, сообщение в список плагинов |
| D-Bus занят другим экземпляром | Активируем его, выходим |
| Хост в embedded-режиме закрыл окно | Вид уничтожается, операции отменяются, файлы не остаются во временных состояниях |
| CLI запросил интерактивный конфликт без TTY | Политика `skip` по умолчанию, код выхода 1 |

## 9. Метрики и приёмка

| Метрика | Цель |
|---|---|
| Покрытие публичного API doc-тестами | 100 % публичных функций |
| Пример-хост в репозитории | собирается и проходит smoke-тест |
| Тест совместимости плагинов | старый плагин собирается и работает с новой минорной версией |
| Время `ShowItems` до подсветки | ≤ 300 мс |
| Время `FileManager::new` | ≤ 20 мс (без индекса) |
| Отсутствие глобального состояния | `grep` по репозиторию не находит `static mut`, `lazy_static!` с runtime, `once_cell` с глобальным сервисом |

## 10. Открытые вопросы

1. Нужен ли `hics-fm-ffi` (C ABI) для встраивания в не-Rust приложения HICS?
   Если да — это отдельный контракт и его надо проектировать сразу.
2. Должен ли `FilePicker` вытеснить `xdg-desktop-portal`-провайдера или
   работать поверх него?
3. Плагины на WASM вместо `.so` — безопаснее, но медленнее и требует
   отдельного рантайма. Решить до 1.0.
4. Нужен ли сетевой протокол управления (для удалённого/веб-использования)?
   Предварительно — нет.

## 11. Ссылки

- `org.freedesktop.FileManager1`: <https://www.freedesktop.org/wiki/Specifications/file-manager-interface/>
- D-Bus specification: <https://dbus.freedesktop.org/doc/dbus-specification.html>
- Rust API Guidelines: <https://rust-lang.github.io/api-guidelines/>
- SemVer: <https://semver.org/lang/ru/>
- CXX-Qt: <https://github.com/KDAB/cxx-qt>