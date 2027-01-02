# Cut: интерфейс и владение буфером

28.11.2026. Cut — намерение, не файловая операция. Публикация не удаляет
источник. Операция начинается только через Paste; неизвестный/частичный исход
не изображается завершённым переносом.

## Состояние

`ClipboardIntentTracker` хранит неизменяемый список URI и QSet для lookup.
Глобальный QML context `cutLifecycle` отражает только точный живой собственный
Published intent. Совпадение URI/байтов не делает старый receipt текущим.
`revision` обновляет bindings всех видов, без O(N) перебора cut списка на строку.

В списке, значках, дереве, колонках и галерее имя имеет opacity 0.55 и текстовый
бейдж. В списке бейдж находится внутри Name-cell, не сдвигает Size/Modified/Type.
Escape в файловом виде после более приоритетных слоёв снимает Cut, сохраняя
выделение и URI bytes: GNOME `copy`, KDE `0`. Текстовые редакторы и pending Paste
имеют собственный приоритет Escape.

Новый Copy, отмена подготовки или реальная смена владельца снимают подсветку.
Уничтожение проекции каталога отменяет только Preparing; готовый eager MIME
принадлежит приложению и переживает смену вида. Состояние не записывается на диск.

## Завершение переноса

Reader выдаёт строковый `lastReadReceipt` только для точного собственного Cut.
QML сохраняет его до запуска PasteJob. `cutCompleted` возникает только при
ненулевом batch, где каждый элемент получил известный committed Rename, нет
ошибок, предупреждений или отмены. Только этот receipt может быть consumed.
Новый Copy, новый одинаковый Cut или чужой owner не могут быть очищены старым job.
Чужой Cut не перепубликуется приложением.

После consume вызывается штатный QClipboard clear. Это не обещание удалить
историю чужого clipboard manager. В проверенном stock Weston manager сохраняет
URI bytes: wire log показал принятую selection(null), затем новый offer только
text/uri-list, без GNOME/KDE Cut. Поэтому проверка полной пустоты форматов была
неверной. После native sync проверяется реальное асинхронное чтение manager offer
как Copy, а не повторная запись чужого буфера ради прохождения теста.

`readReceiptChanged` допускает удаление reader и повторный вход. Запрос полностью
устанавливается перед сигналом; QPointer и shared identity последнего запроса
не допускают ready старого чтения даже если вложенное уже успело завершиться.

## Найденные смежные ошибки

- Левый blank-space handler сравнивал root coordinates с viewport indexAt.
  Последняя строка могла сразу терять выбор. Теперь координаты переводятся,
  header исключён, scroll offset учитывается.
- Во время смены режима tree properties обращались к старому Loader item другой
  природы. `readyTreeItem` принимает только Ready FolderTree; переход не присваивает
  undefined в типизированные свойства и не отправляет команды другой проекции.

## Доказательства и границы

- `/tmp/hics-cut-workspace-audit.log`: 647 libtest ok results, 6.4 с тестов,
  9.4 с отдельной подготовки, 0 ignored. SKIPPED accounting сохраняет ограничения
  основного audit script.
- `/tmp/hics-cut-visuals-final`: все пять реальных видов, pointer/context Cut и
  CtrlX, opacity/badge, Escape и неизменность selection/URI/source; native reader
  deletion/reentrant callbacks. Это private headless Weston, не host Hyprland/GPU.
- `/tmp/hics-cut-tree-regression.log`: достижимое дерево, nested raw selection,
  Properties, Copy и rounded menu pixels.
- Native foreign producer — отдельный stock Qt PID, без HICS extension, с actual
  Enter/serial. Старый peer binary без Enter capability был отклонён; producer
  теперь сообщает эту возможность и driver записывает hash.

Окончательные прогоны — PASS: `/tmp/hics-own-cut-manager-final` и
`/tmp/hics-cut-ownerloss-{copy,cut}-{context,keyboard}-final`. Строгий workspace
Clippy — `/tmp/hics-cut-final-clippy.log`, PASS. Эти тесты не
означают полную совместимость с CopyQ/GPaste/Nautilus/Dolphin, всеми seat/runtime
версиями или полное выполнение REQ-SEL-916. Cross-FS Move остаётся ограниченным
описанным в MOVE/PASTE протоколом; общего Undo и всех конфликтных действий нет.
