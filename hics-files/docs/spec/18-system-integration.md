# 18. Интеграция с системой и HICS

> Часть ТЗ «HICS Files». См. [README](README.md).
> Область: порталы, D-Bus, монтирование, приложения по умолчанию, Wayland,
> уведомления, сессия, интеграция с HICS.
> Зависит от: [06](06-vfs.md), [15](15-places-bookmarks-tags.md), [24](24-api-for-hics.md).
> Влияет на: [00](00-vision.md) §3.3, [20](20-security.md).

## 1. Назначение и границы

Файловый менеджер — самый «системный» из десктопных продуктов: он монтирует
диски, открывает чужие приложения, отдаёт файлы другим программам и сам
является целью вызовов извне. Этот документ фиксирует все точки контакта
с системой.

Границы: D-Bus-интерфейсы самого приложения — [24](24-api-for-hics.md) §3.6;
безопасность — [20](20-security.md).

## 2. Термины

| Термин | Значение |
|---|---|
| **Портал** | `xdg-desktop-portal` — D-Bus-посредник, дающий sandbox-приложениям доступ к системе. |
| **`FileManager1`** | Стандартный D-Bus-интерфейс «покажи файл/папку/свойства». |
| **`udisks2`** | D-Bus-сервис управления блочными устройствами и монтированием. |
| **`logind`** | `systemd-logind` — сессии, питание, блокировка. |
| **Activation token** | Маркер, позволяющий окну корректно получить фокус в Wayland. |
| **`xdg-toplevel-drag`** | Wayland-протокол перетаскивания целого окна (например, вкладки). |
| **Tray / StatusNotifierItem** | Иконка в системном лотке. |

## 3. Модель

### 3.1. Карта интеграций

```mermaid
graph TD
  FM[HICS Files]
  FM -->|D-Bus| P1[xdg-desktop-portal<br/>FileChooser, OpenURI, Trash]
  FM -->|D-Bus| P2[org.freedesktop.FileManager1<br/>ShowItems/ShowFolders]
  FM -->|D-Bus| P3[udisks2<br/>тома, монтирование]
  FM -->|D-Bus| P4[login1<br/>сон, выключение]
  FM -->|D-Bus| P5[notifications<br/>прогресс, завершение]
  FM -->|D-Bus| P6[Secret Service<br/>креденшелы сети]
  FM -->|D-Bus| P7[polkit<br/>привилегированные операции]
  FM -->|файлы| S1[mimeapps.list<br/>приложения по умолчанию]
  FM -->|файлы| S2[desktop entries<br/>Open With, Actions]
  FM -->|файлы| S3[icon theme<br/>иконки]
  FM -->|Wayland| W1[xdg-activation<br/>фокус]
  FM -->|Wayland| W2[wl_data_device<br/>DnD]
  FM -->|Wayland| W3[xdg-toplevel-drag<br/>перетаскивание вкладки]
  FM -->|HICS| H1[контракт оболочки]
```

### 3.2. Что считается «системой», а что — «HICS»

| Слой | Реализуется через | Меняется ли в HICS |
|---|---|---|
| Стандарты freedesktop | прямые API/D-Bus | нет |
| Портал | D-Bus | нет (но может быть свой бэкенд) |
| udisks2 / logind / polkit | D-Bus | нет |
| Тема (цвета) | M3-роли из `$XDG_STATE_HOME/hics/scheme.json` + наши high-contrast/alpha | да, но схема стабильна |
| Тема (радиусы, отступы, тайминги) | токены оболочки (`Style`/`Tokens`) | да |
| Провайдер поиска в оболочке | не требуется: оболочка ищет приложения и файлы сама | — |
| Меню/панель задач | `hics-launch` для запуска приложений | да |
| Уведомления | freedesktop + расширение HICS | частично |

Требование: **HICS-специфика MUST быть за трейтами в `hics-fm-hics`**,
а не `#[cfg]` в ядре (`ARCH-SKELETON` §A).

## 4. Требования

### 4.1. Портал

| ID | Требование | Ур. |
|---|---|---|
| REQ-INT-001 | Приложение MUST работать в Flatpak/sandbox, используя `xdg-desktop-portal` для доступа вне sandbox. | MUST |
| REQ-INT-002 | Приложение MUST NOT требовать портал при работе вне sandbox; портал — предпочтительный, но не единственный путь. | MUST |
| REQ-INT-003 | Отсутствие портала MUST приводить к деградации (свой диалог/свой доступ), а не к ошибке. | MUST |
| REQ-INT-004 | `org.freedesktop.portal.FileChooser` MUST использоваться для «открыть снаружи», если приложение в sandbox. | SHOULD |
| REQ-INT-005 | `org.freedesktop.portal.Trash` MUST использоваться, если прямая запись в `~/.local/share/Trash` недоступна. | SHOULD |
| REQ-INT-006 | `org.freedesktop.portal.OpenURI` MUST использоваться для запуска внешних приложений из sandbox. | SHOULD |

