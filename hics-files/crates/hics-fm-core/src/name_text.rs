//! Presentation and explicit byte editing, independent of filesystem identity.
use crate::{EntryName, NameError};
use std::{borrow::Cow, fmt::Write};

/// Invalid explicit byte-name input. Never silently drop an escape or normalize text.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum NameTextError {
    /// An escape is incomplete, unknown or outside the Unicode scalar range.
    #[error("name.invalid_escape")]
    Escape,
    /// The bounded byte editor input is too large.
    #[error("name.input_limit")]
    TooLong,
    /// Decoded bytes do not form a valid directory-entry name.
    #[error(transparent)]
    Name(#[from] NameError),
}

impl EntryName {
    /// Whether a single-line rename field needs explicit byte escapes.
    ///
    /// Round-trip a hidden name through a one-line editor.
    ///
    /// ```
    /// use hics_fm_core::{EntryName, NameError, NameTextError, log_name, needs_text_escaping};
    /// assert!(matches!(EntryName::validate(b"a/b"), Err(NameError::Separator)));
    /// let name = EntryName::new(b".a\nb".to_vec()).unwrap();
    /// assert!(name.is_hidden() && name.needs_escaped_edit());
    /// assert!(needs_text_escaping(&name.display()));
    /// assert!(!name.display_one_line().contains('\n'));
    /// assert_eq!(EntryName::from_escaped_text(&name.edit_text()).unwrap(), name);
    /// assert_eq!(log_name(name.as_bytes()), r".a\nb");
    /// assert!(matches!(EntryName::from_escaped_text(r"\x"), Err(NameTextError::Escape)));
    /// assert_eq!(EntryName::new(b"a.txt".to_vec()).unwrap().numbered(2, 255).unwrap()
    ///     .as_bytes(), b"a (2).txt");
    /// ```
    #[must_use]
    pub fn needs_escaped_edit(&self) -> bool {
        std::str::from_utf8(self.as_bytes()).map_or(true, needs_text_escaping)
    }
    /// Safe single-line display. Invalid bytes have a replacement+hex marker;
    /// controls, backslashes and bidi formatting are visible, not executed.
    /// This string must never be used as an operation name.
    #[must_use]
    pub fn display_one_line(&self) -> Cow<'_, str> {
        self.present(false)
    }
    /// Reversible explicit byte-editor text. Only use its parser when the UI
    /// identifies this mode; ordinary user-entered backslashes stay ordinary bytes.
    #[must_use]
    pub fn edit_text(&self) -> Cow<'_, str> {
        self.present(true)
    }
    fn present(&self, editor: bool) -> Cow<'_, str> {
        if let Ok(text) = std::str::from_utf8(self.as_bytes()) {
            if !needs_text_escaping(text) {
                return Cow::Borrowed(text);
            }
        }
        // Writes below target String. Formatting scalar values into it is infallible.
        let mut out = String::new();
        for chunk in self.as_bytes().utf8_chunks() {
            for c in chunk.valid().chars() {
                match c {
                    '\\' => out.push_str("\\\\"),
                    '\n' => out.push_str("\\n"),
                    '\r' => out.push_str("\\r"),
                    '\t' => out.push_str("\\t"),
                    c if escaped_char(c) => {
                        write!(out, "\\u{{{:X}}}", u32::from(c)).ok();
                    },
                    c => out.push(c),
                }
            }
            for byte in chunk.invalid() {
                if editor {
                    write!(out, "\\x{byte:02X}").ok();
                } else {
                    write!(out, "\u{FFFD}[{byte:02X}]").ok();
                }
            }
        }
        Cow::Owned(out)
    }
    /// # Errors: returns an error when the operation fails.
    /// Exact byte decoder for the explicitly labelled rename editor.
    /// Supports backslash, n/r/t, two-digit xHH and u{Unicode scalar} escapes.
    pub fn from_escaped_text(text: &str) -> Result<Self, NameTextError> {
        if text.len() > 4096 {
            return Err(NameTextError::TooLong);
        }
        let mut bytes = Vec::with_capacity(text.len());
        let mut chars = text.chars();
        let append = |bytes: &mut Vec<u8>, c: char| {
            let mut buffer = [0_u8; 4];
            bytes.extend_from_slice(c.encode_utf8(&mut buffer).as_bytes());
        };
        while let Some(c) = chars.next() {
            if c != '\\' {
                append(&mut bytes, c);
                continue;
            }
            match chars.next().ok_or(NameTextError::Escape)? {
                '\\' => bytes.push(b'\\'),
                'n' => bytes.push(b'\n'),
                'r' => bytes.push(b'\r'),
                't' => bytes.push(b'\t'),
                'x' => {
                    let a =
                        chars.next().and_then(|c| c.to_digit(16)).ok_or(NameTextError::Escape)?;
                    let b =
                        chars.next().and_then(|c| c.to_digit(16)).ok_or(NameTextError::Escape)?;
                    bytes.push(u8::try_from(a * 16 + b).map_err(|_| NameTextError::Escape)?);
                },
                'u' => {
                    if chars.next() != Some('{') {
                        return Err(NameTextError::Escape);
                    }
                    let mut value = 0_u32;
                    let mut count = 0;
                    loop {
                        let c = chars.next().ok_or(NameTextError::Escape)?;
                        if c == '}' {
                            break;
                        }
                        count += 1;
                        if count > 6 {
                            return Err(NameTextError::Escape);
                        }
                        value = value * 16 + c.to_digit(16).ok_or(NameTextError::Escape)?;
                    }
                    if count == 0 {
                        return Err(NameTextError::Escape);
                    }
                    append(&mut bytes, char::from_u32(value).ok_or(NameTextError::Escape)?);
                },
                _ => return Err(NameTextError::Escape),
            }
        }
        Ok(Self::new(bytes)?)
    }
    /// Detect actual formatting controls even when other bytes are not valid UTF-8.
    #[must_use]
    pub fn contains_bidi_controls(&self) -> bool {
        self.as_bytes().utf8_chunks().any(|chunk| chunk.valid().chars().any(bidi_control))
    }
}

