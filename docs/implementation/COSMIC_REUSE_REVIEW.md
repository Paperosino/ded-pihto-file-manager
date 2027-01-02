# Переиспользование COSMIC Files

28.11.2026. Проверен исходный код commit
`f120c0cc6f994b577e88943f7cd98dd561561400`, checkout
`/tmp/hics-cosmic-files-review`. Два независимых source review и проверка
оркестратором; COSMIC не собирался и найденные гонки не воспроизводились.
Это оценка кандидата, не решение заменить backend и не доказательство
корректности нашей текущей реализации.

## Рекомендация

Для QML-проекта COSMIC полезен как донор desktop-интеграций и отдельных
операционных механизмов. Использовать готовые GIO/GVfs и другие underlying
libraries рациональнее, чем повторять их протоколы. Выделение recursive planner,
progress/conflict callbacks и batching надо сравнить прототипом с собственным
контрактом операций. QML и нейтральная модель данных сохраняются.

## Проверенные кандидаты

| Участок | Что можно переиспользовать | Что отделять/проверять |
|---|---|---|
| `src/mounter/gvfs.rs` | GIO VolumeMonitor/MountOperation, mount/auth сценарии, network listing | COSMIC Task/Subscription/Item, auth UI, свой GLib context и отмена |
| `src/trash/gvfs.rs` | Listing/trash/restore через системный GIO/GVfs | Синхронные calls/Cancellable::NONE, конфликтные пути, raw POSIX имена, восстановление при занятом имени |
| `src/operation/recursive.rs` | Рекурсивный план, progress/replace callbacks, symlinks, GIO fallback | Iced futures/DTO, Compio runtime, streaming budgets, source/target ownership и атомарная публикация |
| `src/operation/mod.rs` | Bounded batch sync_all с сохранением ошибок, пользовательский workflow конфликтов | Прямые App Message/DialogPage и Item/IconSizes зависимости |
| `src/thumbnailer.rs` | `.thumbnailer` discovery и argv/Exec substitutions | Изоляция процесса, квоты, cancellation, GUI/cache projection |
| `src/archive.rs` | Обвязка ZIP/tar/compression, progress/cancel, восстановление metadata | Path confinement, symlink traversal, квоты/decompression bombs, sandbox; это не универсальный архиватор |

Источники закреплены:
[GVfs](https://github.com/pop-os/cosmic-files/blob/f120c0cc6f994b577e88943f7cd98dd561561400/src/mounter/gvfs.rs),
[Trash](https://github.com/pop-os/cosmic-files/blob/f120c0cc6f994b577e88943f7cd98dd561561400/src/trash/gvfs.rs),
[Recursive](https://github.com/pop-os/cosmic-files/blob/f120c0cc6f994b577e88943f7cd98dd561561400/src/operation/recursive.rs),
[Batch sync](https://github.com/pop-os/cosmic-files/blob/f120c0cc6f994b577e88943f7cd98dd561561400/src/operation/mod.rs#L220-L245),
[Thumbnailer](https://github.com/pop-os/cosmic-files/blob/f120c0cc6f994b577e88943f7cd98dd561561400/src/thumbnailer.rs),
[Archive](https://github.com/pop-os/cosmic-files/blob/f120c0cc6f994b577e88943f7cd98dd561561400/src/archive.rs).

## Почему это не drop-in library

`libcosmic` — обязательная dependency, headless feature не предоставлена.
Отключение default features не удаляет GUI. Модуль operation прямо импортирует
`app::{ArchiveType, DialogPage, Message, REPLACE_BUTTON_ID}`; Item содержит GUI
state/icon handles. См.
[manifest](https://github.com/pop-os/cosmic-files/blob/f120c0cc6f994b577e88943f7cd98dd561561400/Cargo.toml#L75-L87),
[operation imports](https://github.com/pop-os/cosmic-files/blob/f120c0cc6f994b577e88943f7cd98dd561561400/src/operation/mod.rs#L1-L31),
[public modules](https://github.com/pop-os/cosmic-files/blob/f120c0cc6f994b577e88943f7cd98dd561561400/src/lib.rs#L16-L42).

Runtime использует Compio 0.19, с io_uring в default features и polling support.
Наш основной runtime Tokio; смешение требует явного владельца потоков и lifetime,
а не механической замены imports. MSRV COSMIC — Rust 1.95, наш — 1.85. Основной
package GPL-3.0-only; отдельные файлы имеют собственные SPDX (channel.rs MPL-2.0).
При копировании сохранять фактические notices/лицензии; не перепомечать чужие файлы
как GPL-3.0-or-later. Никакого кода COSMIC этим исследованием не импортировано.

## Разрывы строгого контракта spec07

- Обычная копия открывает конечный путь `create_new`, пишет в него напрямую;
  replacement удаляет старый target до записи нового. Это не OPS-001/002
  staging → atomic publish.
- В `run_inner_copy` ошибка запускает `remove_file(self.to)` без признака владения
  созданным объектом. Статически возможна гонка: другой процесс создаёт target,
  `create_new` получает EEXIST, cleanup удаляет чужой target. Требуется отдельное
  воспроизведение; нельзя выдавать source analysis за runtime regression test.
- Quick move `exists` → обычный rename не обеспечивает `RENAME_NOREPLACE`.
- Не найдено доказанного persistent operation journal/general undo; сам `perform`
  содержит TODO про undo при ошибке. Это не отсутствие trash restore.
- Controller `unpause()` использует `!cancelled | !failed`: при взаимоисключающих
  состояниях условие всегда true. Такой код нельзя переносить без исправления и теста.
- Исследованный copy path не доказывает наш полный sparse/hardlink/xattr/ACL контракт.

Источники:
[copy/cleanup](https://github.com/pop-os/cosmic-files/blob/f120c0cc6f994b577e88943f7cd98dd561561400/src/operation/recursive.rs#L510-L560),
[quick move](https://github.com/pop-os/cosmic-files/blob/f120c0cc6f994b577e88943f7cd98dd561561400/src/operation/mod.rs#L139-L159),
[undo TODO](https://github.com/pop-os/cosmic-files/blob/f120c0cc6f994b577e88943f7cd98dd561561400/src/operation/mod.rs#L675-L683),
[unpause](https://github.com/pop-os/cosmic-files/blob/f120c0cc6f994b577e88943f7cd98dd561561400/src/operation/controller.rs#L127-L130).

## Сопоставление с Yazi

COSMIC ближе к desktop workflow (GIO/GVfs, mount/auth, trash, graphical conflicts).
Yazi предоставляет более явно выделенные fs/vfs/scheduler crates, но тоже связан
со своим runtime/config/plugin/event environment. У обоих нет доказанного
готового соответствия нашему transaction/recovery контракту. Выбор нужно делать
по подсистемам и измеренному прототипу; объём чужого кода или популярность не
подменяют проверку. Ни срок, ни процент ускорения разработки здесь не оценены.
