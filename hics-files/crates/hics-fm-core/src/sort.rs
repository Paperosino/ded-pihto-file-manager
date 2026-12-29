//! sort module for src.
use std::cmp::Ordering;

/// Natural name ordering policy, independent of filesystem access and view rows.
///
/// ```
/// use hics_fm_core::NameSort;
/// let order = NameSort::default();
/// assert!(order.compare(b"z", true, b"a", false).is_lt());
/// assert!(order.compare(b"item2", false, b"item10", false).is_lt());
/// ```
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct NameSort {
    /// Reverse name ordering, leaving directory grouping independent.
    pub descending: bool,
    /// Keep directories before other entries in either direction.
    pub directories_first: bool,
}

/// A primary field for directory ordering. Unknown metadata is always last.
///
/// ```
/// use hics_fm_core::{EntrySort, SortField};
/// let mut order = EntrySort::default();
/// assert_eq!(order.field, SortField::Name);
/// order.field = SortField::Allocated;
/// assert_ne!(order.field, SortField::Size);
/// ```
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub enum SortField {
    /// Natural byte-name order.
    #[default]
    Name,
    /// Logical size, not allocated blocks.
    Size,
    /// Unix modification time with nanosecond precision.
    Modified,
    /// Actual filesystem allocation, independent of logical length.
    Allocated,
}

/// Borrowed sort key; does not perform metadata I/O.
///
/// ```
/// use hics_fm_core::{EntryId, EntrySort, SortEntry};
/// let raw = [0xff, b'2'];
/// let entry = SortEntry {
///     name: &raw, directory: false, size: None, allocated: None, modified: None, id: EntryId(1),
/// };
/// let other = SortEntry { name: b"\xff10", id: EntryId(2), ..entry };
/// assert!(EntrySort::default().compare(entry, other).is_lt());
/// ```
#[derive(Clone, Copy, Debug)]
pub struct SortEntry<'a> {
    /// Raw name bytes.
    pub name: &'a [u8],
    /// Directory grouping flag.
    pub directory: bool,
    /// Logical size if available.
    pub size: Option<u64>,
    /// Allocated bytes if reported by the filesystem.
    pub allocated: Option<u64>,
    /// Modification time (seconds, nanoseconds) if available.
    pub modified: Option<(i64, u32)>,
    /// Stable final tie-break, never reversed.
    pub id: crate::EntryId,
}

