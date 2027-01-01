//! Group order is independent of the direction of the sort within a group.
use super::{SortEntry, SortField, compare_names};
use std::cmp::Ordering;

#[derive(Clone, Copy, Debug)]
pub(crate) struct EntrySort {
    pub group: i32,
    pub field: SortField,
    pub secondary: Option<(SortField, bool)>,
    pub descending: bool,
    pub directories_first: bool,
}
impl Default for EntrySort {
    fn default() -> Self {
        Self {
            group: 0,
            field: SortField::Name,
            secondary: None,
            descending: false,
            directories_first: true,
        }
    }
}
impl EntrySort {
    // Persistence uses the same equivalence classes as group_cmp. Never use
    // translated/display labels (notably for non-UTF8 extensions).
    pub(crate) fn fold_key(self, entry: &super::DirEntry) -> Option<String> {
        let e = super::key(entry);
        Some(match (self.group, self.field) {
            (1, SortField::Name) | (3, _) => format!("initial:{:?}", initial(e.name)),
            (2, _) => {
                let (file, ext) = extension(e);
                format!("suffix:{file}:{:x?}", ext.to_ascii_lowercase())
            },
            (1, SortField::Allocated) => format!("allocated:{:?}", e.allocated.map(bucket)),
            (1, SortField::Size) | (4, _) => format!("size:{:?}", e.size.map(bucket)),
            (1, SortField::Modified) | (5, _) => {
                format!("day:{:?}", e.modified.map(|t| t.0.div_euclid(86400)))
            },
            (6 | 7, _) => format!("period:{}:{:?}", self.group, period(e, self.group)),
            (8 | 9, _) => format!("meta:{}:{:?}", self.group, entry.group_key),
            _ => return None,
        })
    }
    pub(crate) fn folded(self, entry: &super::DirEntry, keys: &[String]) -> bool {
        !keys.is_empty() && self.fold_key(entry).is_some_and(|k| keys.contains(&k))
    }

    fn group_cmp(self, a: SortEntry<'_>, b: SortEntry<'_>) -> Ordering {
        match (self.group, self.field) {
            (1, SortField::Name) | (3, _) => initial(a.name).cmp(&initial(b.name)),
            (1, SortField::Size) | (4, _) => a.size.map(bucket).cmp(&b.size.map(bucket)),
            (1, SortField::Allocated) => a.allocated.map(bucket).cmp(&b.allocated.map(bucket)),
            (1, SortField::Modified) | (5, _) => a
                .modified
                .map(|t| t.0.div_euclid(86400))
                .cmp(&b.modified.map(|t| t.0.div_euclid(86400))),
            (2, _) => {
                let (ad, ax) = extension(a);
                let (bd, bx) = extension(b);
                ad.cmp(&bd).then_with(|| {
                    ax.iter().map(u8::to_ascii_lowercase).cmp(bx.iter().map(u8::to_ascii_lowercase))
                })
            },
            (6 | 7, _) => period(a, self.group).cmp(&period(b, self.group)),
            _ => Ordering::Equal,
        }
    }
    pub(super) fn compare(self, a: SortEntry<'_>, b: SortEntry<'_>) -> Ordering {
        self.group_cmp(a, b).then_with(|| {
            let mut order = hics_fm_core::EntrySort::default();
            order.field = self.field;
            order.secondary = self.secondary;
            order.descending = self.descending;
            order.directories_first = self.directories_first;
            order.compare_with(a, b, compare_names)
        })
    }
}