/// Unicode Bidi_Control property, Unicode PropList: 061C, 200E–200F,
/// 202A–202E and 2066–2069. Joiners and ordinary RTL letters are not controls.
fn bidi_control(c: char) -> bool {
    matches!(c, '\u{061C}' | '\u{200E}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}
fn escaped_char(c: char) -> bool {
    c == '\\'
        || c.is_control()
        || matches!(c, '\u{2028}' | '\u{2029}' | '\u{FFFD}')
        || bidi_control(c)
}
/// Whether one-line name/address text needs visible escaping. Ordinary RTL
/// letters, combining sequences and emoji joiners remain unchanged.
#[must_use]
pub fn needs_text_escaping(text: &str) -> bool {
    text.chars().any(escaped_char)
}

/// Format arbitrary POSIX bytes for a single log line, preserving readable Unicode.
pub fn log_name(bytes: &[u8]) -> String {
    let mut result = String::new();
    for part in bytes.utf8_chunks() {
        for c in part.valid().chars() {
            match c {
                '\0' => result.push_str("\\0"),
                '\n' => result.push_str("\\n"),
                '\r' => result.push_str("\\r"),
                '\t' => result.push_str("\\t"),
                '\\' => result.push_str("\\\\"),
                _ if escaped_char(c) => result.extend(c.escape_unicode()),
                _ => result.push(c),
            }
        }
        result.push_str(&part.invalid().escape_ascii().to_string());
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_name_byte_round_trips_without_normalization_or_real_display_controls()
    -> Result<(), Box<dyn std::error::Error>> {
        for byte in 1..=255_u8 {
            if byte == b'/' {
                continue;
            }
            let name = EntryName::new(vec![b'x', byte])?;
            assert_eq!(EntryName::from_escaped_text(&name.edit_text())?, name);
            assert!(
                !name.display_one_line().chars().any(|c| c.is_control()
                    || matches!(c, '\u{2028}' | '\u{2029}')
                    || bidi_control(c)),
                "one-line display leaked a control character for {name:?}"
            );
        }
        for text in ["é", "e\u{301}", "שלום 12.txt", "👨‍👩‍👧", "\\n", "\u{FFFD}[FF]"]
        {
            let name = EntryName::new(text.as_bytes().to_vec())?;
            assert_eq!(EntryName::from_escaped_text(&name.edit_text())?, name);
        }
        assert_eq!(
            EntryName::new(b"raw-\xff\n.txt".to_vec())?.display_one_line(),
            "raw-\u{FFFD}[FF]\\n.txt"
        );
        assert_ne!(
            EntryName::new(b"raw-\xff.txt".to_vec())?.display_one_line(),
            EntryName::new("raw-�[FF].txt".as_bytes().to_vec())?.display_one_line()
        );
        Ok(())
    }
    #[test]
    fn malformed_escapes_invalid_names_and_bidi_controls_are_distinguished()
    -> Result<(), Box<dyn std::error::Error>> {
        for bad in [
            "\\",
            "\\q",
            "\\x0G",
            "\\xF",
            "\\u{}",
            "\\u{D800}",
            "\\u{110000}",
            "\\u{0000000}",
            "\\u{123",
        ] {
            assert!(
                matches!(EntryName::from_escaped_text(bad), Err(NameTextError::Escape)),
                "invalid escape accepted or misclassified: {bad:?}"
            );
        }
        for bad in ["\\x00", "a\\x2Fb", ".", "..", ""] {
            assert!(
                matches!(EntryName::from_escaped_text(bad), Err(NameTextError::Name(_))),
                "invalid name decoded from {bad:?} must fail name validation"
            );
        }
        assert!(
            matches!(EntryName::from_escaped_text(&"x".repeat(4097)), Err(NameTextError::TooLong)),
            "4097-byte input bypassed the editor bound"
        );
        for text in ["x\u{061C}", "x\u{200E}", "x\u{202E}", "x\u{2068}", "x\u{2069}"] {
            let name = EntryName::new(text.as_bytes().to_vec())?;
            assert!(name.contains_bidi_controls(), "bidi override not detected in {name:?}");
            assert!(
                name.needs_escaped_edit(),
                "unsafe bidi name offered for literal editing: {name:?}"
            );
            assert_eq!(EntryName::from_escaped_text(&name.edit_text())?, name);
        }
        assert!(
            !EntryName::new("שלום👨‍👩‍👧".as_bytes().to_vec())?.contains_bidi_controls(),
            "plain Hebrew and family emoji falsely flagged as bidi overrides"
        );
        Ok(())
    }

    #[test]
    fn log_bytes_remain_one_line() {
        assert_eq!(log_name("a\u{2028}\u{202e}b".as_bytes()), r"a\u{2028}\u{202e}b");
        assert_eq!(log_name(b"a\n\r\t\0\xff\\b"), r"a\n\r\t\0\xff\\b");
        assert_eq!(log_name("папка".as_bytes()), "папка");
    }
}
