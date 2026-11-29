# Split: pending job и native accessibility

Приёмка продолжается; этот файл отделяет полученные результаты от ещё не
проверенных изменений. Основная реализация: SPLIT_SUCCESSOR_2026_11_29.md.

## Lifetime операции

`split-job-ready/result.json` в `/var/tmp/dpfm`: обе стороны проходят реальный
Delete→private Trash, физическое переключение на другую половину и закрытие split
в том же GUI стеке при `trashing=true`. Сохранённый скрытый owner затем получает
успешное завершение. Внешний driver сверяет link-safe inventory, inode, байты/хэши,
symlink/dangling symlink, original Path/DeletionDate в .trashinfo. Direct Trash не
пишет undo journal; проверено отсутствие изменений, не наличие journaled операции.

Граница: syscall worker мог уже завершиться до hide; доказана жизнь ожидающего
GUI completion, не естественная гонка или работающий в этот момент syscall.
CopyDialog остаётся модальным с cancel при close; background Copy не доказан.

## Усиление проверки видимости

Старая проверка selected delegate удостоверяла его роль/identity, но не clipping.
Новая проверка обнаружила row32 вне viewport после двух PageDown: scene y687..719,
clip y160..671. Первое выделение показывает footer Clear all и уменьшает viewport
на48 после позиционирования. `moveCursor` теперь изменяет selection до позиции;
List/Grid и активный Columns компенсируют shrink только для ранее видимого cursor, чтобы изменение
размера не возвращало вручную прокрученный-away cursor. Нужна итоговая GUI-проверка
на финальном бинарнике, включая сохранение ручной прокрутки.

## Native QAccessible

Обход начинается от окна по public childCount/child, имеет лимиты и positive oracle
обеих половин. После hide проверяется каждый оставшийся узел: invisible, disabled,
не focusable/не focused; focusChild не относится к скрытой половине. Сохранённый вид
должен иметь именованный List/Table host и доступный focused элемент после ввода.

Первоначальное ожидание нуля reachable hidden nodes оказалось неверной моделью Qt:
[Qt6.12 source](https://github.com/qt/qtdeclarative/blob/6.12/src/quick/accessible/qaccessiblequickitem.cpp)
перечисляет children независимо от видимости и flatten'ит ignored containers;
invisible/disabled задаются отдельно в state(). Невидимые узлы не отфильтровываются
самой пробой перед проверкой: их состояния проверяются все. Ноль узлов и работа
AT-SPI/Orca не заявляются.

`split-native-state-check`: обе list-половины проходят; Columns падает на отсутствии
именованного List host. Это подтверждённый пробел семантики Columns, а не причина
ослабить positive oracle. Добавлены List container и ListItem/selected/focused роли
строк. На финальном бинарнике все три варианта проходят normal
(`/var/tmp/dpfm/split-native-contained-final/result.json`) и ru+narrow+reduced
(`/var/tmp/dpfm/split-native-contained-ru/result.json`), включая native focused после
дополнительного close/reopen. Просмотрен узкий single Columns кадр. Повторный
pending-job прогон ru+narrow+reduced также проходит для обоих владельцев
(`/var/tmp/dpfm/split-job-final-ru/result.json`). Это не AT-SPI/Orca сертификация.

Все fixtures/worktrees/targets находятся на дисковом `/var/tmp/dpfm` (btrfs).
Финальный полный Rust suite: 748 libtest PASS, аудит PASS
(`/var/tmp/dpfm/split-native-final-suite.log`); форматирование Rust, реестр,
переводы, Motion, contrast и glyph checks PASS. Строгий Clippy
workspace/all-targets/all-features `-D warnings` PASS
(`/var/tmp/dpfm/split-native-final-clippy.log`).
Прочие риски Trash выделены в TRASH_SOURCE_IDENTITY_AUDIT_2026_11_29.md; успешный
lifetime тест не доказывает безопасность замены source identity.
