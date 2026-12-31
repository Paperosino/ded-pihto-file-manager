//! An immutable usage tree. Charge each inode to the first name in breadth-first
//! raw name order. Sorting or drilling into a subtree cannot move that charge.
use super::*;
use crate::copy_sources::{Source, encode};
use serde_json::json;
use std::collections::BTreeSet;

#[derive(Default)]
pub(in crate::comparison) struct Tree(Vec<Folder>);

struct Folder {
    uri: Uri,
    parent: usize,
    rows: Vec<Row>,
    orders: [Vec<usize>; 3],
    sum: Size,
}

#[derive(Default, Clone, Copy)]
struct Size {
    logical: u64,
    allocated: u64,
    missing: usize,
}

struct Row {
    name: String,
    snapshot: String,
    child: Option<usize>,
    shared: bool,
    size: Size,
}

impl Folder {
    fn new(uri: Uri, parent: usize) -> Self {
        Self { uri, parent, rows: Vec::new(), orders: Default::default(), sum: Size::default() }
    }
    fn finish(&mut self) -> Result<(), VfsError> {
        for row in &self.rows {
            self.sum.logical = self
                .sum
                .logical
                .checked_add(row.size.logical)
                .ok_or_else(|| invalid("size overflow"))?;
            self.sum.allocated = self
                .sum
                .allocated
                .checked_add(row.size.allocated)
                .ok_or_else(|| invalid("allocation overflow"))?;
            self.sum.missing += row.size.missing;
        }
        let rows = &self.rows;
        for (sort, order) in self.orders.iter_mut().enumerate() {
            order.extend(0..rows.len());
            order.sort_by(|&a, &b| match sort {
                0 => rows[b].size.allocated.cmp(&rows[a].size.allocated),
                1 => rows[b].size.logical.cmp(&rows[a].size.logical),
                _ => rows[a].name.cmp(&rows[b].name),
            });
        }
        Ok(())
    }
}

impl Tree {
    pub(in crate::comparison) fn page(
        &self,
        folder: i32,
        sort: i32,
        reverse: bool,
        offset: i32,
    ) -> String {
        let Some(dir) = self.0.get(folder as usize) else { return "{}".into() };
        let Some(order) = dir.orders.get(sort as usize) else { return "{}".into() };
        let total = order.len();
        let start = total.min(offset.max(0) as usize);
        let rows:Vec<_>=(start..total.min(start+100)).map(|pos|{
            let row=&dir.rows[order[if reverse{total-pos-1}else{pos}]];
            let size=row.size;
            json!({"name":row.name,"snapshot":row.snapshot,"child":row.child,"shared":row.shared,
                "logical":size.logical.to_string(),"allocated":size.allocated.to_string(),"missing":size.missing,
                "fraction":size.allocated as f64 / dir.sum.allocated.max(1) as f64})
        }).collect();
        json!({"uri":dir.uri.as_str(),"parent":dir.parent,"total":total,"rows":rows,
            "logical":dir.sum.logical.to_string(),"allocated":dir.sum.allocated.to_string(),"missing":dir.sum.missing}).to_string()
    }
}

