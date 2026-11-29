# Shift+Delete: установленная причина (checkpoint, 2026-11-29)

Статус: **причина найдена, правка НЕ внесена и НЕ проверена.** Ниже — что доказано
наблюдением, чтобы следующий агент не повторял исследование.

## Симптом

`HICS_FM_SMOKE_TRASH=1 scripts/gui-smoke.py` даёт 1 PASS вместо 2, `exit 465`:
`trash probe: confirmation dialog did not open`. Просто `Delete` работает
(`PASS: Delete moved the selection to the freedesktop trash`).

## Что опровергнуто (гипотезы, которые НЕ являются причиной)

Снято C++-наблюдателем `QEventFilter` на `QCoreApplication` и `console.warn` из QML
(в offscreen-прогоне QML-warn на этой сборке **виден** как `qml: ...`):

1. **Событие доходит.** `ShortcutOverride` `Key_Delete` `mods=33554432` на
   `QQuickTextInput` принимается (`accepted=0` на входе фильтра, дальше QML).
   Затем `KeyPress` приходит в `FileView_QMLTYPE` — обработчик `Keys.onPressed`
   в `FileView.qml` **исполняется** (`key=16777223 mods=33554432`).
2. **`typeAheadInput` не съедает клавишу.** Событие не теряется в
   `QQuickTextInput::event` из-за `ShortcutOverride`/`NoModifier|ShiftModifier`:
   этот путь тот же, что у рабочего `Delete`. `readOnly` на буфере не нужен.
3. **`handleKey` дерева/колонок ни при чём:** `treeActive=false`,
   `readyTreeItem=false`, `columnsActive=false` в момент нажатия.
4. **`showPermanentDelete()` не вызывается вовсе** — диалог не «не открывается»,
   а сигнал `permanentDeleteRequested` не испускается. Ранний `return` в
   `showPermanentDelete()` (`busy`/`trashing`/`selectedCount`) исключён, потому что
   функция не входит в стек.

## Причина (доказана бисекцией)

В `qml/Hics/Files/FileView.qml`, `Keys.onPressed`, **до** `switch (event.key)`,
стоит проверка стандартного шортката:

```qml
if (event.matches(StandardKey.Cut)) { ...; event.accepted = true; return }
```

Проверка инструментирована прямо перед этим блоком:

```
DIAGQML onPressed key 16777223 mods 0        accepted false
DIAGQML A after columns
DIAGQML paste? false cut? false copy? false ins? false   <- Delete (NoModifier)
...
DIAGQML onPressed key 16777223 mods 33554432 accepted false
DIAGQML A after columns
DIAGQML paste? false cut? true  copy? false ins? false   <- Shift+Delete
```

`QKeySequence::Cut` на этой платформе включает последовательность **Shift+Delete**
(раскладка KDE/`QPlatformTheme`), поэтому `event.matches(StandardKey.Cut)`
возвращает `true`, ветка `cutSelectedFiles()` съедает событие с
`event.accepted = true`, и до `case Qt.Key_Delete` (где `permanentDeleteRequested()`
испускается при `ShiftModifier`) управление не доходит.

Следствие того же дефекта: **Shift+Delete не «вырезает», а якобы режет** — вместо
проверки «резать» он фактически silently выполняет `cutSelectedFiles()`.

## Направление правки (не внесена)

Обрабатывать `Qt.Key_Delete` в `FileView.qml` до блока `StandardKey.Cut`
(или исключить `Key_Delete` из `matches(StandardKey.Cut)`), сохранив
`shortcutOverride`-семантику. Учесть, что `Cut` через `Ctrl+X` должен остаться
рабочим. Проверка: `HICS_FM_SMOKE_TRASH=1` → 2 PASS (exit 0), плюс прогон
`Ctrl+X`-сценария, чтобы не сломать вырезание.

## Где остановлено

По указанию оркестратора все сборки/тесты остановлены (нагрузка на tmpfs /tmp).
Правка не вносилась, диагностика в дереве отсутствует (`git status` чист).
Здесь зафиксированы только выводы. `target/`, smoke-каталоги и `/tmp/dpfm-c-trash.png`
намеренно не удалялись.

Отдельно, не проверено в этой сессии: `FolderTree.selectAll`/`invertSelection`
(samoprivsvaivanie), отсутствие удаления/переименования в дереве.