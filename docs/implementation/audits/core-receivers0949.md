# REQ-TEST-027 · Одноимённые вызовы hics-fm-core

Ручная сверка по 8893f8ea. В 21 группе совпадающих имён исходников найдены вызовы всех 54 объявлений. Две группы включают свободные функции, экспортированные под другим именем. Позиции указаны относительно `crates/hics-fm-core/src/`. Для методов проверен тип выражения слева от точки. Например, `q.negated.is_empty()` не засчитывается за `Query::is_empty`.

| Имя в исходниках | Тип или экспорт и место вызова в rustdoc |
|---|---|
| `contains_bidi_controls` | Свободная функция и EntryName — bidi.rs:80–81 |
| `encode` | FileClipboard — clipboard.rs:28, ViewStore — view_state.rs:322 |
| `contains` | MetaHave — entry_meta.rs:115, ViewOverrides — view_state.rs:315, Selection — selection.rs:102, SelectionContext — selection_context.rs:58 |
| `union`, `bits` | MetaHave — entry_meta.rs:109–110, ViewOverrides — view_state.rs:314 |
| `is_empty` | MetaHave — entry_meta.rs:103, Query — query.rs:208, Selection — selection.rs:109, SelectionContext — selection_context.rs:66, ViewStore и ViewOverrides — view_state.rs:302,313 |
| `mode` | EntryMeta — entry_meta.rs:118, DirFilter — filter.rs:354 |
| `matches_name` | EntryClass — variants.md:92–94, EntryType — meta.rs:746 |
| `new` | DirFilter — filter.rs:351, Chord — keymap.rs:300, EntryName — name.rs:20, TreeState — tree.rs:58, ViewStore — view_state.rs:301 |
| `clear` | DirFilter — filter.rs:370, Selection — selection.rs:108, SelectionContext — selection_context.rs:65 |
| `validate` | validate_keymap — keymap.rs:296, EntryName — name_text.rs:44 |
| `resolve` | Owner — meta.rs:56–57, ViewStore — view_state.rs:329 |
| `display` | Owner — meta.rs:58, EntryCount — meta.rs:754, EntryName — name_text.rs:47 |
| `parse` | parse_query — query.rs:207, Uri — uri.rs:70 |
| `anchor_if_absent`, `lead`, `invert`, `select_all` | Selection — selection.rs:96,99,103,105, SelectionContext — selection_context.rs:52,63,59,61 соответственно |
| `len` | Selection — selection.rs:100, SelectionContext — selection_context.rs:64, ViewStore — view_state.rs:320 |
| `compare` | NameSort и EntrySort — sort.rs:326,332 |
| `as_str` | UriScheme — uri.rs:136, Uri — uri.rs:141 |

Таблица фиксирует наличие вызовов в примерах. Результат запуска doctest проверяется отдельно.
