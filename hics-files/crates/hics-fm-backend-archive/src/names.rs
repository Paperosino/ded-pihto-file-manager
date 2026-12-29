//! Archive-wide Russian legacy encoding inference, independent of raw identity.
use super::index::Record;
use encoding_rs::{Encoding, IBM866, WINDOWS_1251};
/// Decoder for legacy names without a reliable Unicode spelling.
#[derive(Clone, Copy, Default)]
#[non_exhaustive]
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

pub(super) fn detect(
    records: &[Record],
    policy: Legacy,
    cx: Option<&hics_fm_vfs::OpContext>,
) -> super::Result<Choice> {
    let manual = |encoding| Choice { encoding, uncertain: false };
    match policy {
        Legacy::Dos => return Ok(manual(IBM866)),
        Legacy::Windows => return Ok(manual(WINDOWS_1251)),
        Legacy::Auto => {},
    }
    let mut difference = 0i64;
    let mut legacy = false;
    let mut ambiguous = true;
    for entry in records {
        if let Some(cx) = cx {
            cx.check()?;
        }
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
        return Ok(manual(encoding_rs::UTF_8));
    }
    // Two equally plausible single-byte tables start at 50 points.
    // Each point of language-score separation adds one confidence point.
    let confidence = if ambiguous { 50 } else { 50 + difference.unsigned_abs().min(50) };
    Ok(Choice {
        encoding: if ambiguous || difference > 0 { IBM866 } else { WINDOWS_1251 },
        uncertain: confidence < 85,
    })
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

/// Apply a presentation override to the immutable raw child name.
pub fn select_encoding(entry: &mut hics_fm_vfs::DirEntry, mode: usize) {
    const CP437: [char; 128] = [
        'Ç', 'ü', 'é', 'â', 'ä', 'à', 'å', 'ç', 'ê', 'ë', 'è', 'ï', 'î', 'ì', 'Ä', 'Å', 'É', 'æ',
        'Æ', 'ô', 'ö', 'ò', 'û', 'ù', 'ÿ', 'Ö', 'Ü', '¢', '£', '¥', '₧', 'ƒ', 'á', 'í', 'ó', 'ú',
        'ñ', 'Ñ', 'ª', 'º', '¿', '⌐', '¬', '½', '¼', '¡', '«', '»', '░', '▒', '▓', '│', '┤', '╡',
        '╢', '╖', '╕', '╣', '║', '╗', '╝', '╜', '╛', '┐', '└', '┴', '┬', '├', '─', '┼', '╞', '╟',
        '╚', '╔', '╩', '╦', '╠', '═', '╬', '╧', '╨', '╤', '╥', '╙', '╘', '╒', '╓', '╫', '╪', '┘',
        '┌', '█', '▄', '▌', '▐', '▀', 'α', 'ß', 'Γ', 'π', 'Σ', 'σ', 'µ', 'τ', 'Φ', 'Θ', 'Ω', 'δ',
        '∞', 'φ', 'ε', '∩', '≡', '±', '≥', '≤', '⌠', '⌡', '÷', '≈', '°', '∙', '·', '√', 'ⁿ', '²',
        '■', ' ',
    ];
    let Some(names) = &mut entry.archive_names else { return };
    names.selected = mode;
    let raw = entry.name.as_bytes();
    names.manual = if names.legacy {
        match mode {
            1 => Some(IBM866.decode_without_bom_handling(raw).0.into_owned()),
            2 => Some(WINDOWS_1251.decode_without_bom_handling(raw).0.into_owned()),
            3 => Some(String::from_utf8_lossy(raw).into_owned()),
            4 => Some(
                raw.iter()
                    .map(|&b| {
                        if b < 128 {
                            char::from(b)
                        } else {
                            CP437
                                .get(usize::from(b - 128))
                                .copied()
                                .unwrap_or(char::REPLACEMENT_CHARACTER)
                        }
                    })
                    .collect(),
            ),
            5 => Some(encoding_rs::WINDOWS_1252.decode_without_bom_handling(raw).0.into_owned()),
            _ => None,
        }
    } else {
        None
    };
}
