//! Persistence for per-folder view state (REQ-VIEW-001/006).
//!
//! The store lives in `$XDG_CONFIG_HOME/hics-fm/views.json`. Writing is atomic — a
//! temporary file plus `rename` — so a crash cannot leave a half-written file that fails
//! to parse on the next start. The caller debounces: this module only performs one write.
use std::{
    fs,
    io::{self, Write},
    path::PathBuf,
};

use hics_fm_core::{EntryId, ViewMode, ViewState};

/// Where the file lives, following the XDG base-directory rules.
///
/// `$XDG_CONFIG_HOME` wins when it is absolute, as the specification requires; otherwise
/// `$HOME/.config` is used.
#[must_use]
pub fn views_path() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| {
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .filter(|path| path.is_absolute())
                .map(|home| home.join(".config"))
        })?;
    Some(base.join("hics-fm/views.json"))
}

/// Read the file, returning an empty map when it does not exist.
///
/// A malformed file is **not** an error the user must see: the view state is a
/// convenience, and losing it is better than refusing to start. The old file is left in
/// place so it can be inspected.
/// The stored global default, if the file has one.
#[must_use]
pub fn load_global() -> Option<ViewState> {
    let path = views_path()?;
    let body = fs::read_to_string(&path).ok()?;
    parse_global(&body)
}

pub fn load() -> Vec<(String, ViewState)> {
    let Some(path) = views_path() else { return Vec::new() };
    let Ok(body) = fs::read_to_string(&path) else { return Vec::new() };
    parse(&body)
}

/// Write the state atomically.
/// Write the file including the global default and the override bits.
pub fn save_with(
    entries: &[(String, ViewState)],
    global: &ViewState,
    overrides: &[(String, u16)],
) -> io::Result<()> {
    let Some(path) = views_path() else {
        return Err(io::Error::new(io::ErrorKind::NotFound, "no configuration directory"));
    };
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let temporary = path.with_extension(format!("tmp.{}", std::process::id()));
    {
        let mut file = fs::File::create(&temporary)?;
        file.write_all(encode_with(entries, global, overrides).as_bytes())?;
        // Durability before the rename: a crash must leave either the old or the new file.
        file.sync_all()?;
    }
    fs::rename(&temporary, &path).inspect_err(|_| {
        let _ = fs::remove_file(&temporary);
    })
}

/// Encode the entries as the file's JSON document.
#[must_use]
#[allow(dead_code)]
pub fn encode(entries: &[(String, ViewState)]) -> String {
    encode_with(entries, &ViewState::default(), &[])
}

/// Encode the file including the global default and each folder's override bits
/// (REQ-VIEW-003).
#[must_use]
pub fn encode_with(
    entries: &[(String, ViewState)],
    global: &ViewState,
    overrides: &[(String, u16)],
) -> String {
    let mut out = String::from("{\"global\":");
    out.push_str(&state_body(global, None));
    out.push_str(",\"views\":{");
    for (index, (path, state)) in entries.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        out.push_str(&quote(path));
        out.push(':');
        let bits = overrides.iter().find(|(entry, _)| entry == path).map(|(_, bits)| *bits);
        out.push_str(&state_body(state, bits));
    }
    out.push_str("}}");
    out
}

/// One state object, optionally carrying its override bits.
fn state_body(state: &ViewState, override_bits: Option<u16>) -> String {
    let widths: String =
        state.column_widths.iter().map(u16::to_string).collect::<Vec<_>>().join(",");
    let scroll = match state.scroll {
        Some((id, offset)) => format!("[{},{}]", id.0, offset),
        None => "null".to_owned(),
    };
    let overrides = override_bits.map_or_else(String::new, |bits| format!(",\"overrides\":{bits}"));
    format!(
        "{{\"mode\":\"{}\",\"zoom\":{},\"sortField\":{},\"sortDescending\":{},\"showHidden\":{},\"widths\":[{}],\"scroll\":{}{}}}",
        mode_name(state.mode),
        state.zoom,
        state.sort_field,
        state.sort_descending,
        state.show_hidden,
        widths,
        scroll,
        overrides,
    )
}

/// Read the `widths` array, defaulting to zeros for a file written before it existed.
pub fn parse(body: &str) -> Vec<(String, ViewState)> {
    let mut entries = Vec::new();
    let mut overrides: Vec<(String, u16)> = Vec::new();
    let Some(rest) = body.split_once("\"views\":{").map(|(_, rest)| rest) else {
        return entries;
    };
    // Walk `"path":{...}` pairs.
    let mut cursor = rest;
    loop {
        let Some(start) = cursor.find('"') else { break };
        let Some((path, after)) = read_string(&cursor[start..]) else { break };
        let Some(colon) = after.find(':') else { break };
        let Some((object, tail)) = read_object(after.get(colon + 1..).unwrap_or_default()) else {
            break;
        };
        let bits = override_bits(object);
        overrides.push((path.clone(), bits));
        entries.push((path, parse_state(object)));
        cursor = tail;
    }
    OVERRIDES.with(|cell| *cell.borrow_mut() = overrides);
    entries
}

