//! The strings the accessibility tree publishes, checked against the catalogs that ship
//! (docs/spec/21-accessibility-i18n.md REQ-A11Y-008/009/011/016, REQ-I18N-006).
//!
//! `HICS_FM_SMOKE_A11Y` reads the real tree, but it reads it in *one* catalog per run and
//! only for the text an entry happens to produce. A string that no catalog carries is
//! therefore not caught by it: Qt falls back to the English source, the row description
//! still looks plausible, and the probe passes. That is exactly how the a11y wave shipped:
//! `Contents of folder %1`, `%1, sorted by %2`, `%n entries` and `Quick view: %1` were
//! missing from both catalogs while the probe reported both languages green.
//!
//! This module reads the `.ts` files that are compiled into the binary and answers Qt's
//! question — does this context carry this source — for the exact contexts the QML uses.
//! The QML engine derives an unnamed file's context from the file name (`HicsFileManager`,
//! `FileView`, ...), which is why `FileView.qml`'s strings are not under `HicsFileManager`.
//!
//! What this proves and what it does not: it proves the catalogs **carry** the strings, in
//! both languages, with a translation that is finished and keeps its placeholders. Whether
//! Qt *finds* them at runtime is the probe's job, and a typo in a context name would pass
//! here (the translations exist, under a context nothing asks for). The two checks are
//! deliberately different so that neither can hide the other's failure.

use std::collections::BTreeMap;

/// One catalog: context → source text → translation.
pub type Catalog = BTreeMap<String, BTreeMap<String, String>>;

/// The English catalog as it ships.
pub const EN_TS: &str = include_str!("../../../i18n/hics-files_en.ts");

/// The Russian catalog as it ships.
pub const RU_TS: &str = include_str!("../../../i18n/hics-files_ru.ts");

/// A string the accessible tree cannot do without: the context the QML asks it in and the
/// source text itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Required {
    pub context: &'static str,
    pub source: &'static str,
}

/// The view container: name and description (REQ-A11Y-008/011).
///
/// These strings are translated in `HicsFileManager.qml`, whose context they carry, and
/// read by the `FileView` element it contains; the properties are passed down the element
/// tree. A screen reader gets them from the tree either way.
const VIEW_CONTAINER: &[Required] = &[
    Required { context: "HicsFileManager", source: "Contents of folder %1" },
    Required { context: "HicsFileManager", source: "Folder contents" },
    Required { context: "HicsFileManager", source: "%1, sorted by %2" },
    // The sort field is one of three words inside the description above.
    Required { context: "HicsFileManager", source: "name" },
    Required { context: "HicsFileManager", source: "size" },
    Required { context: "HicsFileManager", source: "modified" },
    // The count is a plural: Russian needs three forms for it to read naturally.
    Required { context: "HicsFileManager", source: "%n entries" },
];

/// The row: `Description` is the kind, the size and the date (REQ-A11Y-009/010). The
/// type word comes from `typeDescription`; the size and the date are formatted by
/// `Format`, which is the same source the Size and Modified columns read.
const ROW: &[Required] = &[
    Required { context: "FileDelegate", source: "Folder" },
    Required { context: "FileDelegate", source: "%1 (%2 bytes)" },
];

/// The date inside a row description: `qsTr("modified %1")` is written in the delegate's
/// description binding in `HicsFileManager.qml`, so that is the context it was extracted
/// under. It is separate from `ROW` only because it comes from a different binding.
const ROW_DATE: Required = Required { context: "HicsFileManager", source: "modified %1" };

/// The modal (REQ-A11Y-016): the dialog announces the entry it shows. Its name is
/// translated in `QuickView.qml` and announced by the window's `announceOpened`. The two
/// strings sit in the `HicsFileManager` context because they were first extracted from the
/// window's `announceOpened` call; the QML asks them of `QuickView`. Qt's lookup is by
/// context and source, so the announcement finds them under the name they were extracted
/// with — a context rename in the extractor would be the change that breaks it, and this
/// list is what would notice.
const MODAL: &[Required] = &[
    Required { context: "HicsFileManager", source: "Quick view: %1" },
    Required { context: "HicsFileManager", source: "Quick view" },
];

/// Every string this check requires, in the contexts the QML calls them from.
pub const REQUIRED: &[Required] = &[
    // View container.
    VIEW_CONTAINER[0],
    VIEW_CONTAINER[1],
    VIEW_CONTAINER[2],
    VIEW_CONTAINER[3],
    VIEW_CONTAINER[4],
    VIEW_CONTAINER[5],
    VIEW_CONTAINER[6],
    // Row.
    ROW[0],
    ROW[1],
    ROW_DATE,
    // Modal.
    MODAL[0],
    MODAL[1],
];

