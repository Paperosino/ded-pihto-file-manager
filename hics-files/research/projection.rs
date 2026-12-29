use hics_fm_core::{
    DirFilter, DirGeneration, EntryId, EntryName, MatchMode, Selection, SortField, Uri,
};
use hics_fm_vfs::{DirEntry, EntryKind, Follow, OpContext, StatSync, Timestamp, VfsError};
use std::{collections::BTreeSet, hint::black_box, sync::Arc, time::Instant};
use tokio_util::sync::CancellationToken;

#[derive(Clone, Copy)]
struct EntrySort;
impl EntrySort {
    fn folded(self, entry: &DirEntry, keys: &[String]) -> bool {
        !keys.is_empty() && entry.id.0 % 3 == 0
    }
}
fn sort_indices(_: &[DirEntry], indices: &mut [usize], _: EntrySort) {
    indices.reverse();
}
// Both versions use the same synthetic reverse ordering, without measuring sorting.
fn sort_until(
    entries: &[DirEntry],
    indices: &mut [usize],
    sort: EntrySort,
    mut cancelled: impl FnMut() -> bool,
) -> Option<()> {
    if cancelled() {
        return None;
    }
    sort_indices(entries, indices, sort);
    (!cancelled()).then_some(())
}
struct LocalBackend;
struct Meta {
    size: Option<u64>,
    blocks: Option<u64>,
    mtime: Option<Timestamp>,
}
async fn statx_batch(
    _: Arc<LocalBackend>,
    uris: Vec<Uri>,
    _: Follow,
    _: StatSync,
    _: OpContext,
    _: std::num::NonZeroUsize,
) -> Result<Vec<Result<Meta, VfsError>>, VfsError> {
    Ok(uris.iter().map(|_| Ok(Meta { size: Some(42), blocks: Some(1), mtime: None })).collect())
}
include!("functions.rs");

fn context() -> OpContext {
    OpContext::new(DirGeneration(1))
}
fn main() {
    let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
    let uri = Uri::parse("file:///probe").unwrap();
    let ids: Vec<_> = (0..100000).map(EntryId).collect();
    let mut selection = Selection::default();
    selection.select_all(&ids);
    let entries = Arc::new(
        ids.iter()
            .map(|&id| {
                let name = match id.0 % 10 {
                    0 => b".hidden".to_vec(),
                    1 => vec![0xff],
                    _ => format!("file{}", id.0).into_bytes(),
                };
                let mut row = DirEntry::new(id, EntryName::new(name).unwrap(), EntryKind::File);
                row.size = Some(7);
                row
            })
            .collect::<Vec<_>>(),
    );
    let token = CancellationToken::new();
    for hidden in [false, true] {
        for keys in [vec![], vec!["fold".into()]] {
            for mode in [MatchMode::Plain, MatchMode::Glob, MatchMode::Regex, MatchMode::Fuzzy] {
                let mut f = DirFilter::new();
                f.set_mode(mode);
                for needle in ["file", ""] {
                    f.set_needle(needle);
                    let a = base::filtered_indices(
                        &entries[..2050],
                        Some(&uri),
                        hidden,
                        EntrySort,
                        &keys,
                        &mut f,
                        &token,
                    );
                    let b = current::filtered_indices(
                        &entries[..2050],
                        Some(&uri),
                        hidden,
                        EntrySort,
                        &keys,
                        &mut f,
                        &token,
                    );
                    assert_eq!(a.unwrap().unwrap(), b.unwrap().unwrap());
                }
            }
        }
    }
    let cx = context();
    cx.cancellation.cancel();
    assert!(current::filtered_indices(
        &entries,
        None,
        true,
        EntrySort,
        &[],
        &mut DirFilter::new(),
        &cx.cancellation
    )
    .is_none());
    assert!(rt
        .block_on(current::enrich_sort_metadata(
            entries.clone(),
            Some(uri.clone()),
            SortField::Size,
            cx
        ))
        .is_err());
    let mut partial = entries[..2050].to_vec();
    partial[2049].size = None;
    let shared = Arc::new(partial);
    let updated = rt
        .block_on(current::enrich_sort_metadata(
            shared.clone(),
            Some(uri.clone()),
            SortField::Size,
            context(),
        ))
        .unwrap();
    assert_eq!(shared[2049].size, None);
    assert_eq!(updated[2049].size, Some(42));
    for case in ["filter", "metadata", "selection"] {
        let mut samples = [vec![], vec![]];
        for i in 0..34 {
            for j in 0..2 {
                let v = (i + j) % 2;
                let start = Instant::now();
                match case {
                    "filter" => {
                        let f =
                            if v == 0 { base::filtered_indices } else { current::filtered_indices };
                        let (rows, n) =
                            f(&entries, None, true, EntrySort, &[], &mut DirFilter::new(), &token)
                                .unwrap()
                                .unwrap();
                        assert_eq!((black_box(rows).len(), n), (100000, 100000));
                    },
                    "metadata" => {
                        let args = (entries.clone(), Some(uri.clone()), SortField::Size, context());
                        let out = if v == 0 {
                            rt.block_on(base::enrich_sort_metadata(args.0, args.1, args.2, args.3))
                        } else {
                            rt.block_on(current::enrich_sort_metadata(
                                args.0, args.1, args.2, args.3,
                            ))
                        }
                        .unwrap();
                        assert_eq!(Arc::ptr_eq(&out, &entries), v == 1);
                    },
                    _ => {
                        if v == 0 {
                            drop(black_box(selection.ids().collect::<BTreeSet<_>>()));
                        }
                    },
                }
                if i >= 4 {
                    samples[v].push(start.elapsed().as_nanos());
                }
            }
        }
        for t in &mut samples {
            t.sort();
            println!("{case} median {} p95 {} ns", (t[14] + t[15]) / 2, t[28]);
        }
    }
}
