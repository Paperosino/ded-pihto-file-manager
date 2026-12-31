//! Advisory checks on one destination directory at a time. Never issue mutations.
use crate::EntryName;
use std::collections::{HashMap, HashSet};

/// DOS devices reserved even when an extension is present.
#[must_use]
pub fn reserved(name: &[u8]) -> bool {
    let stem = name.split(|&b| b == b'.').next().unwrap_or_default().trim_ascii_end();
    match stem {
        [_, _, _] => {
            [b"CON", b"PRN", b"AUX", b"NUL"].iter().any(|key| stem.eq_ignore_ascii_case(*key))
        },
        [prefix @ .., b'1'..=b'9'] => {
            prefix.eq_ignore_ascii_case(b"COM") || prefix.eq_ignore_ascii_case(b"LPT")
        },
        _ => false,
    }
}

/// Byte-level separator and punctuation restrictions of the local FAT policy.
#[must_use]
pub fn forbidden(name: &[u8]) -> bool {
    name.iter().any(|b| matches!(b, b':' | b'*' | b'?' | b'"' | b'<' | b'>' | b'|' | b'\\'))
}

/// Conservative compatibility profile, not a claim about a server or ZIP extractor.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Target {
    /// Local FAT family, using long filenames.
    Fat,
    /// Local exFAT.
    ExFat,
    /// Actual comparison rules are controlled by the server.
    Smb,
    /// Check both the ZIP name field and portability on extraction.
    Zip,
    /// No reliable volume information.
    Unknown,
}

/// Independent reasons that a name may not survive a transfer.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Risk {
    /// A sibling or existing destination has an equivalent normalized spelling.
    Collision,
    /// A component or encoded ZIP path exceeds its limit.
    Length,
    /// Unsafe punctuation, control character, device stem or trailing space/dot.
    Character,
    /// No lossless Unicode spelling is available.
    Encoding,
}

/// One original selection index and its advisory replacement, never applied implicitly.
#[derive(Debug)]
pub struct Finding {
    /// Index into the original input, not a filtered list.
    pub index: usize,
    /// All applicable checks, in stable order.
    pub risks: Vec<Risk>,
    /// None when even the fallback is unsafe or cannot fit.
    pub suggestion: Option<EntryName>,
}

impl Target {
    /// User must see an uncertainty notice even when no known problem is found.
    #[must_use]
    pub fn uncertain(self) -> bool {
        matches!(self, Self::Unknown | Self::Smb | Self::Zip)
    }

    /// Check sibling components in input order. For ZIP, prefix includes the path separator.
    /// The observed byte limit, when known, is separate from the UTF-16 compatibility limit.
    #[must_use]
    pub fn check(
        self,
        names: &[EntryName],
        existing: &[EntryName],
        max_bytes: Option<usize>,
        prefix_bytes: usize,
    ) -> Vec<Finding> {
        let zip_budget = if self == Self::Zip {
            usize::from(u16::MAX).saturating_sub(prefix_bytes)
        } else {
            usize::MAX
        };
        let limit = max_bytes.unwrap_or(usize::MAX).min(zip_budget);
        let mut occupied = HashSet::new();
        let mut collisions = HashSet::new();
        for entry in existing.iter().chain(names) {
            let key = fold(entry);
            if !occupied.insert(key.clone()) {
                collisions.insert(key);
            }
        }
        let mut next = HashMap::new();
        let mut findings = Vec::new();
        for (index, name) in names.iter().enumerate() {
            let raw = name.as_bytes();
            let text = name.display();
            let mut risks = Vec::new();
            if collisions.contains(&fold(name)) {
                risks.push(Risk::Collision);
            }
            if raw.len() > limit || text.encode_utf16().count() > 255 {
                risks.push(Risk::Length);
            }
            if reserved(raw)
                || forbidden(raw)
                || raw.iter().any(|b| *b < 32)
                || matches!(raw.last(), Some(b' ' | b'.'))
                || name.contains_bidi_controls()
            {
                risks.push(Risk::Character);
            }
            if std::str::from_utf8(raw).is_err() || raw.len() > 16384 {
                risks.push(Risk::Encoding);
            }
            if risks.is_empty() {
                continue;
            }
            let suggestion = suggest(name, limit.min(255), &mut occupied, &mut next);
            findings.push(Finding { index, risks, suggestion });
        }
        findings
    }
}