impl EntrySort {
    pub(crate) fn summary(
        self,
        entries: &[super::DirEntry],
        indices: &[usize],
        row: usize,
    ) -> Option<String> {
        let at = |i: usize| entries.get(i).map(super::key);
        let selected = entries.get(*indices.get(row)?)?;
        let current = super::key(selected);
        let same = |i: &usize| {
            if matches!(self.group, 8 | 9) {
                return entries.get(*i).is_some_and(|other| other.group_key == selected.group_key);
            }
            at(*i).is_some_and(|entry| self.group_cmp(entry, current).is_eq())
        };
        // Equal keys form one contiguous range. No per-frame directory traversal.
        let first = indices.get(..row)?.partition_point(|i| !same(i));
        let end = row + indices.get(row..)?.partition_point(same);
        let mut kind = "text";
        let value = match (self.group, self.field) {
            (1, SortField::Name) | (3, _) => initial(current.name).map(|c| {
                if c.is_control() { c.escape_default().to_string() } else { c.to_string() }
            }),
            (2, _) => {
                let (file, suffix) = extension(current);
                if !file {
                    kind = "folders";
                    None
                } else if suffix.is_empty() {
                    kind = "none";
                    None
                } else {
                    super::EntryName::new(suffix.to_ascii_lowercase())
                        .ok()
                        .map(|n| n.display_one_line().into_owned())
                }
            },
            (1, SortField::Size | SortField::Allocated) | (4, _) => {
                kind = "size";
                let n = if self.group == 1 && self.field == SortField::Allocated {
                    current.allocated
                } else {
                    current.size
                };
                n.map(|v| bucket(v).to_string())
            },
            (1, SortField::Modified) | (5..=7, _) => {
                current.modified.and_then(hics_fm_core::utc::calendar).map(|(year, month, day)| {
                    let year = hics_fm_core::utc::year_label(year);
                    match self.group {
                        6 => format!("{year}-{month:02}"),
                        7 => year,
                        _ => format!("{year}-{month:02}-{day:02}"),
                    }
                })
            },
            (8 | 9, _) => selected.group_key.as_deref().map(|key| {
                if self.group == 8 && key.is_empty() {
                    kind = "untagged";
                }
                hics_fm_core::log_name(key.as_bytes())
            }),
            _ => return None,
        };
        Some(serde_json::json!({"kind":kind,"label":value,"count":end-first}).to_string())
    }
}
fn extension(entry: SortEntry<'_>) -> (bool, &[u8]) {
    if entry.directory {
        return (false, b"");
    }
    let suffix = entry
        .name
        .iter()
        .rposition(|b| *b == b'.')
        .filter(|p| *p > 0)
        .map_or(&[] as &[u8], |p| entry.name.get(p + 1..).unwrap_or_default());
    (true, suffix)
}
fn initial(name: &[u8]) -> Option<char> {
    let len = match name.first()? {
        0..=127 => 1,
        192..=223 => 2,
        224..=239 => 3,
        _ => 4,
    };
    std::str::from_utf8(name.get(..len)?).ok()?.chars().next()?.to_uppercase().next()
}
fn bucket(size: u64) -> usize {
    [1, 1000, 1_000_000, 1_000_000_000].partition_point(|limit| size >= *limit)
}
fn period(entry: SortEntry<'_>, group: i32) -> Option<(i32, u32)> {
    let (year, month, _) = hics_fm_core::utc::calendar(entry.modified?)?;
    Some((year, if group == 6 { u32::from(month) } else { 0 }))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn folds_match_group_boundaries() -> Result<(), Box<dyn std::error::Error>> {
        let mut rows = Vec::new();
        for (i, name) in
            [b"file.TXT".as_slice(), b"file.txt", b"file.\xff", b"file.\xfe", b"file", b"a.txt"]
                .into_iter()
                .enumerate()
        {
            let mut item = super::super::DirEntry::new(
                hics_fm_core::EntryId(u64::try_from(i)?),
                super::super::EntryName::new(name.to_vec())?,
                super::super::EntryKind::File,
            );
            item.modified =
                Some(hics_fm_vfs::Timestamp { sec: i64::try_from(i)? * 86400 - 1, nsec: 0 });
            rows.push(item);
        }
        for group in 1..=7 {
            let order = EntrySort { group, ..EntrySort::default() };
            for a in &rows {
                let key = order.fold_key(a).ok_or("missing group key")?;
                for b in &rows {
                    assert_eq!(
                        order.folded(b, std::slice::from_ref(&key)),
                        order.group_cmp(super::super::key(a), super::super::key(b)).is_eq()
                    );
                }
            }
        }
        let order = EntrySort { group: 2, ..EntrySort::default() };
        assert_ne!(order.fold_key(&rows[2]), order.fold_key(&rows[3]));
        assert_eq!(order.fold_key(&rows[0]), order.fold_key(&rows[1]));
        Ok(())
    }
    #[test]
    fn calendar_boundaries_and_filtered_counts() -> Result<(), Box<dyn std::error::Error>> {
        let mut entries = Vec::new();
        for sec in [-1, 0, 1, 2678400] {
            let mut item = super::super::DirEntry::new(
                hics_fm_core::EntryId(1),
                super::super::EntryName::new(b"a".to_vec())?,
                super::super::EntryKind::File,
            );
            item.modified =
                Some(hics_fm_vfs::Timestamp { sec, nsec: if sec == -1 { 999_999_999 } else { 0 } });
            entries.push(item);
        }
        for (group, row, title, n) in
            [(5, 0, "1969-12-31", 1), (6, 2, "1970-01", 2), (6, 3, "1970-02", 1), (7, 1, "1970", 3)]
        {
            let sort = EntrySort { group, ..EntrySort::default() };
            let info: serde_json::Value = serde_json::from_str(
                &sort.summary(&entries, &[0, 1, 2, 3], row).ok_or("summary")?,
            )?;
            assert_eq!(info["count"], n);
            assert_eq!(info["label"], title);
            let filtered: serde_json::Value =
                serde_json::from_str(&sort.summary(&entries, &[row], 0).ok_or("filtered")?)?;
            assert_eq!(filtered["count"], 1);
            assert_eq!(sort.summary(&entries, &[], 0), None);
        }
        Ok(())
    }
    #[test]
    fn initials_and_decimal_size_ranges() -> Result<(), Box<dyn std::error::Error>> {
        let mut entries = Vec::new();
        for (i, (name, bytes)) in [
            ("я", 0),
            ("Ёж", 1),
            ("ёжик", 999),
            ("А", 1000),
            ("а", 999_999),
            ("б", 1_000_000),
            ("д", 999_999_999),
            ("е", 1_000_000_000),
        ]
        .into_iter()
        .enumerate()
        {
            let mut item = super::super::DirEntry::new(
                hics_fm_core::EntryId(u64::try_from(i)?),
                super::super::EntryName::new(name.as_bytes().to_vec())?,
                super::super::EntryKind::File,
            );
            item.size = Some(bytes);
            entries.push(item);
        }
        let mut order: Vec<_> = (0..entries.len()).collect();
        for (group, wanted) in [(3, "Ё"), (4, "1")] {
            let sort = EntrySort { group, ..EntrySort::default() };
            super::super::sort_indices(&entries, &mut order, sort);
            let row = order.iter().position(|i| *i == 1).ok_or("lost row")?;
            let info: serde_json::Value =
                serde_json::from_str(&sort.summary(&entries, &order, row).ok_or("summary")?)?;
            assert_eq!(info["label"], wanted);
            assert_eq!(info["count"], 2);
        }
        assert_eq!(
            order.iter().map(|&i| bucket(entries[i].size.unwrap_or_default())).collect::<Vec<_>>(),
            [0, 1, 1, 2, 2, 3, 3, 4]
        );
        Ok(())
    }

    #[test]
    fn type_date_name_orders_missing_and_equal_values() -> Result<(), Box<dyn std::error::Error>> {
        let mut entries = Vec::new();
        for (id, mime, stamp, name) in [
            (1, None, Some(99), "unknown"),
            (2, Some("text/plain"), None, "b"),
            (3, Some("text/plain"), Some(1), "x10"),
            (4, Some("image/png"), None, "z"),
            (5, Some("text/plain"), Some(1), "x2"),
            (6, Some("text/plain"), Some(2), "z"),
            (7, Some("text/plain"), None, "a"),
            (8, Some("text/plain"), Some(1), "x2"),
        ] {
            let mut item = super::super::DirEntry::new(
                hics_fm_core::EntryId(id),
                super::super::EntryName::new(name.as_bytes().to_vec())?,
                super::super::EntryKind::File,
            );
            item.modified = stamp.map(|nsec| hics_fm_vfs::Timestamp { sec: -1, nsec });
            item.group_key = mime.map(Into::into);
            entries.push(item);
        }
        let sort = EntrySort {
            group: 9,
            field: SortField::Modified,
            descending: true,
            secondary: Some((SortField::Name, false)),
            directories_first: true,
        };
        let mut order: Vec<_> = (0..entries.len()).rev().collect();
        super::super::sort_indices(&entries, &mut order, sort);
        let names = if super::super::byte_order() { [2, 4, 7] } else { [4, 7, 2] };
        let [a, b, c] = names;
        assert_eq!(order, [3, 5, a, b, c, 6, 1, 0]);
        Ok(())
    }

    #[test]
    fn size_order_inside_types() {
        let mut rows =
            [("а.TXT", 3), ("я.png", 90), ("б.txt", 2), ("x.PNG", 8)].map(|(name, n)| SortEntry {
                name: name.as_bytes(),
                size: Some(n),
                allocated: None,
                modified: None,
                directory: false,
                id: hics_fm_core::EntryId(n),
            });
        let mut order = EntrySort { field: SortField::Size, group: 2, ..EntrySort::default() };
        for (group, descending, expected) in [
            (2, false, [8, 90, 2, 3]),
            (2, true, [90, 8, 3, 2]),
            (1, false, [2, 3, 8, 90]),
            (0, true, [90, 8, 3, 2]),
        ] {
            order.group = group;
            order.descending = descending;
            rows.sort_by(|a, b| order.compare(*a, *b));
            assert_eq!(rows.map(|r| r.id.0), expected);
        }
    }
}
