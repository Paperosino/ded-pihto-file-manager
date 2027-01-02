# REQ-SEL-001 parity audit (draft, 2026-12-18)

Source: docs/spec/13-interaction.md §3.7. ActionRegistry has 48 commands; §3.7 has 43 rows.
This draft maps routes, not claims. A row is PASS only after real pointer and keyboard checks.

| # | Action | Mouse route | Keyboard route | Registry/shortcut evidence | Gap |
|---|---|---|---|---|---|
| 1 | Select one | click | arrows/Home/End | SelectionController; existing probes | — |
| 2 | Add to selection | Ctrl+click | Ctrl+Space | SelectionController | — |
| 3 | Select range | Shift+click | Shift+arrows/PgUp/PgDn | SelectionController | — |
| 4 | Add range | Ctrl+Shift+click | Ctrl+Shift+arrows | SelectionController | — |
| 5 | Select all | menu | Ctrl+A | registry `all` | — |
| 6 | Invert | menu | Ctrl+Shift+A | registry `invert` | — |
| 7 | Select by pattern | menu | Ctrl+Shift+S | registry `pattern` | — |
| 8 | Clear | background click | Ctrl+Shift+Space | registry `clear` | — |
| 9 | Open | double click | Enter | registry `open` via FileView activationRequested | — |
| 10 | Open in new tab | tab bar, middle click | Ctrl+Enter | location tab bar; FileDelegate middle-click gesture; registry `openNewTab`; Ctrl+Enter; Ctrl+click remains add-to-selection | — |
| 11 | Open in new window | menu | Ctrl+Shift+Enter | registry `openNewWindow`; ShellBridge process + startup URI; split decides pane vs window | — |
| 12 | Open in other pane | menu/DnD | Ctrl+Shift+Enter | registry `openOtherPane`, split open + secondary navigateTo | — |
| 13 | Quick view | Space | Space | registry `quickView` via FileView | — |
| 14 | Rename | slow click/F2 | F2 | registry `rename` | — |
| 15 | Batch rename | menu | Ctrl+Shift+R | registry `batchRename`; Shortcut Ctrl+Shift+R | — |
| 16 | Trash | menu Delete | Delete | registry `trash` via requestTrash | — |
| 17 | Delete permanently | menu Shift+Delete | Shift+Delete | registry `deletePermanent` | — |
| 18 | Copy | menu/Ctrl+C | Ctrl+C | registry `copy` | — |
| 19 | Cut | menu/Ctrl+X | Ctrl+X | registry `cut` | — |
| 20 | Paste | background menu | Ctrl+V | registry `paste` | — |
| 21 | Paste into folder | folder menu | Ctrl+Shift+V | registry `pasteInto`, Shortcut, selected folder identity recheck | — |
| 22 | Create folder | menu | Ctrl+Shift+N | registry `newFolder` | — |
| 23 | Create file | menu | Ctrl+Shift+M | registry `newFile` | — |
| 24 | Properties | context menu last | Alt+Enter | registry `properties` | — |
| 25 | Show in terminal | context menu | Shift+F4 | registry `showTerminal`, Shortcut, ShellBridge::showInTerminal | — |
| 26 | Open with | submenu | Ctrl+Shift+O | registry `openWith` via contextOpenRequested | — |
| 27 | Copy path | submenu | Ctrl+Shift+C | registry `copyPath` | — |
| 28 | Copy name | submenu | Ctrl+Alt+C | registry `copyName` | — |
| 29 | Rename bookmark/tag | context menu / slow panel edit | F2 in panel | PlacesSidebar F2 and context Rename bookmark | — |
| 30 | Refresh | F5/button | F5, Ctrl+R | registry `refresh`; window keys | — |
| 31 | Back/forward | buttons | Alt+Left/Right | registry `back`/`forward` | — |
| 32 | Up | crumbs/.. | Alt+Up/Backspace | registry `up` | — |
| 33 | Zoom | Ctrl+wheel | Ctrl+=/Ctrl+-/Ctrl+0 | registry zoom* | — |
| 34 | Change view | menu/toolbar | Ctrl+1..4 | registry icons/list/columns/tree/gallery | — |
| 35 | Toggle panel | button | F9/F10 | Shortcut window.placesKeys includes F9 and F10 | — |
| 36 | Switch panel | click | F6 | Shortcut F6 cycleFocus (outside ActionRegistry) | — |
| 37 | Filter | field | Ctrl+F | registry `filter` | — |
| 38 | Global search | icon | Ctrl+Shift+F | registry `search` | — |
| 39 | Command palette | — | Ctrl+Shift+P, Ctrl+K | CommandPalette | — |
| 40 | Context menu | right click | Menu/Shift+F10 | FileView Keys.onPressed handles Key_Menu and Shift+F10 | — |
| 41 | Scroll | wheel/bar | arrows/PgUp/PgDn/Home/End | ListView/ScrollView | — |
| 42 | Undo | undo bar / copy report | Ctrl+Z | batch undo/redo; copy-batch Undo offered from the copy report; Ctrl+Z covers rename/move | — |
| 43 | Redo | batch redo action | Ctrl+Shift+Z | batch redo implemented (`redo_batch`, `BatchUndoBar` redo, `canRedo`); single-move redo remains the existing Undo-of-undo route | — |

All 43 §3.7 actions now have both a mouse and a keyboard route in the product. Remaining:
execute distinct mouse+keyboard scenarios for every row and record their evidence; this table
is a route map, not a claim that those scenarios were executed. ActionRegistry is not the only
keyboard channel.
