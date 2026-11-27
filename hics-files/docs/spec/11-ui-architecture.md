# 11. UI-архитектура: Rust ↔ QML

> Часть ТЗ «HICS Files». См. [README](README.md).
> Область: мост Rust↔Qt, модель данных, сортировка, выделение, батчинг,
> делегаты, темизация, HiDPI, производительность QML.
> Зависит от: [04](04-architecture.md) §5.1 (C++-шим уже объявлен), [05](05-async-runtime.md), [19](19-performance.md).
> Влияет на: [12](12-views.md), [13](13-interaction.md), [14](14-keyboard.md).

## 1. Назначение и границы

Здесь решается, будет ли приложение отзывчивым при 100 000 записях и
красивым при 100 записях. QML сам по себе не быстрый и не медленный — он
быстрый ровно настолько, насколько дёшев путь «данные → делегат».

Границы: компоновка видов — [12](12-views.md); жесты и DnD —
[13](13-interaction.md); раскладка потоков — [05](05-async-runtime.md).

## 2. Термины

| Термин | Значение |
|---|---|
| **Шим (shim)** | Тонкий C++-класс, наследующий Qt-класс и вызывающий Rust через `cxx`. |
| **Роль (role)** | Именованный атрибут элемента модели, доступный в делегате как `model.<role>`. |
| **`RowSnapshot`** | Предвычисленная строка модели: имя, размер, тип, флаги, ключи сортировки. |
| **Батч-уведомление** | Один сигнал `rowsInserted`/`dataChanged` на диапазон, а не на элемент. |
| **Проекция** | Qt-модель как отражение Rust-состояния, без собственного хранения. |
| **Интернирование** | Повторное использование одного объекта строки для одинаковых значений. |

## 3. Модель

### 3.1. Выбор моста

| Вариант | QObject/QML | `QAbstractItemModel` | Стоимость вызова | Зрелость | Вердикт |
|---|---|---|---|---|---|
| **CXX-Qt** (`cxx-qt` 0.7+) | да, `#[qobject]`, `#[qproperty]`, `#[qinvokable]`, `qsignal` | **нет** — нужен C++-шим | ~150 нс на `Q_INVOKABLE` `[ТРЕБУЕТ ЗАМЕРА]` | зрелый, KDAB | **ADOPT** |
| `qmetaobject-rs` | да, `qt_base_class!`, `qt_method!`, `qt_property!` | нет | ~150 нс | зрелый, меньше фич | **ADOPT как план Б** |
| Чистый C++ + `cxx` | да, всё руками | да | ~20 нс на `extern "C"` | максимальный контроль | **ADOPT для модели** |
| `rust-qt-binding-generator` | ограниченно | нет | — | заброшен | **REJECT** |
| `rutie` | Ruby, не Qt | — | — | не подходит | **REJECT** |

**Решение:** гибрид.

- Всё, что «контроллеры» (`AppController`, `OperationController`, …) —
  CXX-Qt: он даёт `Q_PROPERTY`/`Q_INVOKABLE`/сигналы почти без шаблонного кода.
- Модель (`FolderModel`) — **ручной C++-шим** поверх `cxx`, потому что
  `QAbstractItemModel` требует переопределения виртуальных методов, а CXX-Qt
  генерирует только `QObject`-производные без виртуальных override'ов.

Это не компромисс, а разделение: CXX-Qt там, где он экономит время, `cxx`
там, где нужна каждая наносекунда.

### 3.2. Слои

```mermaid
graph TD
  QML[QML: FolderView, Delegates, Panels]
  SHIM[C++: RustFolderModelShim : QAbstractItemModel]
  CTRL[C++/CXX-Qt: AppController, SelectionController, ...]
  RDOM[Rust: FolderModelCore — Vec<RowSnapshot>, sort keys, selection]
  RENG[Rust: Vfs + Ops + Meta]

  QML -->|data(), index, roles| SHIM
  QML -->|invokable, property| CTRL
  SHIM -->|extern C: row_snapshot(i)| RDOM
  SHIM -->|signals| RDOM
  CTRL --> RDOM
  RDOM --> RENG
```