/// Ordering independent from Qt and filesystem access.
///
/// Use natural names to resolve a size tie.
///
/// ```
/// use hics_fm_core::{EntryId, EntrySort, NameSort, SortEntry, SortField, natural_compare};
/// use std::cmp::Ordering::Less;
/// let a = SortEntry { name: b"img2", directory: false, size: Some(12), allocated: Some(512),
///     modified: None, id: EntryId(1) };
/// let b = SortEntry { name: b"img10", id: EntryId(2), ..a };
/// let mut names = NameSort::default();
/// names.descending = false;
/// names.directories_first = true;
/// assert_eq!(names.compare(a.name, a.directory, b.name, b.directory), Less);
/// let mut sort = EntrySort::default();
/// sort.field = SortField::Size;
/// sort.secondary = Some((SortField::Name, false));
/// sort.directories_first = true;
/// sort.descending = false;
/// assert_eq!(sort.compare(a, b), Less);
/// assert_eq!(sort.compare_with(a, b, natural_compare), Less);
/// ```
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub struct EntrySort {
    /// Optional secondary key and its independent direction.
    pub secondary: Option<(SortField, bool)>,
    /// Primary field.
    pub field: SortField,
    /// Reverse known values only.
    pub descending: bool,
    /// Group directories before files independently from primary-field direction.
    pub directories_first: bool,
}
impl Default for NameSort {
    fn default() -> Self {
        Self { descending: false, directories_first: true }
    }
}
impl NameSort {
    /// Compare raw names. Equal names remain equal; callers use EntryId as a final tie-break.
    ///
    /// ```
    /// use hics_fm_core::NameSort;
    /// let mut order = NameSort::default();
    /// order.descending = true;
    /// assert!(order.compare(b"item2", false, b"item10", false).is_gt());
    /// assert!(order.compare(b"a", true, b"z", false).is_lt());
    /// order.directories_first = false;
    /// assert!(order.compare(b"a", true, b"z", false).is_gt());
    /// ```
    #[must_use]
    pub fn compare(
        self,
        left: &[u8],
        left_directory: bool,
        right: &[u8],
        right_directory: bool,
    ) -> Ordering {
        let group = if self.directories_first {
            right_directory.cmp(&left_directory)
        } else {
            Ordering::Equal
        };
        group.then_with(|| {
            let names = natural_compare(left, right);
            if self.descending { names.reverse() } else { names }
        })
    }
}
impl Default for EntrySort {
    fn default() -> Self {
        Self { secondary: None, field: SortField::Name, descending: false, directories_first: true }
    }
}
impl EntrySort {
    /// Keep directories first and equal field values ordered by EntryId.
    ///
    /// ```
    /// use hics_fm_core::{EntryId, EntrySort, SortEntry, SortField};
    /// let mut order = EntrySort::default();
    /// order.field = SortField::Modified;
    /// order.descending = true;
    /// let known = SortEntry {
    ///     name: b"x", directory: false, size: None, allocated: None,
    ///     modified: Some((100, 1)), id: EntryId(2),
    /// };
    /// let unknown = SortEntry { modified: None, id: EntryId(1), ..known };
    /// assert!(order.compare(known, unknown).is_lt());
    /// assert!(order.compare(known, SortEntry { id: EntryId(3), ..known }).is_lt());
    /// ```
    #[must_use]
    pub fn compare(self, left: SortEntry<'_>, right: SortEntry<'_>) -> Ordering {
        self.compare_with(left, right, natural_compare)
    }

    /// Apply a platform collation policy to both primary and secondary name keys.
    ///
    /// ```
    /// use hics_fm_core::{EntryId, EntrySort, SortEntry};
    /// let left = SortEntry {
    ///     name: b"file2", directory: false, size: None, allocated: None, modified: None, id: EntryId(1),
    /// };
    /// let right = SortEntry { name: b"file10", id: EntryId(2), ..left };
    /// let order = EntrySort::default();
    /// assert!(order.compare(left, right).is_lt());
    /// assert!(order.compare_with(left, right, |a, b| a.cmp(b)).is_gt());
    /// ```
    #[must_use]
    pub fn compare_with(
        self,
        left: SortEntry<'_>,
        right: SortEntry<'_>,
        names: impl Fn(&[u8], &[u8]) -> Ordering,
    ) -> Ordering {
        let by = |field, descending: bool| match field {
            SortField::Name => {
                if descending {
                    names(right.name, left.name)
                } else {
                    names(left.name, right.name)
                }
            },
            SortField::Allocated => compare_optional(left.allocated, right.allocated, descending),
            SortField::Size => compare_optional(left.size, right.size, descending),
            SortField::Modified => compare_optional(left.modified, right.modified, descending),
        };
        (if self.directories_first {
            right.directory.cmp(&left.directory)
        } else {
            Ordering::Equal
        })
        .then_with(|| by(self.field, self.descending))
        .then_with(|| self.secondary.map_or(Ordering::Equal, |(field, desc)| by(field, desc)))
        .then_with(|| left.id.cmp(&right.id))
    }
}

