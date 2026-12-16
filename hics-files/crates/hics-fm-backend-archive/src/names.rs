//! Archive-wide Russian legacy encoding inference, independent of raw identity.
use super::index::Record;
use encoding_rs::{Encoding, IBM866, WINDOWS_1251};

fn score(text: &str) -> i64 {
    let mut value = 0;
    let mut previous = ' ';
    for c in text.chars() {
        if ('а'..='я').contains(&c) || ('А'..='Я').contains(&c) || matches!(c, 'Ё' | 'ё') {
            let letter = c.to_lowercase().next().unwrap_or(c);
            value += if "оеаинтсрвлкмдпу".contains(letter) { 5 } else { 2 };
            if c.is_uppercase() && previous.is_lowercase() {
                value -= 9;
            }
            if matches!(
                (previous, letter),
                ('с', 'т')
                    | ('т', 'о')
                    | ('н', 'о')
                    | ('н', 'а')
                    | ('е', 'н')
                    | ('о', 'в')
                    | ('р', 'а')
                    | ('в', 'о')
                    | ('к', 'а')
                    | ('о', 'т')
                    | ('д', 'о')
                    | ('и', 'е')
                    | ('п', 'р')
                    | ('а', 'н')
                    | ('о', 'р')
                    | ('и', 'н')
                    | ('а', 'й')
                    | ('л', 'о')
            ) {
                value += 6;
            }
            if !previous.is_alphabetic() && "ьъы".contains(letter) {
                value -= 12;
            }
            previous = letter;
        } else {
            if !c.is_ascii() {
                value -= 10;
            }
            previous = c.to_ascii_lowercase();
        }
    }
    value
}
/// Decoder for legacy names without a reliable Unicode spelling.
#[derive(Clone, Copy, Default)]
pub enum Legacy {
    /// Score evidence across all entries.
    #[default]
    Auto,
    /// Russian DOS filenames.
    Dos,
    /// Russian Windows filenames.
    Windows,
}
pub(super) struct Choice {
    pub encoding: &'static Encoding,
    pub uncertain: bool,
}

pub(super) fn detect(records: &[Record], policy: Legacy) -> Choice {
    let manual = |encoding| Choice { encoding, uncertain: false };
    match policy {
        Legacy::Dos => return manual(IBM866),
        Legacy::Windows => return manual(WINDOWS_1251),
        Legacy::Auto => {},
    }
    let mut difference = 0i64;
    let mut legacy = false;
    let mut ambiguous = true;
    for entry in records {
        if entry.unicode.is_some() || std::str::from_utf8(&entry.path).is_ok() {
            continue;
        }
        legacy = true;
        // Isolated bytes E0..EF are lowercase Cyrillic in both tables.
        // Repeating the same initial with numeric suffixes adds no new evidence.
        let letters = entry.path.iter().filter(|b| !b.is_ascii());
        ambiguous &= letters.clone().all(|b| (0xe0..=0xef).contains(b))
            && !entry.path.windows(2).any(|p| p.iter().all(|b| !b.is_ascii()));
        let decode =
            |enc: &'static Encoding| score(&enc.decode_without_bom_handling(&entry.path).0);
        difference += decode(IBM866) - decode(WINDOWS_1251);
    }
    if !legacy {
        return manual(encoding_rs::UTF_8);
    }
    Choice {
        encoding: if ambiguous || difference > 0 { IBM866 } else { WINDOWS_1251 },
        uncertain: ambiguous || difference == 0,
    }
}
pub(super) fn label(record: &Record, legacy: &'static Encoding) -> (String, &'static str) {
    if let Some(name) = &record.unicode {
        return (name.clone(), "unicode-path");
    }
    if record.flags & (1 << 11) != 0 || legacy == encoding_rs::UTF_8 || record.path.is_ascii() {
        if let Ok(name) = std::str::from_utf8(&record.path) {
            return (name.to_owned(), "UTF-8");
        }
    }
    (legacy.decode_without_bom_handling(&record.path).0.into_owned(), legacy.name())
}