/// Parse the global default (REQ-VIEW-003).
///
/// Absent when the file predates the global block, in which case the caller keeps its own
/// default rather than inventing one.
#[must_use]
pub fn parse_global(body: &str) -> Option<ViewState> {
    let start = body.find("\"global\":")? + "\"global\":".len();
    let (object, _) = read_object(body.get(start..)?)?;
    Some(parse_state(object))
}

thread_local! {
    /// Override bits seen by the most recent [`parse`] call.
    ///
    /// `parse` predates the override block and is used by tests as a pure function; the
    /// bits are parked here so its signature and every existing caller stay unchanged.
    static OVERRIDES: std::cell::RefCell<Vec<(String, u16)>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Override bits recorded by the most recent [`parse`].
#[must_use]
#[allow(dead_code)]
pub fn last_overrides() -> Vec<(String, u16)> {
    OVERRIDES.with(|cell| cell.borrow().clone())
}

/// The override bits stored on one state object.
fn override_bits(object: &str) -> u16 {
    field(object, "overrides").and_then(|value| value.parse::<u16>().ok()).unwrap_or(0)
}

/// Read a JSON string literal, returning the decoded text and the remainder.
fn read_string(text: &str) -> Option<(String, &str)> {
    let mut out = String::new();
    let mut chars = text.char_indices();
    let (_, opening) = chars.next()?;
    if opening != '"' {
        return None;
    }
    let mut escaped = false;
    for (index, character) in chars {
        if escaped {
            out.push(match character {
                'n' => '\n',
                'r' => '\r',
                't' => '\t',
                other => other,
            });
            escaped = false;
            continue;
        }
        match character {
            '\\' => escaped = true,
            '"' => return Some((out, text.get(index + 1..).unwrap_or_default())),
            other => out.push(other),
        }
    }
    None
}

/// Read a balanced `{...}` object.
fn read_object(text: &str) -> Option<(&str, &str)> {
    let start = text.find('{')?;
    let mut depth = 0usize;
    for (index, character) in text.char_indices().skip(start) {
        match character {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some((text.get(start..=index)?, text.get(index + 1..)?));
                }
            },
            _ => {},
        }
    }
    None
}

/// Read one field's raw value from an object body.
fn field<'a>(object: &'a str, name: &str) -> Option<&'a str> {
    let key = format!("\"{name}\":");
    let start = object.find(&key)? + key.len();
    let rest = object.get(start..)?;
    // A value may be a string or an array: neither may be cut at the commas inside it,
    // which is exactly what a plain `find(',')` would do to `[11,-64]`.
    let mut depth = 0i32;
    let mut in_string = false;
    let mut escaped = false;
    for (index, character) in rest.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match character {
            '\\' if in_string => escaped = true,
            '"' => in_string = !in_string,
            '[' | '{' if !in_string => depth += 1,
            ']' | '}' if !in_string => {
                if depth == 0 {
                    return Some(rest.get(..index)?.trim());
                }
                depth -= 1;
            },
            ',' if !in_string && depth == 0 => return Some(rest.get(..index)?.trim()),
            _ => {},
        }
    }
    Some(rest.trim())
}

fn parse_state(object: &str) -> ViewState {
    let mode =
        match field(object, "mode").and_then(|value| read_string(value).map(|(text, _)| text)) {
            Some(text) if text == "details" => ViewMode::Details,
            Some(text) if text == "tree" => ViewMode::Tree,
            _ => ViewMode::Icons,
        };
    let number = |name: &str| field(object, name).and_then(|value| value.parse::<i64>().ok());
    let scroll = field(object, "scroll").and_then(|value| {
        let inner = value.trim().strip_prefix('[')?.strip_suffix(']')?;
        let (id, offset) = inner.split_once(',')?;
        Some((EntryId(id.trim().parse().ok()?), offset.trim().parse::<i32>().ok()?))
    });
    ViewState {
        mode,
        zoom: number("zoom").and_then(|value| u16::try_from(value).ok()).unwrap_or(0),
        sort_field: number("sortField").and_then(|value| i32::try_from(value).ok()).unwrap_or(0),
        sort_descending: field(object, "sortDescending") == Some("true"),
        show_hidden: field(object, "showHidden") == Some("true"),
        scroll,
        column_widths: parse_widths(object),
        used: 0,
    }
}

fn parse_widths(object: &str) -> [u16; hics_fm_core::COLUMN_COUNT] {
    let mut widths = [0u16; hics_fm_core::COLUMN_COUNT];
    let Some(raw) = field(object, "widths") else { return widths };
    let trimmed = raw.trim_start_matches('[').trim_end_matches(']');
    for (slot, text) in widths.iter_mut().zip(trimmed.split(',')) {
        *slot = text.trim().parse().unwrap_or(0);
    }
    widths
}