### 3.3. `RowSnapshot` — центральный тип производительности

```rust
#[repr(C)]
pub struct RowSnapshot {
    pub id: u64,                 // EntryId
    pub name_off: u32,           // смещение в строковой арене
    pub name_len: u16,
    pub flags: RowFlags,         // DIR|SYMLINK|HIDDEN|BROKEN|READONLY|EXEC|SELECTED
    pub size: u64,               // u64::MAX = неизвестно (папка, ленивый statx)
    pub mtime: i64,              // unix seconds, i64::MIN = неизвестно
    pub size_str_off: u32,       // предформатированная строка (интернирована)
    pub size_str_len: u8,
    pub icon_id: u16,            // индекс в таблице иконок
    pub mime_id: u16,            // индекс в таблице MIME
    pub sort_key: u32,           // индекс в арене ключей сортировки
}

#[repr(C)]
pub struct RowFlags(u16);
impl RowFlags {
    pub const DIR: Self = Self(1 << 0);
    pub const SYMLINK: Self = Self(1 << 1);
    pub const HIDDEN: Self = Self(1 << 2);
    pub const BROKEN: Self = Self(1 << 3);
    pub const READONLY: Self = Self(1 << 4);
    pub const EXEC: Self = Self(1 << 5);
    pub const LAZY_STAT: Self = Self(1 << 6);   // размер/дата ещё не получены
}
```

Ключевое:

- `RowSnapshot` — **32 байта** (проверяется тестом `size_of`). 100 000 строк
  = 3.2 МиБ. Это позволяет держать миллион записей в ~32 МиБ.
- Строки **не хранятся в snapshot**, а лежат в общей арене, нарезанной
  интернированием: `"Documents"` встречается 1 раз, сколько бы раз ни
  повторялось.
- Предформатированные строки размера (`"1.2 MiB"`) тоже интернированы —
  в каталоге из 10 000 файлов уникальных размеров обычно < 500.
- `data()` **не пересекает FFI**: шим получает `&RowSnapshot` и копирует
  скаляр в `QVariant`; строка берётся из уже материализованного `QString`,
  закэшированного на строку (lazy).

### 3.4. Роли

```rust
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum Role {
    Name = Qt::UserRole as i32 + 1,
    Size,
    SizeBytes,
    TypeName,
    MimeType,
    IconName,
    Modified,
    Created,
    Accessed,
    Permissions,
    Owner,
    Group,
    LinkTarget,
    Path,
    Tags,
    Rating,
    Comment,
    IsDir,
    IsSymlink,
    IsHidden,
    IsSelected,
    IsBroken,
    ThumbnailKey,
    ItemCount,
}
```

Требования:

| ID | Требование | Ур. |
|---|---|---|
| REQ-UI-001 | Значения `Role` MUST быть стабильны между версиями (это публичный контракт QML). | MUST |
| REQ-UI-002 | Добавление роли MUST быть в конец; удаление — только в мажорной версии. | MUST |
| REQ-UI-003 | `roleNames()` MUST возвращать статический `QHash`, созданный один раз. | MUST |
| REQ-UI-004 | Тяжёлые роли (миниатюра, размер папки, xattr) MUST отдавать плейсхолдер и MUST NOT выполнять I/O. | MUST |

### 3.5. Батчирование

Все мутации модели идут через `ModelUpdate`:

```rust
pub enum ModelUpdate {
    Reset { generation: DirGeneration },
    Insert { at: u32, rows: Vec<RowSnapshot> },
    Remove { at: u32, count: u32 },
    Update { at: u32, count: u32, roles: RoleMask },
    Reordered { permutation: Vec<u32> },   // после сортировки
    FilterChanged { visible: Vec<u32> },
}
```

Правила:

