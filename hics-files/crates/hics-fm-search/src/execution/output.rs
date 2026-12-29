//! Bound work between cancellation checks while ordering and publishing hits.
use super::{Json, Result, SearchError};
use std::cmp::Ordering;

fn checkpoint(cancel: &impl Fn() -> bool) -> Result<()> {
    if cancel() { Err(SearchError::Cancelled) } else { Ok(()) }
}

// A comparator must remain a total order even when the user cancels. Sort
// bounded runs with the original comparator, then merge with left-first ties.
pub(super) fn ordered<T>(
    mut items: Vec<T>,
    compare: &impl Fn(&T, &T) -> Ordering,
    cancel: &impl Fn() -> bool,
) -> Result<Vec<T>> {
    checkpoint(cancel)?;
    if items.len() <= 64 {
        items.sort_by(compare);
        checkpoint(cancel)?;
        return Ok(items);
    }
    let len = items.len();
    let tail = items.split_off(len / 2);
    let mut left = ordered(items, compare, cancel)?.into_iter().peekable();
    let mut right = ordered(tail, compare, cancel)?.into_iter().peekable();
    let mut merged = Vec::with_capacity(len);
    while let (Some(a), Some(b)) = (left.peek(), right.peek()) {
        checkpoint(cancel)?;
        let source = if compare(a, b).is_gt() { &mut right } else { &mut left };
        merged.extend(source.next());
    }
    for item in left.chain(right) {
        checkpoint(cancel)?;
        merged.push(item);
    }
    Ok(merged)
}

pub(super) fn encode(report: &Json, cancel: &impl Fn() -> bool) -> Result<String> {
    let fields = report.as_object().ok_or("missing search report")?;
    let mut bytes = vec![b'{'];
    for (index, (name, value)) in fields.iter().enumerate() {
        if index != 0 {
            bytes.push(b',');
        }
        serde_json::to_writer(&mut bytes, name)?;
        bytes.push(b':');
        if name == "rows" {
            bytes.push(b'[');
            for (i, row) in value.as_array().ok_or("missing search rows")?.iter().enumerate() {
                checkpoint(cancel)?;
                if i != 0 {
                    bytes.push(b',');
                }
                serde_json::to_writer(&mut bytes, row)?;
            }
            bytes.push(b']');
        } else {
            serde_json::to_writer(&mut bytes, value)?;
        }
    }
    bytes.push(b'}');
    let encoded = String::from_utf8(bytes).map_err(|_| "invalid encoded search report")?;
    checkpoint(cancel)?;
    Ok(encoded)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::cell::Cell;

    #[test]
    fn cancelled_merge_and_output_discard_partial_rows_and_retry() -> Result<()> {
        let calls = Cell::new(0);
        let stop = |at| {
            calls.set(calls.get() + 1);
            calls.get() == at
        };
        let rows: Vec<_> = (0..128).rev().map(|n| (n % 5, n)).collect();
        let cmp = |a: &(i32, i32), b: &(i32, i32)| a.0.cmp(&b.0);
        // Root + two leaves (entry and exit), then two merge steps.
        assert!(
            matches!(ordered(rows.clone(), &cmp, &|| stop(7)), Err(SearchError::Cancelled)),
            "ranking did not propagate cancellation"
        );
        assert_eq!(calls.get(), 7);
        let mut expected = rows.clone();
        expected.sort_by(cmp);
        assert_eq!(ordered(rows, &cmp, &|| false)?, expected);
        let report = json!({"rows":[{"name":"a\"б"},{"name":"c"}],"partial":false,"visited":2});
        for at in [2, 3] {
            calls.set(0);
            assert!(
                matches!(encode(&report, &|| stop(at)), Err(SearchError::Cancelled)),
                "JSON encoding ignored cancellation"
            );
            assert_eq!(calls.get(), at);
        }
        assert_eq!(encode(&report, &|| false)?, report.to_string());
        Ok(())
    }
}
