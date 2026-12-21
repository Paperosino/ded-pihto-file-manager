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
fn extension(entry: SortEntry<'_>) -> (bool, &[u8]) {
    if entry.directory {
        return (false, b"");
    }
    let suffix = entry
        .name
        .iter()
        .rposition(|b| *b == b'.')
        .filter(|p| *p > 0)
        .map_or(&[][..], |p| &entry.name[p + 1..]);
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
impl EntrySort {
    pub(super) fn compare(self, a: SortEntry<'_>, b: SortEntry<'_>) -> Ordering {
        let group = match (self.group, self.field) {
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
            _ => Ordering::Equal,
        };
        group.then_with(|| {
            hics_fm_core::EntrySort {
                field: self.field,
                secondary: self.secondary,
                descending: self.descending,
                directories_first: self.directories_first,
            }
            .compare_with(a, b, compare_names)
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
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
