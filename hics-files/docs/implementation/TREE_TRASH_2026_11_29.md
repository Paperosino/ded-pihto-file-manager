# Tree → Trash: контракт и приёмка

Требования: REQ-OPS-060/061 (обычный Delete → Trash),
REQ-SEL-033 (successor), VIS-090 (общий selection owner), существующий инженерный
контракт captured URI/LocalIdentity из TRASH_SOURCE_IDENTITY_AUDIT_2026_11_29.md.

## Контракт

- FileView.requestTrash захватывает модель и видимый Tree snapshot до закрытия
  контекстного меню; Tree вызывает явный trashTreeSources(snapshot), flat сохраняет
  trashSelection. Plain Delete не заменяет Shift+Delete; F2 этим срезом не реализуется.
- Используется прежний HicsMenuItem с семантической иконкой delete и имеющимся
  переводом Move to trash. Нового визуального языка/контрола не добавляется.
- Модель не получает expected identity заново: immutable snapshot проверяется
  worker'ом NoFollow, затем передаётся checked Trash backend.
- Выбранная папка и её выбранный потомок — одна операция корня с целым payload,
  а не две раздельные записи корзины. total/done считают выбранные covered receipts:
  для parent+child это 2/2 при одной физической trash entry.
- Покрытие устанавливается по raw path components, не текстовому prefix; выбранный
  корень и все промежуточные объекты должны быть настоящими NoFollow directories.
  Ошибка preflight сохраняет всю группу; остальные независимые группы могут работать.
- Receipts снимаются только при подтверждённом успехе корня. Successor использует
  опубликованный порядок и проверенную identity выжившего объекта, с прежними
  owner/generation/selection-revision/cancellation guards.

## Требуемые доказательства

Новая GUI-проба выбирает реальные строки через twisty/Ctrl-click. Семь сценариев:
одноимённые файлы, symlinks, каталоги из двух родителей — Delete и пункт меню;
отдельно parent+child через Delete. Внешний driver независимо сверяет inode, типы,
байты, ссылки, точные original paths .trashinfo, предсуществующую Trash и unselected
объекты, а также successor. Ожидается неизменный direct-Trash journal, не journaled
мутация.

Семь сценариев прошли на root-сборке. После приёмки логи/manifest сохранены в
`/var/tmp/dpfm/evidence-tree-trash-20261129/tree-trash-cache-en/result.json`
и соседнем `tree-trash-ru-narrow/result.json`. Во втором прогоне ru+narrow+reduced.
Просмотрены оба context-menu кадра: существующая Expressive поверхность и новая
команда читаемы, popup остаётся в окне. Внешний cache oracle дополнен после первого
прогона: directorysizes не игнорируется, а проверяется по точным директориям,
рекурсивным lstat blocks без follow и mtime .trashinfo. Это исправление fixture,
не продуктового поведения. Первоначальный красный отчёт сохранён в tree-trash-first-en.

Регрессии в том же архиве `tree-trash-flat-regression/result.json` и
`tree-trash-permanent-regression/result.json`: flat stale-source refusal для обеих
панелей, Tree Move мышью, permanent-delete мышью и клавиатурой — PASS.

Финальный disk-only suite: 758 libtest ok, ignored=0, аудит PASS
(`/var/tmp/dpfm/tree-trash-disk-only-suite.log`). Это не 758 доказанных внешних
сценариев: 12 SKIPPED сообщений включают helper self-test и условные ветки;
crossFS без второй дисковой ФС и absent-btime ветка на этом диске не проверены.
Строгий Clippy workspace/all-targets/all-features `-D warnings` PASS
(`/var/tmp/dpfm/tree-trash-final-clippy.log`). Это Rust gate; существующие C++
warnings в других smoke-пробах им не превращаются в zero-warning C++ build.

Общие компоненты и Theme/Motion сохраняются;
визуальная приёмка отделена от файловой.

## Неустранённые границы

Preflight поддерева не является snapshot его содержимого. Изменения после проверки
потомков остаются возможны; backend повторно проверяет корень, но проверка identity
и rename не атомарны друг с другом. Checked EXDEV пока Unsupported/source-kept.
Ни Undo-журнал Trash, ни Tree F2, ни атомарный inode-conditional rename этим срезом
не объявляются реализованными.

## Дисковое окружение проверок

Обнаруженные legacy RAM-fixtures удалены из Rust move/metadata/Qt tests и
gui-crossfs-move.py. CrossFS теперь требует явный HICS_FM_TEST_SECOND_FS, canonical
path, findmnt с отказом tmpfs/ramfs и отличный st_dev до создания fixture.
`disk-fixture-reject-ram.log` — ожидаемый отказ с конфигурацией /tmp (чтение типа ФС,
без записи в RAM). Без второй ФС GUI driver возвращает not-run/77, Rust регистрирует
явный skipped. Успешный исторический suite до этой правки не доказывал соблюдение
запрета RAM-fixtures; итоговым считается только disk-only прогон.
Рабочие копии завершённых агентов и принадлежащие этому срезу disposable fixtures/PNG
удалены после просмотра; общий дисковый target-cache сохранён для следующих сборок.