### 4.2. `org.freedesktop.FileManager1`

| ID | Требование | Ур. |
|---|---|---|
| REQ-INT-020 | Интерфейс MUST быть реализован полностью: `ShowItems`, `ShowFolders`, `ShowItemProperties`. | MUST |
| REQ-INT-021 | `ShowItems` MUST открыть окно с выделенными элементами; при нескольких путях — в одном окне. | MUST |
| REQ-INT-022 | `ShowFolders` MUST открыть каждый путь; при > 5 путях — ограничить и уведомить. | MUST |
| REQ-INT-023 | `ShowItemProperties` MUST открыть диалог свойств (для одного) или список (для нескольких). | MUST |
| REQ-INT-024 | Вызовы MUST быть идемпотентны и MUST NOT создавать дубликаты окон для одного URI. | SHOULD |
| REQ-INT-025 | Все методы MUST иметь `startup_id`-параметр и MUST использовать его для активации (Wayland). | MUST |

### 4.3. Монтирование и устройства

| ID | Требование | Ур. |
|---|---|---|
| REQ-INT-040 | Монтирование MUST идти через `udisks2` (`Filesystem.Mount`), с polkit-авторизацией. | MUST |
| REQ-INT-041 | Размонтирование MUST обрабатывать `EBUSY`: определять держателей (`fuser`/`lsof` через вызов или `/proc/*/fd`) и предлагать закрыть/подождать. | MUST |
| REQ-INT-042 | Приложение MUST NOT выполнять `mount(8)` от имени пользователя. | MUST |
| REQ-INT-043 | Автомонтирование съёмных носителей MUST быть опцией (по умолчанию — как в системе). | SHOULD |
| REQ-INT-044 | Извлечение MUST быть доступно и из панели мест, и из контекстного меню, и по клавиатуре. | MUST |
| REQ-INT-045 | Сетевые ФС, смонтированные системой, MUST отображаться как обычные каталоги (без особого «сетевого» вида). | SHOULD |

### 4.4. Приложения по умолчанию и «Открыть с»

| ID | Требование | Ур. |
|---|---|---|
| REQ-INT-060 | Определение приложения по умолчанию MUST идти по mime-apps 1.0.1: `mimeapps.list` (added/removed/default), `[Default Applications]`. | MUST |
| REQ-INT-061 | При отсутствии явного дефолта MUST использоваться первый в списке `MimeType=` из `.desktop` по правилам спецификации. | MUST |
| REQ-INT-062 | «Открыть с» MUST показывать только приложения, чей `MimeType` включает тип файла, плюс «Другое приложение…». | MUST |
| REQ-INT-063 | Запуск MUST использовать `Exec` с корректной подстановкой `%f`/`%F`/`%u`/`%U`/`%i`/`%c`/`%k` и MUST NOT использовать shell. | MUST |
| REQ-INT-064 | `Terminal=true` MUST запускать приложение в терминале (нашем или системном). | MUST |
| REQ-INT-065 | `TryExec` MUST проверяться перед показом пункта. | SHOULD |
| REQ-INT-066 | `Actions` из `.desktop` MUST появляться в контекстном меню (например, «Открыть в новом окне»). | SHOULD |
| REQ-INT-067 | Смена приложения по умолчанию MUST сохраняться в `mimeapps.list` пользователя. | SHOULD |

### 4.5. Уведомления и прогресс

| ID | Требование | Ур. |
|---|---|---|
| REQ-INT-080 | Длительные операции MUST показывать прогресс в уведомлении (notification spec 1.3, `hints: progress`). | SHOULD |
| REQ-INT-081 | Завершение операции MUST показывать уведомление с действиями «Открыть папку» и «Отменить» (undo). | SHOULD |
| REQ-INT-082 | Прогресс MUST также отображаться в панели задач/доке, если среда поддерживает (`com.canonical.Unity.LauncherEntry` или HICS-эквивалент). | MAY |
| REQ-INT-083 | Уведомления MUST NOT спамить: не более одного обновления в 500 мс. | MUST |