| ID | Требование | Ур. |
|---|---|---|
| REQ-UI-010 | Вставки MUST приходить батчами 256–1024 строки. | MUST |
| REQ-UI-011 | Сортировка MUST использовать `layoutAboutToBeChanged` + `changePersistentIndex` + `layoutChanged`, а не `reset`. | MUST |
| REQ-UI-012 | Изменение одной строки MUST использовать `dataChanged` с точным диапазоном и списком ролей. | MUST |
| REQ-UI-013 | `beginResetModel` MUST использоваться только при смене каталога. | MUST |
| REQ-UI-014 | Обновления MUST коалесироваться: не чаще 1 раза в 16 мс. | MUST |

Почему `layoutChanged`, а не `reset`: `reset` сбрасывает выделение, позицию
скролла и состояние inline-редактирования. Пользователь, нажавший «сортировать
по размеру», не должен терять выделение.

### 3.6. Сортировка и фильтрация — в Rust

`QSortFilterProxyModel` отвергнут: он делает `QModelIndex`-маппинг на
каждый доступ и `QVariant`-сравнения; на 100 000 строк это единицы
секунд `[ТРЕБУЕТ ЗАМЕРА]` и плохо работает с кастомными ключами.

Наш подход:

```rust
pub struct ViewIndex {
    /// Порядок отображения: индексы в storage.
    order: Vec<u32>,
    /// Ключи сортировки для каждого элемента (интернированы).
    keys: Vec<SortKeyRef>,
    /// Фильтр: битовая карта видимости.
    visible: BitVec,
    /// Обратный маппинг storage→view для быстрых обновлений.
    view_of: Vec<u32>,
}

impl ViewIndex {
    pub fn rebuild(&mut self, storage: &[RowSnapshot], cmp: &SortSpec, filter: &Filter) { … }
    pub fn incremental_insert(&mut self, storage_idx: u32, cmp: &SortSpec) { … }
    pub fn apply_filter(&mut self, storage: &[RowSnapshot], filter: &Filter) -> Vec<Range> { … }
}
```

Алгоритмы:

- **Полная сортировка:** `sort_unstable_by` по композитному ключу
  `(is_dir_desc, collated_name, size, mtime)`.
- **Ключ сортировки:** предвычисляется один раз при загрузке строки:
  natural-sort-нормализация имени (`file2` → `file\x00\x02`) + folded-форма.
  Collation через ICU — только для режима «по локали»; дефолт — natural
  sort по байтам с числовыми сегментами (быстро, предсказуемо).
- **Инкрементальная вставка:** бинарный поиск + `Vec::insert` (O(n) memmove,
  но memmove 100k × 4 байта = 400 КБ, ~20 мкс — приемлемо), либо «грязная»
  зона, досортировываемая на границе батча.
- **Фильтр:** линейный проход по `visible` (битовая карта), затем
  `dataChanged` на диапазоны. Не пересобираем `order`.

Требования:

| ID | Требование | Ур. |
|---|---|---|
| REQ-UI-020 | Сортировка 100 000 MUST укладываться в 120 мс. | MUST |
| REQ-UI-021 | Фильтрация 100 000 MUST укладываться в 50 мс на нажатие. | MUST |
| REQ-UI-022 | Natural sort MUST корректно обрабатывать `file.2.txt` < `file.10.txt`. | MUST |
| REQ-UI-023 | Сортировка MUST быть стабильной по `EntryId` при равных ключах. | MUST |
| REQ-UI-024 | Смена режима сортировки MUST NOT сбрасывать выделение и скролл к тому же элементу. | MUST |

### 3.7. Выделение

Живёт в Rust, потому что от него зависят операции, DnD и undo.

```rust
pub struct Selection {
    items: BTreeSet<EntryId>,
    anchor: Option<EntryId>,
    lead: Option<EntryId>,
    generation: DirGeneration,
}

impl Selection {
    pub fn click(&mut self, id: EntryId, mode: ClickMode, view: &ViewIndex) { … }
    pub fn range(&mut self, from: EntryId, to: EntryId, view: &ViewIndex) { … }
    pub fn retain_existing(&mut self, storage: &[RowSnapshot]) { … }
}
```

Правила:

