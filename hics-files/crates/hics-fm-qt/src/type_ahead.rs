//! Cancellable worker scan over a stable view snapshot. No QObject is used here.
use crate::search_text::prepare;
use hics_fm_core::{EntryId, MatchRank, type_ahead_rank, type_ahead_rows};
use hics_fm_vfs::{DirEntry, OpContext, VfsError};

pub(crate) fn search(
    entries: &[DirEntry],
    visible: &[usize],
    prefix: &str,
    current: Option<usize>,
    reverse: bool,
    include_current: bool,
    context: &OpContext,
) -> Result<Option<(EntryId, String)>, VfsError> {
    context.check()?;
    let query = prepare(prefix).map_err(|error| VfsError::InvalidInput(error.to_string()))?;
    let mut best: Option<(MatchRank, &DirEntry)> = None;
    let mut folded = String::new();
    for row in type_ahead_rows(visible.len(), current, reverse, include_current) {
        context.check()?;
        let entry = visible
            .get(row)
            .and_then(|index| entries.get(*index))
            .ok_or_else(|| VfsError::InvalidInput("stale type-ahead projection".into()))?;
        let display = entry.name.display();
        let unicode;
        let key = if display.is_ascii() && display.len() <= 16_384 {
            folded.clear();
            folded.push_str(&display);
            folded.make_ascii_lowercase();
            hics_fm_core::MatchText { original: &display, folded: &folded }
        } else {
            unicode =
                prepare(&display).map_err(|error| VfsError::InvalidInput(error.to_string()))?;
            unicode.as_match_text()
        };
        if let Some(rank) = type_ahead_rank(key, query.as_match_text()) {
            if best.as_ref().is_none_or(|(previous, _)| rank > *previous) {
                best = Some((rank, entry));
            }
        }
    }
    context.check()?;
    Ok(best.map(|(_, entry)| (entry.id, entry.name.display_one_line().into_owned())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use hics_fm_core::{DirGeneration, EntryName};
    use hics_fm_vfs::EntryKind;
    #[test]
    fn worker_uses_unicode_keys_current_projection_and_raw_identity()
    -> Result<(), Box<dyn std::error::Error>> {
        let entries = ["Other", "Straße", "и\u{306}ога", "STRASSE"]
            .iter()
            .enumerate()
            .map(|(index, name)| {
                Ok(DirEntry::new(
                    EntryId(u64::try_from(index)?),
                    EntryName::new(name.as_bytes().to_vec())?,
                    EntryKind::File,
                ))
            })
            .collect::<Result<Vec<_>, Box<dyn std::error::Error>>>()?;
        let context = OpContext::new(DirGeneration(1));
        assert!(
            matches!(
                search(&entries, &[usize::MAX], "a", None, false, false, &context),
                Err(VfsError::InvalidInput(_))
            ),
            "stale projection must be rejected"
        );
        let visible = [3, 1, 2, 0];
        assert_eq!(
            search(&entries, &visible, "strasse", Some(0), false, false, &context)?
                .map(|(id, _)| id),
            Some(EntryId(1))
        );
        assert_eq!(
            search(&entries, &visible, "ЙО", None, false, false, &context)?.map(|(id, _)| id),
            Some(EntryId(2))
        );
        assert!(
            search(&entries, &visible, "zzzz", None, false, false, &context)?.is_none(),
            "prefix zzzz unexpectedly matched a visible row"
        );
        assert_eq!(entries[2].name.as_bytes(), "и\u{306}ога".as_bytes());
        Ok(())
    }
    #[test]
    fn cancellation_and_expired_deadline_prevent_search() -> Result<(), Box<dyn std::error::Error>>
    {
        let mut context = OpContext::new(DirGeneration(1));
        context.deadline = Some(std::time::Instant::now());
        assert!(
            matches!(search(&[], &[], "a", None, false, false, &context), Err(VfsError::Timeout)),
            "expired empty search for a must report Timeout"
        );
        context.cancellation.cancel();
        assert!(
            matches!(search(&[], &[], "a", None, false, false, &context), Err(VfsError::Cancelled)),
            "cancelled empty search for a must report Cancelled"
        );
        Ok(())
    }
}