fn fold(name: &EntryName) -> String {
    let text = name.display();
    let stem = text.trim_end_matches([' ', '.']);
    hics_fm_unicode::prepare(stem).map_or_else(|_| stem.to_lowercase(), |key| key.folded)
}

fn suggest(
    name: &EntryName,
    limit: usize,
    occupied: &mut HashSet<String>,
    next: &mut HashMap<String, u32>,
) -> Option<EntryName> {
    let mut clean: String = name
        .display()
        .chars()
        .map(|c| {
            if c.is_control()
                || (c.is_ascii() && forbidden(&[c as u8]))
                || crate::contains_bidi_controls(c.encode_utf8(&mut [0; 4]))
            {
                '_'
            } else {
                c
            }
        })
        .collect();
    if reserved(clean.as_bytes()) {
        clean.insert(0, '_');
    }
    let cut = clean.floor_char_boundary(limit.min(clean.len()));
    clean.truncate(cut);
    let stem = clean.trim_end_matches([' ', '.']);
    let base = if stem.is_empty() || reserved(stem.as_bytes()) { "_" } else { stem };
    if base.len() > limit {
        return None;
    }
    let candidate = EntryName::new(base.as_bytes().to_vec()).ok()?;
    let key = fold(&candidate);
    if occupied.insert(key.clone()) {
        return Some(candidate);
    }
    let counter = next.entry(key).or_insert(1);
    loop {
        *counter = counter.checked_add(1)?;
        let numbered = candidate.numbered(*counter, limit)?;
        if occupied.insert(fold(&numbered)) {
            return Some(numbered);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    type Result = std::result::Result<(), Box<dyn std::error::Error>>;

    #[test]
    fn both_sides_folded_existing_and_normalized() -> Result {
        let names = ["Straße", "STRASSE", "é", "e\u{301}", "Notes", "normal"]
            .map(|s| EntryName::new(s.as_bytes().to_vec()))
            .into_iter()
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let existing = [EntryName::new(b"notes".to_vec())?, EntryName::new(b"Notes (2)".to_vec())?];
        for target in [Target::Fat, Target::ExFat, Target::Smb, Target::Zip, Target::Unknown] {
            let findings = target.check(&names, &existing, None, 0);
            assert_eq!(findings.len(), 5);
            let mut used: HashSet<_> = existing.iter().chain(&names).map(fold).collect();
            for (index, row) in findings.iter().enumerate() {
                assert_eq!(row.index, index);
                assert_eq!(row.risks, [Risk::Collision]);
                assert!(
                    used.insert(fold(row.suggestion.as_ref().ok_or("missing suggestion")?)),
                    "duplicate suggestion at {index}"
                );
            }
            assert_eq!(names[0].as_bytes(), "Straße".as_bytes());
        }
        Ok(())
    }

    #[test]
    fn length_units_and_unknown_destinations() -> Result {
        let names = [
            EntryName::new("😀".repeat(128).into_bytes())?,
            EntryName::new("é".repeat(128).into_bytes())?,
        ];
        assert_eq!(Target::ExFat.check(&names, &[], None, 0).len(), 1);
        assert_eq!(Target::Fat.check(&names, &[], Some(255), 0).len(), 2);
        let zip = Target::Zip.check(&names, &[], None, 65535);
        assert_eq!(zip.len(), 2);
        assert!(zip.iter().all(|row| row.suggestion.is_none()), "no room after ZIP prefix");
        assert_eq!(
            [Target::Fat, Target::ExFat, Target::Smb, Target::Zip, Target::Unknown]
                .map(Target::uncertain),
            [false, false, true, true, true]
        );
        Ok(())
    }

    #[test]
    fn forbidden_bytes_and_devices_do_not_escape() -> Result {
        let names = [
            b"NUL.txt".as_slice(),
            b"aux",
            b"lpt1",
            b"ab?c",
            b"ab:c",
            b"z. ",
            b"\xff",
            b"a\tb",
            b"x\\y",
        ]
        .into_iter()
        .map(|b| EntryName::new(b.to_vec()))
        .collect::<std::result::Result<Vec<_>, _>>()?;
        let issues = Target::Smb.check(&names, &[], Some(255), 0);
        assert_eq!(issues.len(), names.len());
        assert_eq!(issues[6].risks, [Risk::Encoding]);
        let replacements = issues
            .into_iter()
            .map(|row| row.suggestion)
            .collect::<Option<Vec<_>>>()
            .ok_or("suggestions")?;
        assert_eq!(Target::Smb.check(&replacements, &[], Some(255), 0).len(), 0);
        Ok(())
    }
}