| ID | Требование | Ур. |
|---|---|---|
| REQ-UI-030 | Выделение MUST сохраняться при обновлении каталога для существующих `EntryId`. | MUST |
| REQ-UI-031 | Выделение MUST сохраняться при сортировке и фильтрации. | MUST |
| REQ-UI-032 | Anchor и lead MUST обновляться по правилам платформы (§4 в [13](13-interaction.md)). | MUST |
| REQ-UI-033 | В QML выделение доступно как роль `IsSelected` и как `SelectionController` с методами. | MUST |
| REQ-UI-034 | `QItemSelectionModel` MUST NOT использоваться как источник истины (только как адаптер, если понадобится). | SHOULD |

### 3.8. Мост событий: путь в Qt main thread

```rust
pub fn emit_on_main<F: FnOnce() + Send + 'static>(f: F) {
    // C++: hics_invoke_on_main(Box<dyn FnOnce>)
    unsafe { hics_qt_invoke_on_main(Box::into_raw(Box::new(f)) as *mut c_void) };
}
```

В C++:

```cpp
extern "C" void hics_qt_invoke_on_main(void* fn) {
    auto* f = static_cast<std::function<void()>*>(fn);
    QMetaObject::invokeMethod(qApp, [f]() {
        (*f)();
        delete f;
    }, Qt::QueuedConnection);
}
```

Требования:

| ID | Требование | Ур. |
|---|---|---|
| REQ-UI-040 | Все мутации модели MUST происходить в Qt main thread. | MUST |
| REQ-UI-041 | Передача MUST использовать `Qt::QueuedConnection`, не `DirectConnection`. | MUST |
| REQ-UI-042 | Очередь событий MUST иметь предел (256 батчей); при переполнении продюсер ждёт. | MUST |
| REQ-UI-043 | Время между сменой каталога и `beginResetModel` MUST быть ≤ 1 кадра. | SHOULD |

### 3.9. Делегаты

Требования к делегату (проверяются ревью и тестом):

| ID | Требование | Ур. |
|---|---|---|
| REQ-UI-050 | Делегат MUST NOT выполнять I/O и MUST NOT создавать объекты дороже 100 мкс в `Component.onCompleted`. | MUST |
| REQ-UI-051 | Делегат MUST NOT содержать более 12 биндингов. | SHOULD |
| REQ-UI-052 | Делегат MUST использовать `required property` и `pragma ComponentBehavior: Bound`. | MUST |
| REQ-UI-053 | Иконки и миниатюры MUST идти через `QQuickImageProvider` с `requestTexture`, а не через `Image` с `source: "file://…"`. | MUST |
| REQ-UI-054 | Анимации в делегате MUST ограничиваться `opacity`/`transform`; `Behavior` на каждом элементе MUST NOT использоваться. | MUST |
| REQ-UI-055 | Делегат MUST NOT содержать `Loader` без `asynchronous: true`. | MUST |

Обоснование `QQuickImageProvider`: `Image { source: "file://…" }` создаёт
`QQuickPixmap` на каждый элемент, грузит асинхронно, но декодирует в
основном потоке при `requestImage`. Провайдер с `requestTexture` отдаёт
уже готовую текстуру из нашего кэша, без декодирования.

### 3.10. Темизация

Токены, а не «цвета по месту»:

```qml
// Theme.qml (синглтон)
pragma Singleton
import QtQuick

QtObject {
    readonly property QtObject color: QtObject {
        readonly property color bg:        "#1b1b1f"
        readonly property color bgAlt:     "#202024"
        readonly property color surface:   "#26262c"
        readonly property color text:      "#e6e6e9"
        readonly property color textDim:   "#a0a0a8"
        readonly property color accent:    "#4c8dff"
        readonly property color danger:    "#ff5c5c"
        readonly property color border:    "#34343c"
    }
    readonly property QtObject radius: QtObject { readonly property int s: 4; readonly property int m: 8; readonly property int l: 12 }
    readonly property QtObject space:  QtObject { readonly property int xs: 2; readonly property int s: 4; readonly property int m: 8; readonly property int l: 16; readonly property int xl: 24 }
    readonly property QtObject motion: QtObject { readonly property int fast: 120; readonly property int normal: 200 }
    readonly property string density: "comfortable"   // compact | comfortable
}
```