/// Decode the five XML entities Qt's `lupdate` writes in a source or translation.
fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let Some(end) = rest.find(';') else {
            out.push_str(rest);
            return out;
        };
        let entity = &rest[1..end];
        let decoded = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => None,
        };
        match decoded {
            Some(character) => {
                out.push(character);
                rest = &rest[end + 1..];
            },
            // Not an entity this format uses: keep the character as it came.
            None => {
                out.push('&');
                rest = &rest[1..];
            },
        }
    }
    out.push_str(rest);
    out
}

/// The text content of an element, with `<byte value="x…"/>` turned back into a character.
///
/// `lupdate` writes a character it cannot put in the attribute-free text as a `byte`
/// element, and the catalogs use that for the byte-name hint's `\xHH`. Dropping such an
/// element silently shortens the source and would make a mismatch pass.
fn element_text(xml: &str) -> String {
    let mut out = String::new();
    let mut rest = xml;
    while let Some(at) = rest.find('<') {
        out.push_str(&rest[..at]);
        let tail = &rest[at..];
        let Some(end) = tail.find('>') else { break };
        let tag = &tail[..=end];
        if let Some(value) = tag.strip_prefix("<byte value=\"") {
            let value = value.trim_end_matches("/>").trim_end_matches('"');
            let character = match value {
                "x0" => Some('\0'),
                "x9" => Some('\t'),
                "xa" => Some('\n'),
                "xd" => Some('\r'),
                other => u32::from_str_radix(other.trim_start_matches('x'), 16)
                    .ok()
                    .and_then(char::from_u32),
            };
            if let Some(character) = character {
                out.push(character);
            }
        }
        rest = &tail[end + 1..];
    }
    out.push_str(rest);
    unescape(&out)
}

/// Parse a `.ts` catalog into context → source → translation.
///
/// Only what the check needs is read: the context name, each `<source>`, each
/// `<translation>` and whether it is unfinished. A plural translation's `numerusform`s are
/// joined so an empty form is visible in the result.
#[must_use]
pub fn parse(xml: &str) -> Catalog {
    let mut catalog = Catalog::new();
    for context in xml.split("<context>").skip(1) {
        let context = context.split("</context>").next().unwrap_or_default();
        let name = context
            .split_once("<name>")
            .and_then(|(_, rest)| rest.split_once("</name>"))
            .map_or_else(String::new, |(name, _)| element_text(name));
        if name.is_empty() {
            continue;
        }
        let messages = catalog.entry(name).or_default();
        for message in context.split("<message").skip(1) {
            let message = message.split("</message>").next().unwrap_or_default();
            let source = message
                .split_once("<source>")
                .and_then(|(_, rest)| rest.split_once("</source>"))
                .map_or_else(String::new, |(text, _)| element_text(text));
            let translation = message
                .split_once("<translation")
                .and_then(|(_, rest)| rest.split_once('>'))
                .map_or_else(String::new, |(tag, body)| {
                    let unfinished =
                        tag.contains("type=\"unfinished\"") || tag.contains("type='unfinished'");
                    let forms: Vec<String> = body
                        .split("<numerusform>")
                        .skip(1)
                        .map(|form| {
                            element_text(form.split("</numerusform>").next().unwrap_or_default())
                        })
                        .collect();
                    let text = if forms.is_empty() {
                        element_text(body.split("</translation>").next().unwrap_or_default())
                    } else {
                        forms.join("\u{1f}")
                    };
                    if unfinished { String::new() } else { text }
                });
            if source.is_empty() {
                continue;
            }
            messages.entry(source).or_insert(translation);
        }
    }
    catalog
}

/// Why a required string is not usable.
#[derive(Debug, PartialEq, Eq)]
pub enum Missing {
    /// The context is not in the catalog at all.
    Context,
    /// The context is there but the source text is not under it.
    Source,
    /// The source is there but the translation is unfinished or empty.
    Translation,
}

/// How many placeholders `%1…%9` and `%n` a text carries, in order.
#[must_use]
pub fn placeholders(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    let bytes: Vec<char> = text.chars().collect();
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == '%' && at + 1 < bytes.len() {
            let next = bytes[at + 1];
            if next == 'n' {
                found.push("%n".to_owned());
                at += 2;
                continue;
            }
            if ('1'..='9').contains(&next) {
                found.push(format!("%{next}"));
                at += 2;
                continue;
            }
        }
        at += 1;
    }
    found
}