### 4.6. Сессия, питание, завершение

| ID | Требование | Ур. |
|---|---|---|
| REQ-INT-100 | По `logind.PrepareForSleep(true)` MUST ставиться пауза фоновым задачам и чекпоинт журнала. | MUST |
| REQ-INT-101 | При `PrepareForSleep(false)` MUST выполняться ре-валидация открытых каталогов и монтирований. | MUST |
| REQ-INT-102 | По `SIGTERM` MUST сохраняться сессия и MUST завершаться операции (или отменяться) за ≤ 2 с. | MUST |
| REQ-INT-103 | Сессия MUST сохраняться при выходе и восстанавливаться при старте (окна, вкладки, панели, позиции, режимы вида). | MUST |
| REQ-INT-104 | Восстановление MUST быть устойчивым: если путь исчез, вкладка открывается на ближайшем существующем предке с пометкой. | MUST |

### 4.7. Wayland (единственная платформа)

Целевой композитор — **Hyprland 0.56.2+**. X11-путь не реализуется
(`REQ-UX-025`); XWayland-приложения — обычные клиенты, DnD с ними идёт через
Wayland-протокол композитора, отдельного кода у нас нет.

| ID | Требование | Ур. |
|---|---|---|
| REQ-INT-120 | Активация окна MUST использовать `xdg-activation-v1` с токеном, полученным из D-Bus/CLI. | MUST |
| REQ-INT-121 | Без токена окно MUST NOT пытаться «украсть» фокус; вместо этого — уведомление или подсветка в панели задач. | MUST |
| REQ-INT-122 | DnD MUST работать через `wl_data_device`; MUST NOT использоваться глобальные координаты. | MUST |
| REQ-INT-123 | Перетаскивание вкладки между окнами MUST использовать `xdg-toplevel-drag`, если композитор его отдаёт; иначе — DnD с URI. | SHOULD |
| REQ-INT-124 | Позиционирование диалогов MUST быть относительно родительского окна (нет глобальных координат). | MUST |
| REQ-INT-125 | Скриншоты/шаринг (если появятся) MUST идти через портал, а не через прямой захват. | MUST |
| REQ-INT-126 | Приложение MUST NOT требовать X11-расширений, `_NET_WM_*`-подсказок и `XDND`; их отсутствие MUST NOT быть ошибкой. | MUST |
| REQ-INT-127 | Геометрия окна MUST сохраняться без учёта абсолютной позиции: Wayland её не гарантирует; при восстановлении допустимо, что композитор разместит окно сам. | MUST |

### 4.8. HICS

Основано на фактическом состоянии оболочки (`F-11`, `F-13`): Hyprland +
Quickshell, Qt 6.9, GPL-3.0. Файловый менеджер **не является модулем оболочки** —
автор явно исключил его из проекта, поэтому интеграция идёт через стандарты и
несколько явных контрактов.

#### 4.8.1. Палитра

Источник — **`$XDG_STATE_HOME/hics/scheme.json`** (по умолчанию
`~/.local/state/hics/scheme.json`). **Не** `~/.config/hics/`: там настройки
оболочки, а палитра живёт в `state`. Файл пишется атомарно, поэтому чтение
безопасно без блокировок.

```json
{ "name": "catppuccin-mocha", "flavour": "mocha", "mode": "dark",
  "accent": "default", "variant": "tonalspot", "paletteVersion": 3,
  "colours": { "primary": "cba6f7", "surface": "1e1e2e", "onSurface": "cdd6f4" } }
```