/// Compare names naturally without parsing arbitrary-length numeric runs into integers.
/// Equal numeric values use run length and then byte order for a deterministic total order.
///
/// ```
/// use hics_fm_core::natural_compare;
/// assert!(natural_compare(b"file2", b"file10").is_lt());
/// ```
#[must_use]
pub fn natural_compare(mut left: &[u8], mut right: &[u8]) -> Ordering {
    while let (Some(&a), Some(&b)) = (left.first(), right.first()) {
        if a.is_ascii_digit() && b.is_ascii_digit() {
            let la = left.iter().take_while(|c| c.is_ascii_digit()).count();
            let lb = right.iter().take_while(|c| c.is_ascii_digit()).count();
            let (aa, ar) = left.split_at(la);
            let (bb, br) = right.split_at(lb);
            let az = aa.iter().position(|&c| c != b'0').unwrap_or(aa.len());
            let bz = bb.iter().position(|&c| c != b'0').unwrap_or(bb.len());
            let an = aa.get(az..).unwrap_or_default();
            let bn = bb.get(bz..).unwrap_or_default();
            let order = an.len().cmp(&bn.len()).then_with(|| an.cmp(bn)).then(la.cmp(&lb));
            if order != Ordering::Equal {
                return order;
            }
            left = ar;
            right = br;
        } else {
            let order = a.cmp(&b);
            if order != Ordering::Equal {
                return order;
            }
            left = left.get(1..).unwrap_or_default();
            right = right.get(1..).unwrap_or_default();
        }
    }
    left.len().cmp(&right.len())
}
fn compare_optional<T: Ord>(left: Option<T>, right: Option<T>, descending: bool) -> Ordering {
    match (left, right) {
        (Some(left), Some(right)) => {
            if descending {
                right.cmp(&left)
            } else {
                left.cmp(&right)
            }
        },
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dotted_numeric_segments_compare_as_numbers() {
        let early = b"file.2.txt";
        let late = b"file.10.txt";
        assert_eq!(
            natural_compare(early, late),
            std::cmp::Ordering::Less,
            "ascending {early:?} vs {late:?}"
        );
        assert_eq!(
            natural_compare(late, early),
            std::cmp::Ordering::Greater,
            "reverse {late:?} vs {early:?}"
        );
    }

    #[test]
    fn comparator_is_total_transitive_and_handles_unbounded_numbers() {
        let names: &[&[u8]] = &[
            b"",
            b"a",
            b"a0",
            b"a00",
            b"a2",
            b"a10",
            b"a9999999999999999999999999999999999999999",
            b"a\xff",
        ];
        for a in names {
            for b in names {
                assert_eq!(natural_compare(a, b), natural_compare(b, a).reverse());
                for c in names {
                    if natural_compare(a, b).is_le() && natural_compare(b, c).is_le() {
                        assert!(
                            natural_compare(a, c).is_le(),
                            "natural order violates transitivity: {a:?}, {b:?}, {c:?}"
                        );
                    }
                }
            }
        }
        for pair in names.windows(2) {
            assert!(
                natural_compare(pair[0], pair[1]).is_lt(),
                "natural sequence inverted at {pair:?}"
            );
        }
    }

    #[test]
    fn descending_does_not_reverse_directories_first() {
        let sort = NameSort { descending: true, ..NameSort::default() };
        assert!(
            sort.compare(b"a", true, b"z", false).is_lt(),
            "descending sort placed file z before directory a"
        );
        assert!(
            sort.compare(b"file2", false, b"file10", false).is_gt(),
            "descending natural order must put file10 before file2"
        );
        assert!(
            sort.compare(b"\xff2", false, b"\xff10", false).is_gt(),
            "descending raw-byte numeric order reversed"
        );
        let ungrouped = NameSort { directories_first: false, ..sort };
        assert!(
            ungrouped.compare(b"a", true, b"z", false).is_gt(),
            "disabled grouping still promoted directory a"
        );
    }

    use crate::EntryId;
    #[test]
    fn secondary_only_breaks_primary_ties_and_id_is_always_ascending() {
        let a = SortEntry {
            name: b"a",
            directory: false,
            allocated: None,
            size: Some(4),
            modified: Some((1, 2)),
            id: EntryId(1),
        };
        for descending in [false, true] {
            for reverse in [false, true] {
                let order = EntrySort {
                    field: SortField::Size,
                    descending,
                    secondary: Some((SortField::Modified, reverse)),
                    directories_first: true,
                };
                let b = SortEntry { name: b"b", id: EntryId(2), ..a };
                assert!(
                    order.compare(a, b).is_lt(),
                    "secondary key overrode primary or ID tie break"
                );
                assert_eq!(
                    order.compare(a, SortEntry { modified: Some((1, 3)), ..b }).is_gt(),
                    reverse
                );
                assert_eq!(
                    order
                        .compare(a, SortEntry { size: Some(5), modified: Some((1, 1)), ..b })
                        .is_gt(),
                    descending
                );
                assert!(
                    order.compare(a, SortEntry { modified: None, ..b }).is_lt(),
                    "missing modified time promoted over known value"
                );
            }
        }
    }

    #[test]
    fn numeric_unknown_and_equal_keys_keep_total_order_in_both_directions() {
        let base = SortEntry {
            name: b"z",
            directory: false,
            allocated: None,
            size: Some(10),
            modified: Some((-1, 2)),
            id: EntryId(1),
        };
        for descending in [false, true] {
            for field in [SortField::Size, SortField::Modified] {
                let sort = EntrySort { field, descending, ..EntrySort::default() };
                let unknown = SortEntry { size: None, modified: None, id: EntryId(2), ..base };
                assert!(
                    sort.compare(base, unknown).is_lt(),
                    "unknown numeric field sorted before known for {field:?}, descending={descending}"
                );
                assert!(
                    sort.compare(unknown, base).is_gt(),
                    "known numeric field sorted after unknown for {field:?}, descending={descending}"
                );
                assert!(
                    sort.compare(base, SortEntry { name: b"a", id: EntryId(2), ..base }).is_lt(),
                    "stable ID 2 promoted on primary tie for {field:?}, descending={descending}"
                );
                assert!(
                    sort.compare(SortEntry { directory: true, ..unknown }, base).is_lt(),
                    "unknown sort value violated directory policy for {field:?}, descending={descending}"
                );
            }
        }
        let newer = SortEntry { modified: Some((-1, 3)), ..base };
        assert!(
            EntrySort { field: SortField::Modified, descending: false, ..EntrySort::default() }
                .compare(base, newer)
                .is_lt(),
            "timestamp comparison lost precision"
        );
        assert!(
            EntrySort { field: SortField::Size, descending: true, ..EntrySort::default() }
                .compare(base, SortEntry { size: Some(u64::MAX), ..base })
                .is_gt(),
            "maximum unsigned size ranked incorrectly"
        );
    }
    #[test]
    fn optional_directory_grouping_is_independent_of_all_primary_fields() {
        let file = SortEntry {
            name: b"a",
            directory: false,
            allocated: None,
            size: Some(1),
            modified: Some((1, 0)),
            id: EntryId(1),
        };
        let directory = SortEntry {
            name: b"z",
            directory: true,
            allocated: None,
            size: Some(9),
            modified: Some((9, 0)),
            id: EntryId(2),
        };
        for field in [SortField::Name, SortField::Size, SortField::Modified] {
            for descending in [false, true] {
                let grouped =
                    EntrySort { secondary: None, field, descending, directories_first: true };
                let mixed = EntrySort { directories_first: false, ..grouped };
                assert!(
                    grouped.compare(directory, file).is_lt(),
                    "primary key overrode directory grouping"
                );
                assert_eq!(mixed.compare(directory, file).is_lt(), descending);
                assert_eq!(
                    mixed.compare(file, directory),
                    mixed.compare(directory, file).reverse()
                );
            }
        }
        assert!(
            EntrySort::default().directories_first,
            "default order lost directories-first policy"
        );
    }
}
