# Tree rename: frozen identity, общий редактор и границы приёмки

Срез расширяет REQ-SEL-931/932/934/939; ни полный rename UX, ни весь раздел ТЗ
этим документом не объявляются выполненными.

## Реализация

- F2 использует существующий window Shortcut и visible selectionCount активной
  FileView. Tree больше не поглощает F2 заглушкой; контекстное меню использует
  HicsMenuItem Rename/edit с общим Expressive оформлением.
- prepareTreeRename принимает ровно одну исходную запись URI/LocalIdentity,
  сохраняет raw leaf/actual parent отдельно от root scope. Общий clipboard decoder
  намеренно объединяет URI; для Tree используется строгий decoder без такой
  нормализации. Новый unit test обнаружил и закрыл ошибочное принятие дубля.
- renameEntry переиспользует checked/journaled engine и NoReplace. Expected identity
  не получается заново из изменившегося пути; UI thread не читает файловую систему.
- Обычный listing refresh того же root не обесценивает draft. Успех обновляет
  exact receipt/lead и текущие expanded URI по component/raw-byte границам; ранее
  свёрнутая ветка не раскрывается из старого снимка. Другой root не получает state.
- Закрытие native context menu возвращает фокус редактору с guards модели, режима
  и модальности. Работает существующий NewFolderEditor: это **форма над видом**,
  а не требуемый полностью построчный inline editor.

## Проверенные сценарии

Восемь real-input случаев: file F2, file menu, expanded directory menu, directory
с контролируемым read refresh при typed draft, invalid UTF-8 byte-name F2,
occupied target, Escape и контролируемая source replacement после admission.
У всех success независимо проверяются namespace/dev/inode/payload и точный journal
op.begin → step.done → op.commit с nested URI. Conflict/swap не имеют успешного
step/commit; Escape не создаёт journal. Неизбранный одноимённый файл другого parent
остаётся неизменным. Directory сохраняет expansion и видимую dangling child по
новому URI; ссылка не разыменовывается.

Normal en: `/var/tmp/dpfm/evidence-tree-rename-20261129/tree-rename-signed-en/result.json`.
Ru+narrow+reduced: `/var/tmp/dpfm/evidence-tree-rename-20261129/tree-rename-signed-ru/result.json`.
Дополнительно проверены реальные начальные selectedText: basename файла, полное
имя каталога и escaped basename. Просмотрены conflict/error и byte editor кадры.
Tree Trash ru+narrow+reduced регрессия: evidence-tree-rename-20261129/
tree-rename-trash-regression/result.json в /var/tmp/dpfm.
После просмотра кадров фикстуры и PNG удалены; журналы и manifests сохранены.

## Локализация и качество gate

Унаследованные namespace editor ошибки перенесены в message codes + en/ru catalog.
Uncertain/Worker не обещают отсутствие мутаций. Исправлен повреждённый byte-hint key:
старый каталог содержал NUL byte node/буквальную испорченную XML-разметку и не совпадал
с runtime qsTr. Сами QML escape-последовательности были корректны и не менялись.
Новый GUI oracle проверяет locale и точные примеры; catalog gate отказывает NUL и
испорченным byte nodes до flattening XML. Gate red/green: catalog-nul-red.log и
catalog-nul-green.log, 9 Python tests. Каталоги: 548 finished на язык, 1096 суммарно.

Rust suite после strict decoder: 761 libtest ok, ignored=0, audit PASS
(`/var/tmp/dpfm/tree-rename-final-suite2.log`). Повторный suite с явно настроенной дисковой второй ФС также PASS: 761, ignored=0
(`/var/tmp/dpfm/tree-rename-real-disk-suite.log`). Осталось 5 сообщений SKIPPED
об условных ветках; это не полное доказательство всех платформенных вариантов.
Строгий workspace/all-targets/all-features Clippy с -D warnings: PASS
(`/var/tmp/dpfm/tree-rename-final-clippy.log`).

## Настоящая дисковая crossFS-проверка

Проверены btrfs-пути `/var/tmp/dpfm` и `/home`: разные `st_dev`, хотя физический
накопитель общий. RAM-диск не использовался. С `HICS_FM_TEST_SECOND_FS` явно
настроенным на дисковый каталог прошли 11 move integration tests и Qt adapter test
(`real-disk-move-detail.log`, `real-disk-adapter-detail.log` в `/var/tmp/dpfm`).
GUI file, directory+restore и empty+restore также PASS: `tree-rename-real-disk-gui-file/result.json`
и `tree-rename-real-disk-gui-directory/result.json`,
`tree-rename-real-disk-gui-empty/result.json` там же. Это доказательство
частичного переноса с сохранением/восстановлением источника, не полного OPS-041.
Checked Trash EXDEV по-прежнему не реализован. Не считать разные subvolume
проверкой двух физических накопителей.

## Открытые требования

Построчное редактирование, slow second click, Tab/Shift+Tab sequence, весь offscreen/
filter/native IME lifecycle не доказаны этим набором. При rename выбранного каталога
с отдельно retained скрытыми descendant receipts переносится только exact receipt
самого объекта: такой скрытый выбор поддерева ещё требует отдельной миграции.
Rename не является атомарным inode-conditional syscall; между проверкой identity и
rename остаётся race. GUI выполнялся offscreen/software, не на реальном compositor.

Последующий срез устранил описанное здесь ограничение exact-only retained selection:
[TREE_RENAME_SELECTION_2026_11_29.md](TREE_RENAME_SELECTION_2026_11_29.md).
Это не закрывает остальные ограничения rename UX.

## 27 декабря · 223b8d58

Дважды воспроизведена потеря раскрытия после переименования. Перед refresh сохраняем новые URI в view_store, откуда tree_reset читает сессию. После обновления проверяем дочернюю ссылку в модели и затем физический делегат после кадра. Меню создаётся при входе в дерево. В ограниченном окне пробы прокручивают список и меню колесом. Для ru и en --narrow --reduced по 10 сценариев переименования, 3 перемещения/удаления и 8 корзины. Пройдены 42 проверки с независимой сверкой диска.
