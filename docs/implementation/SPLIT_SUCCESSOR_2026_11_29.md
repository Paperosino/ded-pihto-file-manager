# Stable split и successor после удаления: незавершённая приёмка

## Реализованные изменения

- Split сохраняет две реальные FileView identity и их QObject-графы. Secondary
  создаётся лениво один раз; закрытие оставляет выбранную половину. Скрытая половина
  отключена для ввода/accessibility и получает фоновую категорию наблюдения.
- Команда закрытия объясняет, какой каталог останется и какой будет скрыт.
- Повторное применение идентичного фильтра не пересоздаёт список и не сбрасывает
  viewport.
- Permanent Delete захватывает ownerModel и признак Tree до открытия подтверждения.
  Явный Tree API отделён от flat API: существование OnceLock-кэша не доказывает
  текущий режим представления.
- Tree successor использует захваченный порядок, identity оставшихся объектов и
  guards владельца, поколения и revision выделения. Частично не удалённые элементы
  сохраняются; новый пользовательский выбор не перезаписывается поздним ответом.

## Полученные свидетельства

- Красная GUI-проба старого поведения: `/var/tmp/dpfm/successor-red` — после
  удаления не выбран следующий сохранившийся `keep.txt`.
- `/var/tmp/dpfm/successor-green-explicit-final`: Move мышью, Delete клавиатурой
  и мышью проходят с независимой проверкой inventory/inode/journal; Delete также
  проверяет видимое выделение следующего файла после завершённого child listing.
- `/var/tmp/dpfm/split-retention-visible-viewport/result.json`: проходят сохранение
  primary-list, secondary-list и secondary-columns с физическим закрытием/reopen,
  равенством QObject, историей, фильтром, cursor/selection/scroll и защитой скрытой
  панели от Ctrl+A. Проверены кадры; это offscreen software, не реальный compositor.
- `/var/tmp/dpfm/split-retention-ru-narrow-reduced/result.json`: обе list-половины
  проходят; Columns останавливается на доступности viewport после фильтрации,
  до закрытия split. Это открытая причина, а не PASS или доказательство потери state.

Read-only разбор локализовал причину узкого Columns: previewLayout прокручивал к
правому краю footer320, при viewport308 и column220 активный столбец оказывался
полностью за clipping (contentX232). После показа preview теперь вызывается
ensureVisible(activeColumn). Результат повторной GUI-проверки приведён ниже.
Полный Rust suite до этой QML-правки: 748 успешных libtest результатов, аудит PASS
(`/var/tmp/dpfm/split-successor-suite.log`).

Повторная проверка после исправления: все три варианта проходят в обычном размере
(`/var/tmp/dpfm/split-retention-normal-fixed/result.json`) и ru+narrow+reduced
(`/var/tmp/dpfm/split-retention-ru-narrow-reduced-fixed/result.json`). Кадр reopened
узкого Columns просмотрен: активный столбец остаётся видимым. Исходный красный
запуск сохранён отдельно и не переименован в успешный.

Проба была исправлена по наблюдениям: ввод адреса теперь ждёт закрытия меню и
реального фокуса поля; после фильтрации не предполагается, что row 0 видима.
Это исправления предусловий теста, не доказанные продуктовые дефекты.

## Границы доказательства и открытые проверки

Строгий Clippy workspace/all-targets/all-features с `-D warnings` прошёл на
финальных исходниках (`/var/tmp/dpfm/split-successor-clippy.log`). Проверки реестра,
переводов, Motion, контраста, глифов и Rust formatting также PASS. Полная приёмка
среза ещё не завершена. Завершение реального job после
закрытия split и реальный AT backend не проверены; VIS-070 остаётся partial.
Tree permanent-delete successor не доказывает successor в flat-режимах или
безопасность рекурсивного удаления каталогов. Независимый read-only обзор не нашёл
блокирующей ошибки. Дополнительная сверка collapse ветки с REQ-SEL-031/033,
VIS-090 и SHARED_SELECTION_2026_11_29.md установила: offprojection lead разрешён,
а обязательное раскрытие successor не определено. Поэтому невидимый successor
после намеренного collapse не объявляется доказанным дефектом и семантика не
меняется наугад. Runtime characterization collapse/reopen остаётся непроверенным.

Следующая проверка lifetime использует pane-owned Trash: CopyDialog модален и
отменяет CopyJob при закрытии, поэтому скрытие панели при продолжающемся Copy
штатным вводом сейчас недоступно. Прямое переключение свойств за модальным окном
не является пользовательским доказательством. Same-stack запуск Trash и hide до
доставки GUI completion доказывает lifetime ожидающего callback, но не доказывает,
что файловый syscall ещё выполнялся в момент скрытия. Для более сильной гонки
требуется отдельный контролируемый барьер файловой системы.