| ID | Требование | Ур. |
|---|---|---|
| REQ-INT-140 | Палитра MUST читаться из `$XDG_STATE_HOME/hics/scheme.json`; чтение из `$XDG_CONFIG_HOME/hics/` MUST NOT использоваться как источник цветов. | MUST |
| REQ-INT-141 | Запись MUST отслеживаться (inotify: `IN_MOVED_TO`/`IN_CLOSE_WRITE`) с дебаунсом 150 мс, тема MUST применяться без перезапуска. | MUST |
| REQ-INT-142 | Чтение MUST быть устойчивым к гонке с атомарной записью: файл читается целиком, ошибка парсинга не фатальна (сохраняется предыдущая палитра), частичная палитра не применяется. | MUST |
| REQ-INT-143 | Роли MUST отображаться 1:1 по именам: `colours.primary` → `Theme.mPrimary`, `colours.surface` → `Theme.mSurface`, `colours.onSurface` → `Theme.mOnSurface`, `colours.outline` → `Theme.mOutline` и т.д. Дополнительно MUST быть доступны канонические M3-имена без префикса `m`. | MUST |
| REQ-INT-144 | Значения MUST валидироваться как HEX без `#` (6 знаков); невалидная роль MUST NOT ломать тему — используется значение из встроенного fallback для этой роли, факт логируется. | MUST |
| REQ-INT-145 | Если файл отсутствует, недоступен или содержит упрощённый формат из трёх цветов (`background`/`foreground`/`accent`), приложение MUST вывести остальные роли тем же алгоритмом, что оболочка (контраст и смешивание), либо применить встроенную палитру. | MUST |
| REQ-INT-146 | При отсутствии файла `mode` MUST браться из `QStyleHints::colorScheme`. | MUST |
| REQ-INT-147 | `paletteVersion` и неизвестные поля MUST сохраняться и игнорироваться, а не вызывать ошибку (forward compatibility). | MUST |
| REQ-INT-148 | High contrast MUST реализовываться нами из базовой палитры (оболочка его не публикует); MUST NOT утверждаться, что он совпадает с режимом оболочки. | MUST |
| REQ-INT-149 | Прозрачность и коррекция слоёв (`tPalette`-эквивалент) MUST вычисляться нами; MUST NOT утверждаться попиксельное совпадение с оболочкой. | MUST |
| REQ-INT-150 | Во время превью темы в настройках оболочки приложение MUST показывать **сохранённую** палитру; это ограничение MUST быть задокументировано в пользовательской документации, а не выдаваться за дефект. | MUST |
| REQ-INT-151 | Приложение MUST NOT писать в `scheme.json`, `~/.config/hics/` или `~/.config/hypr/scheme/current.lua`. | MUST NOT |

Проверяемая граница честности: файл даёт **базовые** цвета. Точное текущее
оформление оболочки включает high contrast, превью темы и вычисленные
прозрачные слои — они живут в QML-синглтоне `Colours` и наружу не отдаются
(`F-13`).

#### 4.8.2. Остальные контракты

| ID | Требование | Ур. |
|---|---|---|
| REQ-INT-160 | Масштаб, отступы, скругления и тайминги MUST читаться из токенов оболочки (её `Style`/`Tokens`) или повторять их значения; MUST NOT задаваться независимо «на глаз». | SHOULD |
| REQ-INT-161 | Приложение MUST поддерживать запуск с параметрами `--uri`, `--select`, `--new-window`, `--tab`. | MUST |
| REQ-INT-162 | HICS-специфичный код MUST быть изолирован в `hics-fm-hics`; ядро MUST NOT знать о HICS. | MUST |
| REQ-INT-163 | При отсутствии HICS приложение MUST работать в обычном Wayland-окружении без ошибок и с дефолтной палитрой. | MUST |
| REQ-INT-164 | «Открыть с» и `Terminal=true` MUST использовать `hics-launch -- PROG ARGS…`, если он присутствует в `PATH`; MUST NOT использоваться shell-интерполяция (контракт `hics-launch`: аргументы массивом, раскрытие переменных отключено). | MUST |
| REQ-INT-165 | При отсутствии `hics-launch` MUST применяться прямой `posix_spawn` с массивом аргументов и без наследования неотфильтрованного окружения. | MUST |
| REQ-INT-166 | `org.freedesktop.FileManager1` MUST быть реализован: оболочка использует «стандартные интерфейсы установленных файловых менеджеров» для значков рабочего стола. | MUST |
| REQ-INT-167 | Модель внешних плагинов MUST следовать прецеденту `hics-2`: изолированный worker-процесс, декларативное описание UI, явные `permissions`, протокол «одно сообщение — одна строка». | SHOULD |
| REQ-INT-168 | Конфигурация MUST жить в `$XDG_CONFIG_HOME/hics-fm/` и MUST NOT писаться в каталоги оболочки; палитра читается, но не изменяется. | MUST |
| REQ-INT-169 | Обновление оболочки MUST NOT ломать нас: мы не импортируем QML-модули `qs.*` и не зависим от внутренних структур Quickshell. | MUST |

## 5. Детали реализации

### 5.1. Запуск внешнего приложения

Самое опасное место: подстановка путей в `Exec`. Правильная последовательность:

1. Разобрать `Exec` по правилам desktop-entry 1.5: поля разделяются пробелами,
   кавычки `"` группируют, `\"` — экранированная кавычка, `\\` — бэкслеш.
