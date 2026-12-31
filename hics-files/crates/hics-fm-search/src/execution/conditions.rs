//! Conjunctive search terms. The name index cannot prove metadata predicates.
use super::*;
use hics_fm_core::{EntryClass, Field, MatchMode, parse_query};
use hics_fm_vfs::tags::search_tags;

pub(super) struct Conditions {
    query: hics_fm_core::Query,
    now: i64,
}

impl Conditions {
    pub(super) fn parse(text: &str) -> Result<Option<Self>> {
        if text.contains(['|', '(', ')'])
            || text.split_ascii_whitespace().any(|term| term.eq_ignore_ascii_case("or"))
        {
            return Ok(None);
        }
        if !text.split_ascii_whitespace().any(|token| {
            let field = token.trim_start_matches(['-', '"']).split_once(':');
            field.is_some_and(|(key, _)| matches!(key, "type" | "mtime" | "size" | "tag" | "name"))
        }) {
            return Ok(None);
        }
        let mut query = parse_query(text, MatchMode::Plain)?;
        for term in query.terms.iter_mut().chain(&mut query.negated) {
            term.text = match term.field {
                Some(Field::Type) => term.text.to_ascii_lowercase(),
                Some(Field::Tag) => folded(&term.text)?,
                Some(Field::Name) | None => folded(&term.text)?,
                _ => return Ok(None),
            };
        }
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| SearchError::Invalid("system time before epoch"))?
            .as_secs();
        Ok(Some(Self { query, now: i64::try_from(now).unwrap_or(i64::MAX) }))
    }

    pub(super) fn matches(
        &self,
        root: &fs::File,
        relative: &Path,
        m: &fs::Metadata,
    ) -> Result<bool> {
        if !self.query.matches_bounds(Some(m.len()), Some(m.mtime()), self.now) {
            return Ok(false);
        }
        let kind = if m.is_file() {
            EntryClass::File
        } else if m.is_dir() {
            EntryClass::Directory
        } else if m.is_symlink() {
            EntryClass::Symlink
        } else {
            EntryClass::Special
        };
        let name = name_key(relative)?;
        let mut tags = None;
        for term in self.query.terms.iter().chain(&self.query.negated) {
            let found = match term.field {
                Some(Field::Type) => kind.matches_name(&term.text),
                Some(Field::Tag) => {
                    if tags.is_none() {
                        let values = search_tags(root, relative, m)?;
                        tags = Some(
                            values.iter().map(|value| folded(value)).collect::<Result<Vec<_>>>()?,
                        );
                    }
                    tags.iter().flatten().any(|v| v == &term.text)
                },
                _ => name.contains(&term.text),
            };
            if found == term.negated {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

#[test]
fn conjunction_precedes_result_limit_and_uses_real_tags() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let cache = tempfile::tempdir()?;
    for name in ["invoice", "invoice.tmp", "untagged", "small"] {
        let path = dir.path().join(name);
        fs::write(&path, if name == "small" { vec![1] } else { vec![1; 2048] })?;
        if name != "untagged" {
            rustix::fs::setxattr(
                &path,
                "user.xdg.tags",
                b"Work,Team A",
                rustix::fs::XattrFlags::empty(),
            )?;
        }
    }
    fs::create_dir(dir.path().join("folder"))?;
    for base in [None, Some(cache.path())] {
        let output = run(
            dir.path(),
            "type:file mtime:<last7d size:>=1K \"tag:team a\" -name:.tmp",
            base,
            true,
            || false,
        )?;
        let report: Json = serde_json::from_str(&output)?;
        assert_eq!(report["rows"].as_array().map(Vec::len), Some(1), "{report}");
        assert_eq!(report["rows"][0]["name"], "invoice");
    }
    Ok(())
}
