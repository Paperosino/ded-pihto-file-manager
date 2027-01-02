//! Result metadata is computed in the index worker. Offsets are Qt UTF-16 units.
use super::{Json, Result, folded, json};

fn ranges(name: &str, needle: &str) -> Result<Vec<[usize; 2]>> {
    if needle.is_empty() {
        return Ok(Vec::new());
    }
    let normalized = folded(name)?;
    // Default folding and NFC preserve ASCII byte and UTF-16 offsets.
    // Test the original name because a non-ASCII character can fold to ASCII.
    if name.is_ascii() {
        return Ok(normalized.match_indices(needle).map(|(i, part)| [i, i + part.len()]).collect());
    }
    let mut bounds = vec![(0, 0)];
    let mut utf16 = 0;
    for (byte, c) in name.char_indices() {
        utf16 += c.len_utf16();
        let end = byte + c.len_utf8();
        let prefix = folded(name.get(..end).ok_or("invalid name boundary")?)?;
        if normalized.starts_with(&prefix) {
            bounds.push((prefix.len(), utf16));
        }
    }
    let mut out = Vec::new();
    for (start, part) in normalized.match_indices(needle) {
        let first = bounds.iter().rev().find(|(b, _)| *b <= start).map_or(0, |p| p.1);
        let last = bounds.iter().find(|(b, _)| *b >= start + part.len()).map_or(utf16, |p| p.1);
        if last > first && out.last() != Some(&[first, last]) {
            out.push([first, last]);
        }
    }
    Ok(out)
}

/// # Errors: returns an error when the operation fails.
pub(super) fn explain(row: &mut Json, needle: &str, content: Option<f32>) -> Result<()> {
    let name = row.get("name").and_then(Json::as_str).ok_or("missing name")?;
    let spans = ranges(name, needle)?;
    // Filename filtering is a predicate with deterministic raw-name order.
    // Only the content query uses the searcher's BM25 ranking.
    let binary = u8::from(content.is_none() && !needle.is_empty());
    let score = content.unwrap_or_else(|| f32::from(binary));
    let fields = row.as_object_mut().ok_or("invalid hit")?;
    fields.insert("ranges".into(), json!(spans));
    fields.insert(
        "scoreParts".into(),
        json!({"bm25_name":0,"bm25_ngram":0,"bm25_path":0,
        "bm25_content":content.unwrap_or_default(),"nameMatch":binary,
        "boost_exact_name":0,"boost_recency":0,"boost_scope":0,"boost_tags":0,"total":score}),
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ascii_offsets_and_expanding_folds() -> Result<()> {
        assert_eq!(ranges("xAaAaA", "aa")?, [[1, 3], [3, 5]]);
        assert_eq!(ranges("xAaAaA", "é")?, Vec::<[usize; 2]>::new());
        assert_eq!(ranges("ß", "s")?, [[0, 1]]);
        assert!(ranges(&"a".repeat(16 * 1024 + 1), "a").is_err(), "oversized name accepted");
        Ok(())
    }

    #[test]
    fn unicode_ranges_and_score() -> Result<()> {
        assert_eq!(ranges("😀Straße<SS>", "ss")?, [[6, 7], [9, 11]]);
        assert_eq!(ranges("и\u{306}", "й")?, [[0, 2]]);
        let mut row = json!({"name":"file"});
        explain(&mut row, "", Some(2.5))?;
        assert_eq!(row["scoreParts"]["total"], 2.5);
        assert_eq!(row["scoreParts"]["boost_recency"], 0);
        Ok(())
    }
}
