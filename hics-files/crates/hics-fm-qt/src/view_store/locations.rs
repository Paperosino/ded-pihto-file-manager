//! Locations for view_store.
use super::*;

pub(super) fn trim_path(mut path: &[u8]) -> &[u8] {
    while let [rest @ .., b'/'] = path {
        if rest.is_empty() {
            break;
        }
        path = rest;
    }
    path
}
pub(crate) fn path_uri(bytes: &[u8]) -> Option<String> {
    if !bytes.starts_with(b"/") {
        return None;
    }
    hics_fm_core::Uri::from_absolute_bytes(trim_path(bytes)).ok().map(|uri| uri.to_string())
}

// Deliberately not a shell: only an absolute double-quoted path or a leading
// $HOME expansion is supported. Commands, other variables and substitutions never run.
pub(crate) fn user_dir_value(text: &[u8], home: Option<&[u8]>) -> Option<Vec<u8>> {
    let text = text.trim_ascii();
    let mut rest = text.strip_prefix(b"\"")?;
    let mut value = Vec::new();
    if let Some(tail) = rest.strip_prefix(b"$HOME") {
        if !tail.starts_with(b"/") && !tail.starts_with(b"\"") {
            return None;
        }
        value.extend_from_slice(home?);
        rest = tail;
    }
    let mut index = 0;
    while let Some(&byte) = rest.get(index) {
        match byte {
            b'"' => {
                let tail = rest.get(index + 1..)?.trim_ascii();
                return (tail.is_empty() || tail.starts_with(b"#")).then_some(value);
            },
            b'\\' => {
                index += 1;
                let byte = *rest.get(index)?;
                if !matches!(byte, b'$' | b'`' | b'"' | b'\\') {
                    value.push(b'\\');
                }
                value.push(byte);
            },
            b'$' | b'`' => return None,
            byte => value.push(byte),
        }
        index += 1;
    }
    None
}

/// Pure, bounded Home/XDG classification; descendants are never implicitly pinned.
pub(super) fn important_places(
    home: Option<&[u8]>,
    body: &[u8],
) -> std::collections::BTreeSet<String> {
    let home = home.filter(|home| path_uri(home).is_some());
    let mut folders = std::collections::BTreeMap::new();
    if let Some(home) = home {
        for (name, suffix) in USER_DIRS {
            let mut path = home.to_vec();
            if !path.ends_with(b"/") {
                path.push(b'/');
            }
            path.extend_from_slice(suffix);
            folders.insert(name, path);
        }
    }
    for line in body.split(|byte| *byte == b'\n') {
        let mut pair = line.splitn(2, |byte| *byte == b'=');
        let (Some(key_name), Some(assignment)) = (pair.next(), pair.next()) else { continue };
        let name = key_name.trim_ascii();
        let Some((name, _)) = USER_DIRS.iter().find(|(key, _)| key.as_bytes() == name) else {
            continue;
        };
        if let Some(path) = user_dir_value(assignment, home).filter(|path| path_uri(path).is_some())
        {
            folders.insert(*name, path);
        }
    }
    home.and_then(path_uri)
        .into_iter()
        .chain(folders.values().filter_map(|path| path_uri(path)))
        .collect()
}

pub(crate) fn home_bytes() -> Option<Vec<u8>> {
    use std::os::unix::ffi::OsStrExt;
    std::env::var_os("HOME").map(|home| home.as_bytes().to_vec())
}

pub(crate) fn read_bounded(path: &std::path::Path, limit: usize) -> io::Result<Option<Vec<u8>>> {
    use std::io::Read;
    use std::os::unix::fs::OpenOptionsExt;
    let file = match fs::OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK).open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    if !file.metadata()?.is_file() {
        return Err(invalid("view configuration must be a regular file"));
    }
    let mut body = Vec::new();
    file.take(u64::try_from(limit).unwrap_or(u64::MAX).saturating_add(1)).read_to_end(&mut body)?;
    if body.len() > limit {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "view configuration exceeds byte budget",
        ));
    }
    Ok(Some(body))
}

pub(super) fn read_important_places() -> io::Result<std::collections::BTreeSet<String>> {
    important_places_watch::Source::environment().read()
}