Источник значений в HICS — не наши константы, а палитра оболочки
(`$XDG_STATE_HOME/hics/scheme.json`, см. `F-13` и [18](18-system-integration.md) §4.8.1):
`colours.primary` → `Theme.mPrimary` и т. д., 1:1 по именам ролей. High contrast
и вычисление прозрачности — наши; превью темы оболочки мы не повторяем.

Требования:

| ID | Требование | Ур. |
|---|---|---|
| REQ-UI-060 | Все цвета, радиусы, отступы и длительности анимаций MUST браться из `Theme`. | MUST |
| REQ-UI-074 | `Theme` MUST заполняться из палитры HICS при её наличии и MUST иметь встроенный fallback при отсутствии файла. | MUST |
| REQ-UI-075 | Горячая смена палитры MUST NOT пересоздавать делегаты: меняются только значения токенов, привязанные свойства обновляются. | MUST |
| REQ-UI-061 | Тема MUST переключаться без перезапуска. | MUST |
| REQ-UI-062 | Тема MUST следовать системной (`QStyleHints::colorScheme`), с возможностью ручного выбора. | MUST |
| REQ-UI-063 | High contrast режим MUST обеспечивать контраст ≥ 4.5:1 (текст) и ≥ 3:1 (UI). | MUST |
| REQ-UI-064 | Плотность (compact/comfortable) MUST менять высоту строки и отступы, но не ломать раскладку. | SHOULD |

### 3.11. HiDPI

| ID | Требование | Ур. |
|---|---|---|
| REQ-UI-070 | Иконки MUST растрироваться в физическом размере (`size * dpr`), а не масштабироваться из 16 px. | MUST |
| REQ-UI-071 | Кэш иконок MUST быть по ключу `(icon_name, logical_size, dpr, theme)`. | MUST |
| REQ-UI-072 | При смене `dpr` (перемещение окна между мониторами) MUST инвалидироваться кэш иконок и миниатюр. | MUST |
| REQ-UI-073 | Линии толщиной 1 px MUST рисоваться по пиксельной сетке при целочисленном dpr. | SHOULD |

### 3.12. Производительность QML: чек-лист

| Приём | Эффект |
|---|---|
| `QSG_RENDER_LOOP=threaded` (дефолт Qt) | рендер не блокирует event loop |
| `reuseItems: true` в `ListView` | меньше GC и создания объектов |
| `cacheBuffer` ≈ 2 экрана | меньше создания при быстром скролле |
| `layer.enabled` только для статичных блоков | меньше перерисовки, но больше памяти GPU |
| Никаких `Behavior` в делегатах | меньше активных анимаций |
| `opacity`/`transform` вместо `width`/`height` | анимации без re-layout |
| `visible: false` вместо `opacity: 0` для тяжёлых | невидимое не рендерится |
| `Loader` с `asynchronous` | не блокирует кадр |
| Никаких `console.log` в горячем пути | ×10 к времени кадра |

## 4. Требования (сводно)

| ID | Требование | Ур. |
|---|---|---|
| REQ-UI-100 | QML MUST NOT обращаться к ФС, процессам и сети напрямую. | MUST |
| REQ-UI-101 | QML MUST NOT использовать `FolderListModel`, `Qt.labs.platform.FileDialog`, `XMLHttpRequest` к `file://`. | MUST |
| REQ-UI-102 | Все публичные QML-типы MUST быть зарегистрированы в одном месте и версионированы. | MUST |
| REQ-UI-103 | Стоимость `data()` MUST быть ≤ 1 мкс (медиана) и MUST NOT пересекать FFI. | MUST |
| REQ-UI-104 | Батчирование MUST применяться ко всем мутациям. | MUST |
| REQ-UI-105 | Приложение MUST держать p99 кадра ≤ 16.7 мс при скролле 100 000 строк. | MUST |

