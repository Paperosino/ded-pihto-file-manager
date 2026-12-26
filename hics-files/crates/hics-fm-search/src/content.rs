//! Explicit full-text indexing. Do not use external handlers or follow a replaced path.
use super::{Result, stamp};
use rustix::fs::{Mode, OFlags, ResolveFlags, openat2};
use std::{
    fs::{File, Metadata},
    io::Read,
    path::Path,
    time::{Duration, Instant},
};

pub(super) const INPUT: u64 = 8 * 1024 * 1024;
pub(super) const OUTPUT: usize = 1024 * 1024;

#[must_use = "handle the opened resource or propagate the failure"]
pub(super) fn open(root: &File, relative: &Path, expected: &Metadata) -> Option<File> {
    open_checked(root, relative, expected).ok().flatten()
}

fn open_checked(
    root: &File,
    relative: &Path,
    expected: &Metadata,
) -> std::io::Result<Option<File>> {
    if !expected.is_file() || expected.len() > INPUT {
        return Ok(None);
    }
    let fd = super::scope::resolve(|| {
        openat2(
            root,
            relative,
            OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK,
            Mode::empty(),
            ResolveFlags::BENEATH
                | ResolveFlags::NO_SYMLINKS
                | ResolveFlags::NO_XDEV
                | ResolveFlags::NO_MAGICLINKS,
        )
    })?;
    let file = File::from(fd);
    let actual = file.metadata()?;
    Ok((actual.is_file() && stamp(&actual) == stamp(expected)).then_some(file))
}

/// # Errors: returns an error when the operation fails.
pub(super) fn text(
    cache: &Path,
    root: &File,
    relative: &Path,
    meta: &Metadata,
    cancel: &impl Fn() -> bool,
) -> Result<Option<String>> {
    let file = match open_checked(root, relative, meta) {
        Ok(Some(file)) => file,
        Err(e) => {
            super::recovery::check(&e)?;
            return Ok(None);
        },
        Ok(None) => return Ok(None),
    };
    read_verified(cache, file, relative, meta, cancel)
}

/// # Errors: returns an error when the operation fails.
/// Read from the descriptor whose identity and access were just verified.
pub(super) fn read_verified(
    cache: &Path,
    mut file: File,
    relative: &Path,
    meta: &Metadata,
    cancel: &impl Fn() -> bool,
) -> Result<Option<String>> {
    if !meta.is_file() || meta.len() > INPUT {
        return Ok(None);
    }
    let start = Instant::now();
    let ext =
        relative.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase();
    let document = matches!(ext.as_str(), "pdf" | "docx" | "xlsx" | "pptx" | "odt" | "ods" | "odp");
    let limit = if document { usize::try_from(INPUT)? } else { OUTPUT + 4 };
    let mut input = Vec::new();
    let mut chunk = [0u8; 16384];
    while input.len() < limit {
        if cancel() {
            return Err("cancelled".into());
        }
        if start.elapsed() >= Duration::from_secs(2) {
            return Ok(None);
        }
        let remaining = chunk.len().min(limit - input.len());
        let n = match file.read(chunk.get_mut(..remaining).ok_or("invalid read budget")?) {
            Ok(n) => n,
            Err(e) => {
                super::recovery::check(&e)?;
                return Ok(None);
            },
        };
        if n == 0 {
            break;
        }
        let data = chunk.get(..n).ok_or("invalid read length")?;
        if !document && data.contains(&0) {
            return Ok(None);
        }
        input.extend_from_slice(data);
    }
    if !match file.metadata() {
        Ok(m) => stamp(&m) == stamp(meta),
        Err(e) => {
            super::recovery::check(&e)?;
            false
        },
    } {
        return Ok(None);
    }
    if document {
        let Some(extracted) = super::extractor::extract(cache, &ext, &input, start, cancel) else {
            return Ok(None);
        };
        input = extracted.into_bytes();
    }
    let raw = match std::str::from_utf8(&input) {
        Ok(s) => s,
        Err(e) if e.error_len().is_none() && input.len() > OUTPUT => {
            std::str::from_utf8(input.get(..e.valid_up_to()).ok_or("invalid utf8 boundary")?)?
        },
        Err(_) => return Ok(None),
    };
    let clean: String = raw.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let mut text = hics_fm_unicode::prepare_report_field(&clean)?.folded;
    if text.len() > OUTPUT {
        let mut end = OUTPUT;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
    }
    Ok((start.elapsed() < Duration::from_secs(2)).then_some(text))
}

/// Keep only a short, plain-text window around the first matching term.
pub(super) fn snippet(text: &str, query: &str) -> String {
    let start = query
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .filter_map(|s| text.find(s))
        .min()
        .unwrap_or(0);
    let left =
        text.get(..start).unwrap_or_default().char_indices().rev().nth(59).map_or(0, |(i, _)| i);
    text.get(left..).unwrap_or_default().chars().take(200).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_unicode_excerpt() {
        let text = format!("{}глава {}", "начало ".repeat(100), "данные ".repeat(100));
        let excerpt = snippet(&text, "глава");
        assert_eq!(excerpt.chars().count(), 200);
        assert!(
            excerpt.contains("глава"),
            "Russian search hit was missing from excerpt {excerpt:?}"
        );
    }

    #[test]
    fn enforce_limits_even_for_already_open_files() -> Result<()> {
        use std::io::{Seek, Write};
        let mut file = tempfile::tempfile()?;
        let path = Path::new("text.txt");
        file.set_len(100 * 1024 * 1024)?;
        let meta = file.metadata()?;
        assert!(
            read_verified(&std::env::temp_dir(), file.try_clone()?, path, &meta, &|| false)?
                .is_none(),
            "100 MiB input at {path:?} must be skipped before decoding"
        );
        assert_eq!(file.stream_position()?, 0);
        file.set_len(0)?;
        file.write_all(&vec![b'a'; OUTPUT + 64])?;
        file.rewind()?;
        let meta = file.metadata()?;
        let text = read_verified(&std::env::temp_dir(), file.try_clone()?, path, &meta, &|| false)?
            .ok_or("missing text")?;
        assert_eq!(text.len(), OUTPUT);
        assert_eq!(file.stream_position()?, (OUTPUT + 4) as u64);
        Ok(())
    }
}