2. Выполнить подстановку кодов места **как отдельных аргументов**, а не
   строковой заменой.
3. Проверить, что получился хотя бы один аргумент (`%f` при пустом
   выделении даёт пустой аргумент — это ошибка).
4. Запустить через `posix_spawn` с массивом `argv` — **никогда** через
   `sh -c`.

```rust
fn expand_exec(exec: &str, ctx: &LaunchCtx) -> Result<Vec<OsString>> {
    let mut argv = Vec::new();
    for word in desktop_entry::tokenize(exec)? {
        match word {
            Word::Literal(s) => argv.push(s),
            Word::Code(Code::SingleFile)   => argv.push(ctx.one_file()?),
            Word::Code(Code::MultipleFiles) => argv.extend(ctx.all_files()?),
            Word::Code(Code::SingleUri)    => argv.push(ctx.one_uri()?),
            Word::Code(Code::MultipleUris) => argv.extend(ctx.all_uris()?),
            Word::Code(Code::Name) | Word::Code(Code::Icon) => argv.push(word.into()),
            Word::Code(Code::DesktopFile)  => argv.push(ctx.desktop_path()?),
            Word::Code(Code::Deprecated)   => { /* %d %D %n %N %v %m — игнорировать */ }
        }
    }
    if argv.is_empty() { return Err(LaunchError::EmptyArgv); }
    Ok(argv)
}
```

Требование: MUST быть тест-набор «враждебных» `Exec`-строк (пробелы в путях,
кавычки, `$()`, `;`, переводы строк в именах файлов) с проверкой, что ни одна
не приводит к исполнению shell-кода.

### 5.2. `FileManager1`: обработка

```
ShowItems(as uris, s startup_id)
  1. Разобрать URI → пути.
  2. Сгруппировать по родительскому каталогу.
  3. Для каждой группы: найти существующее окно с этим каталогом
     или открыть новое; активировать с токеном startup_id.
  4. Выделить элементы; прокрутить к первому.
  5. Если URI недоступен — показать ошибку в окне, не молча.
```

Требование: вызов MUST возвращаться немедленно (не ждать открытия окна),
иначе вызывающая сторона (браузер) получит таймаут.

### 5.3. Прогресс в уведомлениях

```xml
<node>
  <interface name="org.freedesktop.Notifications">
    <method name="Notify">
      <arg type="s" name="app_name"/>
      <arg type="u" name="replaces_id"/>
      <arg type="s" name="app_icon"/>
      <arg type="s" name="summary"/>
      <arg type="s" name="body"/>
      <arg type="as" name="actions"/>
      <arg type="a{sv}" name="hints"/>
      <arg type="i" name="expire_timeout"/>
    </method>
  </interface>
</node>
```

Используем `replaces_id` для обновления одного уведомления на операцию,
`hints["progress"] = <int 0..100>`, `hints["resident"] = true` на время
операции. По завершении — новое уведомление с действиями
`["undo", "Отменить", "open", "Открыть папку"]`, время жизни 10 с.

### 5.4. Определение «приложения по умолчанию»

Порядок поиска (mime-apps 1.0.1):

1. `$XDG_CONFIG_HOME/mimeapps.list` → `[Default Applications]`.
2. `$XDG_CONFIG_DIRS/mimeapps.list`.
3. `$XDG_DATA_HOME/applications/mimeapps.list`.
4. `$XDG_DATA_DIRS/applications/mimeapps.list`.
5. `.desktop`-файлы с `MimeType=<тип>` в `$XDG_DATA_DIRS/applications`
   (по алфавиту пути).
6. `*`-фоллбэк: спросить пользователя и запомнить.

С учётом `[Added Associations]` / `[Removed Associations]` и наследования
типов через `sub-class-of` (например, `image/jpeg` наследует `image/*`).

### 5.5. Сессия

```json
{
  "v": 1,
  "windows": [
    {
      "id": "w1",
      "geometry": { "x": 100, "y": 80, "w": 1200, "h": 800, "maximized": false },
      "split": "horizontal",
      "panes": [
        { "tabs": [ { "uri": "file:///home/u", "view": "details", "sort": "name" } ],
          "active": 0 },
        { "tabs": [ { "uri": "file:///tmp", "view": "columns" } ], "active": 0 }
      ]
    }
  ]
}
```

Требования: геометрия сохраняется только если окно не максимизировано
(иначе восстанавливается «почти максимизированное» — известная проблема
Wayland); позиция на Wayland может быть проигнорирована композитором —
это нормально, обрабатывать без ошибок.

