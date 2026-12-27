//! Exercise the loaded-tree projection without filesystem access. The
//! hics-fm-testkit example measures actual directory I/O separately.
use hics_fm_core::{EntryId, EntryName, TreeState, Uri};
use std::borrow::Cow;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let root = Uri::from_absolute_bytes(b"/fixture")?;
    let inputs = [b"entry-0".as_slice(), b"raw-\xff\n"];
    let mut children = Vec::new();
    for (index, leaf) in inputs.iter().enumerate() {
        children.push((EntryId(u64::try_from(index)?), EntryName::new(leaf.to_vec())?, false));
    }
    let tree = TreeState::new_raw(root.clone(), children);
    let rows = tree.rows(&root);
    for (leaf, borrowed) in inputs.into_iter().zip([true, false]) {
        let row = rows
            .iter()
            .find(|row| row.uri.local_bytes().rsplit(|b| *b == b'/').next() == Some(leaf))
            .ok_or("projection changed a filename")?;
        if matches!(row.name, Cow::Borrowed(_)) != borrowed || row.name.contains('\n') {
            return Err("wrong storage class or unsafe label".into());
        }
    }
    Ok(())
}