pub(in crate::comparison) async fn scan(root: Uri, cx: OpContext) -> Result<Report, VfsError> {
    let mut folders = vec![Folder::new(root, 0)];
    let mut queue = VecDeque::from([(0usize, 0usize)]);
    let mut seen = BTreeSet::new();
    let mut count = 0;
    let mut budget = PATH_BUDGET;
    while let Some((index, depth)) = queue.pop_front() {
        cx.copy_step().await?;
        let Ok(entries) = children(&folders[index].uri, &cx, &mut budget).await else {
            cx.check()?;
            folders[index].sum.missing += 1;
            continue;
        };
        for file in entries.into_values() {
            cx.check()?;
            count += 1;
            if count > LIMIT {
                folders[index].sum.missing += 1;
                break;
            }
            let mut size = Size::default();
            let mut child = None;
            let mut shared = false;
            let mut snapshot = String::new();
            if let Some(id) = file.identity {
                snapshot = encode(&[Source { uri: file.uri.clone(), expected: Some(id) }])
                    .map_err(|_| invalid("usage snapshot"))?;
                if !seen.insert((id.device_major, id.device_minor, id.inode)) {
                    shared = true;
                } else if file.kind == EntryKind::Directory {
                    if depth < 128 {
                        child = Some(folders.len());
                        queue.push_back((folders.len(), depth + 1));
                        folders.push(Folder::new(file.uri, index));
                    } else {
                        size.missing = 1;
                    }
                } else {
                    size.logical = file.size.unwrap_or_default();
                    size.allocated = file.allocated.unwrap_or_default();
                    size.missing = usize::from(
                        file.size.is_none()
                            || file.allocated.is_none()
                            || file.kind == EntryKind::Unknown,
                    );
                }
            } else {
                size.missing = 1;
            }
            folders[index].rows.push(Row { name: file.label, snapshot, child, shared, size });
        }
        if count > LIMIT {
            for (pending, _) in queue.drain(..) {
                folders[pending].sum.missing += 1;
            }
            break;
        }
    }
    for i in (0..folders.len()).rev() {
        cx.check()?;
        let (prefix, children) = folders.split_at_mut(i + 1);
        let folder = &mut prefix[i];
        for row in &mut folder.rows {
            if let Some(child) = row.child {
                row.size = children[child - i - 1].sum;
            }
        }
        folder.finish()?;
    }
    cx.check()?;
    Ok(Report { usage: Tree(folders), ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use hics_fm_core::DirGeneration;
    use std::{
        fs,
        os::unix::{
            ffi::OsStrExt,
            fs::{MetadataExt, PermissionsExt},
        },
    };

    #[tokio::test]
    async fn usage_keeps_unique_totals_partial_subtrees_and_exact_sort()
    -> Result<(), Box<dyn std::error::Error>> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        fs::create_dir(root.join("deep"))?;
        fs::create_dir(root.join("closed"))?;
        fs::set_permissions(root.join("closed"), fs::Permissions::from_mode(0))?;
        fs::write(root.join("real"), vec![5; 8192])?;
        fs::hard_link(root.join("real"), root.join("deep/link"))?;
        fs::File::create(root.join("deep/sparse"))?.set_len(1 << 24)?;
        let root_uri = Uri::from_absolute_bytes(root.as_os_str().as_bytes())?;
        let cx = OpContext::new(DirGeneration(1));
        let result = scan(root_uri.clone(), cx.child()).await?;
        fs::set_permissions(root.join("closed"), fs::Permissions::from_mode(0o700))?;
        let get = |idx, sort, reverse| {
            serde_json::from_str::<serde_json::Value>(&result.usage.page(idx, sort, reverse, 0))
        };
        let top = get(0, 0, false)?;
        assert_eq!(top["missing"], 1, "denied subtree");
        assert_eq!(top["logical"], ((1 << 24) + 8192).to_string(), "unique logical");
        assert_eq!(
            top["allocated"],
            ((fs::metadata(root.join("real"))?.blocks()
                + fs::metadata(root.join("deep/sparse"))?.blocks())
                * 512)
                .to_string(),
            "unique allocated"
        );
        assert_eq!(top["rows"][0]["name"], "real", "allocated order");
        let deep = &get(0, 1, false)?["rows"][0];
        assert_eq!(deep["name"], "deep", "logical order");
        let sub = get(i32::try_from(deep["child"].as_i64().ok_or("child")?)?, 2, false)?;
        assert_eq!(sub["rows"][0]["shared"], true, "additional link");
        assert_eq!(sub["parent"], 0, "back to root");
        assert_eq!(get(0, 2, true)?["rows"][0]["name"], "real", "reverse name order");
        cx.cancellation.cancel();
        assert!(matches!(scan(root_uri, cx).await, Err(VfsError::Cancelled)), "cancelled walk");
        Ok(())
    }
}