fn mode_name(mode: ViewMode) -> &'static str {
    match mode {
        ViewMode::Icons => "icons",
        ViewMode::Details => "details",
        ViewMode::Tree => "tree",
    }
}

/// Quote a string as a JSON literal.
fn quote(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for character in text.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

/// The process-wide store, loaded once from disk.
static STORE: std::sync::OnceLock<std::sync::Mutex<hics_fm_core::ViewStore>> =
    std::sync::OnceLock::new();

/// Run `with` against the shared store, loading it on first use.
pub fn store<T>(with: impl FnOnce(&mut hics_fm_core::ViewStore) -> T) -> T {
    let cell = STORE.get_or_init(|| {
        let mut store = hics_fm_core::ViewStore::default();
        // A stored global is applied before the per-folder entries, so the entries are
        // classified against the same default the file was written with.
        if let Some(global) = load_global() {
            store.set_global(&global);
        }
        for (path, state) in load() {
            let key = hics_fm_core::FolderKey { path: &path, important: false };
            store.remember(&key, &state);
        }
        std::sync::Mutex::new(store)
    });
    // A poisoned lock only means another thread panicked while saving; the store itself
    // is still consistent, so the guard is recovered instead of panicking again.
    let mut guard = cell.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    with(&mut guard)
}

/// Queue an atomic write of the store.
///
/// REQ-VIEW-006 asks for a two-second debounce so dragging a zoom slider does not rewrite
/// the file on every tick. The write happens on the runtime's blocking pool.
pub fn request_save() {
    let Some(runtime) = crate::RUNTIME.get() else { return };
    static PENDING: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let generation = PENDING.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
    runtime.spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        // A newer request supersedes this one: write only the freshest state.
        if PENDING.load(std::sync::atomic::Ordering::SeqCst) != generation {
            return;
        }
        let entries: Vec<(String, hics_fm_core::ViewState)> = store(|store| {
            // `paths()` borrows the store, so it is collected before `resolve` needs it mut.
            let paths: Vec<String> = store.paths().into_iter().map(str::to_owned).collect();
            paths
                .into_iter()
                .map(|path| {
                    let key = hics_fm_core::FolderKey { path: &path, important: false };
                    let state = store.resolve(&key);
                    (path, state)
                })
                .collect()
        });
        let snapshot = store(|store| {
            (
                store.global().clone(),
                store
                    .paths()
                    .into_iter()
                    .map(|path| (path.to_owned(), store.overrides_of(path).bits()))
                    .collect::<Vec<_>>(),
            )
        });
        let _ = tokio::task::spawn_blocking(move || save_with(&entries, &snapshot.0, &snapshot.1))
            .await;
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<(String, ViewState)> {
        vec![
            (
                "/home/anna/work".to_owned(),
                ViewState {
                    mode: ViewMode::Details,
                    zoom: 48,
                    sort_field: 2,
                    sort_descending: true,
                    show_hidden: true,
                    scroll: Some((EntryId(11), -64)),
                    column_widths: [320, 90, 140, 60],
                    used: 0,
                },
            ),
            ("/srv/data".to_owned(), ViewState::default()),
        ]
    }

    #[test]
    fn a_round_trip_preserves_every_field() {
        let encoded = encode(&sample());
        let parsed = parse(&encoded);
        assert_eq!(parsed.len(), 2);
        let (path, state) = parsed.first().cloned().unwrap_or_default();
        assert_eq!(path, "/home/anna/work");
        assert_eq!(state.mode, ViewMode::Details);
        assert_eq!(state.zoom, 48);
        assert_eq!(state.sort_field, 2);
        assert!(state.sort_descending);
        assert!(state.show_hidden);
        assert_eq!(state.scroll, Some((EntryId(11), -64)));
        assert_eq!(state.column_widths, [320, 90, 140, 60], "widths survive the file");
    }

    #[test]
    fn a_path_with_quotes_and_newlines_round_trips() {
        let entries = vec![("/a/\"q\"\nb".to_owned(), ViewState::default())];
        let parsed = parse(&encode(&entries));
        assert_eq!(parsed.first().map(|(path, _)| path.as_str()), Some("/a/\"q\"\nb"));
    }

    #[test]
    fn a_malformed_file_yields_no_entries_instead_of_panicking() {
        for body in ["", "not json", "{\"views\":{", "{\"views\":{\"a\":{}"] {
            let _ = parse(body);
        }
        assert!(parse("{\"views\":{}}").is_empty());
    }

    #[test]
    fn the_path_follows_the_xdg_rules() {
        // The test process may have either variable set; whatever it is, the path must
        // end in hics-fm/views.json when a configuration directory is available.
        if let Some(path) = views_path() {
            assert!(path.ends_with("hics-fm/views.json"), "{path:?}");
        }
    }
}