/// Check every required string against one catalog.
///
/// `%n` needs a plural translation with one form per language category; a singular
/// translation of a `%n` source is not a translation a screen reader can hear correctly.
///
/// # Errors
/// Returns the first string that is not usable, with the reason.
pub fn check(catalog: &Catalog, required: &[Required]) -> Result<(), (Required, Missing)> {
    for entry in required {
        let Some(messages) = catalog.get(entry.context) else {
            return Err((*entry, Missing::Context));
        };
        let Some(translation) = messages.get(entry.source) else {
            return Err((*entry, Missing::Source));
        };
        if translation.trim().is_empty() {
            return Err((*entry, Missing::Translation));
        }
        let wanted = placeholders(entry.source);
        if entry.source.contains("%n") {
            // One form per `numerusform`; every form must keep `%n` and the other markers.
            let forms: Vec<&str> = translation.split('\u{1f}').collect();
            if forms.len() < 2 || forms.iter().any(|form| placeholders(form) != wanted) {
                return Err((*entry, Missing::Translation));
            }
        } else if placeholders(translation) != wanted {
            return Err((*entry, Missing::Translation));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_catalogs_carry_every_string_the_accessible_tree_needs() {
        for (language, text) in [("en", EN_TS), ("ru", RU_TS)] {
            let catalog = parse(text);
            // A catalog that parsed to (almost) nothing would make every check below pass.
            let messages: usize = catalog.values().map(BTreeMap::len).sum();
            assert!(messages > 400, "{language}: only {messages} messages parsed");
            let verdict = check(&catalog, REQUIRED);
            assert!(
                verdict.is_ok(),
                "{language}: {:?}",
                verdict.err().map(|(entry, reason)| (entry.context, entry.source, reason))
            );
        }
    }

    #[test]
    fn russian_plural_for_the_entry_count_has_three_forms() {
        let catalog = parse(RU_TS);
        let forms = catalog["HicsFileManager"]["%n entries"].split('\u{1f}').collect::<Vec<_>>();
        assert_eq!(forms.len(), 3, "{forms:?}");
        assert!(forms.iter().all(|form| form.contains("%n")), "{forms:?}");
    }

    #[test]
    fn a_string_is_judged_by_its_own_context() {
        // The row strings live in `FileDelegate`, not in `HicsFileManager`: Qt derives the
        // context from the file name, and asking the wrong file answers "missing" even
        // though the translation exists. This is the failure the module was written for.
        let catalog = parse(RU_TS);
        let wrong = Required { context: "FileView", source: "Folder" };
        assert!(matches!(check(&catalog, &[wrong]), Err((_, Missing::Source))));
        let wrong_context = Required { context: "FolderTree", source: "Folder" };
        assert!(matches!(check(&catalog, &[wrong_context]), Err((_, Missing::Source))));
        let right = Required { context: "FileDelegate", source: "Folder" };
        assert!(check(&catalog, &[right]).is_ok());
    }

    #[test]
    fn an_unfinished_or_emptied_translation_is_rejected() {
        let text = r#"<?xml version='1.0' encoding='utf-8'?>
<TS version="2.1"><context><name>FileView</name>
<message><source>Contents of folder %1</source><translation type="unfinished"></translation></message>
</context></TS>"#;
        let catalog = parse(text);
        let entry = Required { context: "FileView", source: "Contents of folder %1" };
        assert_eq!(check(&catalog, &[entry]), Err((entry, Missing::Translation)));
    }

    #[test]
    fn a_translation_that_drops_a_placeholder_is_rejected() {
        let text = r#"<?xml version='1.0' encoding='utf-8'?>
<TS version="2.1"><context><name>QuickView</name>
<message><source>Quick view: %1</source><translation>Быстрый просмотр</translation></message>
</context></TS>"#;
        let catalog = parse(text);
        let entry = Required { context: "QuickView", source: "Quick view: %1" };
        assert_eq!(check(&catalog, &[entry]), Err((entry, Missing::Translation)));
    }

    #[test]
    fn entities_and_byte_elements_survive_parsing() {
        let text = r#"<?xml version='1.0' encoding='utf-8'?>
<TS version="2.1"><context><name>NewFolderEditor</name>
<message><source>Byte name: <byte value="x5c"/>xHH &amp; more</source><translation>Байтовое имя: <byte value="x5c"/>xHH &amp; ещё</translation></message>
</context></TS>"#;
        let catalog = parse(text);
        assert!(
            catalog["NewFolderEditor"].contains_key(r"Byte name: \xHH & more"),
            "{:?}",
            catalog
        );
        assert_eq!(
            catalog["NewFolderEditor"][r"Byte name: \xHH & more"],
            r"Байтовое имя: \xHH & ещё"
        );
    }
}