### 5.6. Таблица деградаций

| Отсутствует | Поведение |
|---|---|
| `xdg-desktop-portal` | свои диалоги, прямой доступ к ФС |
| `udisks2` | томa из `/proc/mounts`, без монтирования/извлечения |
| `polkit` | привилегированные действия недоступны с сообщением |
| `Secret Service` | пароли сети не сохраняются, спрашиваются каждый раз |
| `logind` | нет паузы на сон, нет реакции на блокировку |
| уведомления | прогресс только в окне |
| `xdg-activation` | окна не поднимаются, уведомление «открыто в фоне» |
| `xdg-toplevel-drag` | перетаскивание вкладки как URI |
| `hics-launch` отсутствует | прямой `posix_spawn` без systemd-scope и без чистки окружения |
| `scheme.json` отсутствует/битый | встроенная M3-палитра по `QStyleHints::colorScheme`; баннер в настройках темы |
| иконная тема | встроенный минимальный набор иконок |

## 6. Крайние случаи

| Ситуация | Поведение |
|---|---|
| `FileManager1` вызван с 1000 URI | ограничиваем 50, уведомляем, остальные — «показать всё в папке» |
| URI с другой машины (`sftp://host/...`) в `ShowItems` | открываем бэкенд, если есть; иначе ошибка с предложением настроить подключение |
| Портал вернул путь в `/run/user/.../doc` (portal-документ) | работаем как с обычным путём, не пытаемся канонизировать в `$HOME` |
| Приложение из `.desktop` исчезло | пункт меню скрыт; если запущено — ошибка «приложение не найдено» |
| `Exec` содержит `%f`, а выделение пустое | пункт disabled, а не запуск с пустым аргументом |
| Устройство отключено во время монтирования | ошибка `udisks2`, повторить с backoff |
| Сессия сохранена на другой машине/пользователе | пути, которых нет, заменяются на ближайший существующий предок |
| Окно закрыто композитором (Wayland) | состояние сохраняется, приложение продолжает жить, если есть операции |

## 7. Метрики и приёмка

| Тест | Что проверяет |
|---|---|
| `filemanager1_show` | `ShowItems` из `gio open`/браузера выделяет файл |
| `filemanager1_multi` | 10 URI в разных папках → корректные окна |
| `default_app_resolution` | `mimeapps.list` приоритеты |
| `exec_expansion` | враждебные `Exec`, включая `$(…)`, `;`, пробелы |
| `udisks_mount` | монтирование USB через polkit |
| `udisks_busy` | извлечение занятого устройства |
| `session_roundtrip` | 3 окна × 2 панели × вкладки восстанавливаются |
| `wayland_activation` | окно получает фокус по D-Bus-вызову |
| `wayland_dnd` | DnD между двумя окнами приложения |
| `no_dbus` | приложение работает без шины |
| `no_portal` | приложение работает без портала |
| `flatpak_smoke` | сборка в Flatpak открывает `$HOME` через портал |

## 8. Открытые вопросы

1. **Контракт HICS**: неизвестно, какие D-Bus-интерфейсы предоставляет
   оболочка HICS (тема, поиск, панель задач). Нужен документ от заказчика.
2. Нужно ли быть `xdg-desktop-portal`-провайдером для `FileChooser`
   (то есть отдавать свой диалог другим приложениям)? Это сильно повышает
   ценность как зависимости.
3. Поддерживать ли `StatusNotifierItem` (трей) для фоновых операций?
4. Как обрабатывать «открыть в терминале» при отсутствии известного
   терминала — спрашивать, запоминать, или искать по списку?

## 9. Ссылки

- XDG Desktop Portal: <https://flatpak.github.io/xdg-desktop-portal/>
- `org.freedesktop.FileManager1`: <https://www.freedesktop.org/wiki/Specifications/file-manager-interface/>
- udisks2: <https://www.freedesktop.org/wiki/Software/udisks/>
- desktop-entry 1.5: <https://specifications.freedesktop.org/desktop-entry-spec/latest/>
- mime-apps 1.0.1: <https://specifications.freedesktop.org/mime-apps-spec/latest/>
- notification 1.3: <https://specifications.freedesktop.org/notification-spec/latest/>
- xdg-activation: <https://wayland.app/protocols/xdg-activation-v1>
- xdg-toplevel-drag: <https://wayland.app/protocols/xdg-toplevel-drag>
- systemd logind: <https://www.freedesktop.org/wiki/Software/systemd/logind/>