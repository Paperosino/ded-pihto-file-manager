# Особые имена: отображение и обратимое переименование

Операции используют EntryName/Uri с исходными Linux bytes. Display strings, включая marker/escape text, не служат идентичностью и не подставляются в filesystem paths. Старый `EntryName::display` остаётся lossy convenience для поисковых/исторических diagnostic callers; новые UI projection/rowName/Properties/Copy report используют `display_one_line`.

## Видимое представление

- Обычные UTF-8 имена, включая NFD, RTL letters, emoji ZWJ и variation selectors, сохраняются без нормализации.
- Невалидный байт показан replacement + hex marker: `raw-�[FF].txt`. Literal Unicode U+FFFD экранируется, поэтому valid `�[FF]` нельзя перепутать с raw FF.
- LF/CR/tab показаны как `\n`, `\r`, `\t`; backslash — как `\\`; другие controls, Unicode line/paragraph separators и Bidi_Control — как `\u{HEX}`. Они не создают новые физические строки и не меняют порядок отображения через override.
- В list/grid добавлены bounded Styled tooltip с URI/подсказкой о свойствах и Accessible description. Tooltip не показывается поверх editor/modal/context menu; Theme fastEffects/reduced motion применяются к opacity. Его точный timing/native placement не объявлены полностью принятыми.
- В Properties есть «Показать байты имени» с selectable read-only hex field. Байты вычислены из parsed raw URI, не из display name. Имя в properties также заново выводится из URI, без повторного экранирования отображённой строки.
- Общий адрес каталога использует canonical URI, если имя/путь требует escape. Обычные читаемые Unicode paths остаются путями. Полный RTL path-layout audit ещё нужен.

Bidi_Control набор проверен по [Unicode PropList 18.0](https://www.unicode.org/Public/UCD/latest/ucd/PropList.txt): U+061C, U+200E–200F, U+202A–202E, U+2066–2069. См. [UAX #9](https://www.unicode.org/reports/tr9/) об изоляции и направленном форматировании. Joiners/обычные арабские и еврейские буквы этим набором не являются.

## Редактор

Для source name, требующего escape, prepareRename выставляет renameEscaped и отдельный `edit_text`: invalid bytes — `\xHH`, controls/backslashes — обратимые последовательности. В HICS editor видна явная подсказка режима. Обычные имена редактируются обычным текстом: typed backslash не включит декодер сам по себе. Решение о режиме берётся из сохранённого raw source, а не из изменяемого UI flag.

Parser понимает `\\`, `\n`, `\r`, `\t`, ровно два hex digits после `\x` и `\u{scalar}` (1–6 hex digits). Он ограничен 4096 input bytes, отвергает unknown/incomplete escapes, Unicode surrogates/out-of-range scalars, decoded NUL/slash/reserved names. Затем действует обычная проверка 255-byte destination name limit. Это пока прежний локальный лимит rename/mkdir, не полная FS-specific validation matrix.

Desired name сравнивается с original **по байтам** до IO. Неизменённый Enter закрывает editor без mutation/journal; malformed input оставляет поле с ошибкой. Valid edit передаёт EntryName напрямую shared namespace path, не конвертирует raw bytes обратно в QString. Runtime/parent generation/async error/NoReplace/durable journal поведение прежнего двигателя сохраняется.

Новые имена с actual Bidi_Control отвергаются в общем UI mkdir/rename path, в том числе при вводе через hex escapes. Имеющееся bidi-name можно оставить без изменений (no-op), но для изменённого имени нужно явно удалить controls; они не вырезаются тайком. UI-added FSI/PDI для mixed-context copy success display не поступают в editor/operations.

Нельзя считать готовыми: независимый byte-mode toggle для любого обычного имени/создания с нуля; всю FS-specific reserved-name/normalization policy; mixed-script/homoglyph/default-ignorable warnings; все mixed RTL contexts и isolation при truncation; grapheme cluster handling во всех callers; native IME/AT-SPI/screen-reader/RTL locale/hardware acceptance. Existing no-follow/namespace/source capability limitations не закрыты этим formatter.

## Проверки

Core tests перебирают каждый разрешённый byte value в имени, требуют edit round-trip и single-line/control-free display, проверяют NFC/NFD/emoji/RTL/literal-marker distinction, ошибки escape/invalid names/oversized input и bidi classification. Они не являются полной Unicode conformance suite.

```bash
HICS_FM_SMOKE_RAW_RENAME=1 HICS_FM_SMOKE_RAW_CLIPBOARD=1 \
  python3 scripts/gui-smoke.py --output /tmp/raw-rename.png
HICS_FM_SMOKE_RAW_RENAME=1 HICS_FM_SMOKE_RAW_CLIPBOARD=1 \
  HICS_FM_SMOKE_NARROW=1 HICS_FM_REDUCED_MOTION=1 \
  python3 scripts/gui-smoke.py --output /tmp/raw-rename-narrow.png
```

Actual QML probe требует safe cache names, открывает F2/editor с `raw-\xFF.txt`, делает неизменённый Enter, проверяет malformed `\xG0` и bidi `\u{202E}` refusals, затем реально переименовывает в `new-\xFF.txt` через IME commit/Enter. Проверяет Properties exact hex field по mouse action, Escape/focus return и frame snapshots. Private fixture post-process проверяет nonempty content preservation, source/target raw bytes и ровно один Begin/Step/Commit с observations. Поэтому no-op/refused edits не спрятаны за дополнительными journal events. Это синтетический IME commit, не acceptance нативной IME.

Также проходят combined 16 normal/narrow GUI probes + warnings history, raw rename с file clipboard/reader и raw source/destination RenameAll copy. Native Wayland clipboard gate по-прежнему не пройден; эти проверки не объявляют Paste/native clipboard interoperability готовыми.