## 5. Детали реализации C++-шима

```cpp
QVariant FolderModelShim::data(const QModelIndex& idx, int role) const {
    if (!idx.isValid()) return {};
    const RowSnapshot& r = rust_row(d->core, idx.row());
    switch (role) {
        case NameRole:        return d->name(idx.row());      // из кэша QString
        case SizeRole:        return d->sizeText(idx.row());
        case SizeBytesRole:   return QVariant::fromValue<qulonglong>(r.size);
        case IsDirRole:       return bool(r.flags & RowFlags_DIR);
        case IconNameRole:    return d->iconName(r.icon_id);
        case ModifiedRole:    return d->mtime(idx.row());
        default:              return {};
    }
}
```

Кэш строк:

```cpp
struct RowCache {
    QString name;     // лениво, один раз
    QString sizeText;
    QString modified;
    bool nameLoaded = false, sizeLoaded = false, dateLoaded = false;
};
```

Кэш живёт в C++ (не в Rust), потому что `QString` — Qt-тип; но
**заполняется из уже подготовленных данных**, без вызова Rust.

## 6. Крайние случаи

| Ситуация | Поведение |
|---|---|
| Модель меняется во время анимации удаления | анимация привязана к `EntryId`, а не к `index`; при исчезновении — короткое затухание |
| Удалён выделенный элемент | выделение пересчитывается, фокус переходит к соседу |
| Inline rename + внешнее изменение того же файла | конфликт: показываем «файл изменён на диске», предлагаем перечитать или перезаписать |
| DnD во время сортировки | операция приостанавливает ре-сорт до завершения DnD |
| Огромный каталог + активный фильтр | фильтр применяется к `RowSnapshot` без I/O; счётчик «N из M» |
| Смена темы на лету | `Theme` — синглтон с `NOTIFY`; делегаты перекрашиваются без пересоздания |
| Смена DPI на лету | инвалидация кэшей иконок/миниатюр, `Image.provider` перезапрашивает |
| QML-ошибка в делегате | логируется, делегат показывает placeholder; приложение не падает |

## 7. Метрики и приёмка

| Метрика | Цель | Как |
|---|---|---|
| Время `data()` (медиана) | ≤ 1 мкс | микробенч на 100k |
| p99 кадра при скролле 100k | ≤ 16.7 мс | `qmlprofiler` |
| Создание делегата | ≤ 100 мкс | замер в `Component.onCompleted` |
| Сортировка 100k | ≤ 120 мс | бенч |
| Фильтрация 100k | ≤ 50 мс | бенч |
| Биндингов в делегате строки | ≤ 12 | статический анализ QML |
| Память модели на 100k | ≤ 8 МиБ (snapshots + арены) | `heaptrack` |

## 8. Открытые вопросы

1. Нужен ли `TableView` из Qt 6.5 или собственная реализация на `ListView`
   с колонками? `TableView` молодой, но даёт колонки из коробки.
2. `QItemSelectionModel` как адаптер для `TableView.selectionModel` — нужен
   ли, если у нас своя модель выделения?
3. Интернирование строк: своя арена или `string-interner`-крейт? Влияет на
   сложность и на скорость освобождения.
4. Нужен ли `QML_ELEMENT`-реэкспорт value-типов (`SortSpec`, `Filter`) для
   удобства QML, или достаточно строковых/enum-параметров?

## 9. Ссылки

- Qt Model/View: <https://doc.qt.io/qt-6/model-view-programming.html>
- Qt Quick Performance: <https://doc.qt.io/qt-6/qtquick-performance.html>
- `QQuickImageProvider`: <https://doc.qt.io/qt-6/qquickimageprovider.html>
- CXX-Qt: <https://github.com/KDAB/cxx-qt>
- `qmetaobject-rs`: <https://github.com/woboq/qmetaobject-rs>
- `cxx`: <https://cxx.rs/>
- `pragma ComponentBehavior`: <https://doc.qt.io/qt-6/qtqml-syntax-objectattributes.html>