//! View-only exclusions. Never filter the backend used by mutations or traversal.
use super::*;
use std::collections::{BTreeMap as Map, BTreeSet as Names};

const LIMIT: u32 = 256 * 1024;
type Set = Names<Vec<u8>>;

fn parse(data: &[u8]) -> Set {
    if data.len() > LIMIT as usize || data.contains(&0) {
        return Set::new();
    }
    data.split(|b| *b == b'\n')
        .map(|line| line.strip_suffix(b"\r").unwrap_or(line))
        .filter(|line| hics_fm_core::EntryName::validate(line).is_ok())
        .map(<[u8]>::to_vec)
        .collect()
}

pub(super) async fn local_names(parent: &Uri, context: &OpContext) -> Set {
    let Ok(path) = parent.join(b".hidden") else { return Set::new() };
    let Ok(handle) = LocalBackend.open_read(&path, context.child()).await else {
        return Set::new();
    };
    let mut bytes = Vec::new();
    while bytes.len() <= LIMIT as usize {
        let n = u32::try_from(bytes.len()).unwrap_or(LIMIT);
        match handle.read_at(u64::from(n), LIMIT + 1 - n, context.child()).await {
            Ok(chunk) if chunk.is_empty() => break,
            Ok(chunk) => bytes.extend(chunk),
            Err(_) => {
                bytes.clear();
                break;
            },
        }
    }
    handle.close();
    parse(&bytes)
}

#[derive(Default)]
pub(super) struct Rules {
    visit: Arc<Set>,
    pane: Map<String, Arc<Set>>,
}

impl Rules {
    pub(super) fn leave(&mut self) {
        self.visit = Arc::default();
    }

    pub(super) fn snapshot_child(&self, parent: &Uri) -> Snapshot {
        Snapshot(Arc::default(), self.pane.get(parent.as_str()).cloned().unwrap_or_default())
    }
    pub(super) fn snapshot(&self, parent: &Uri) -> Snapshot {
        Snapshot(self.visit.clone(), self.pane.get(parent.as_str()).cloned().unwrap_or_default())
    }
}

pub(super) struct Snapshot(Arc<Set>, Arc<Set>);
impl Snapshot {
    pub(super) fn contains(&self, name: &[u8]) -> bool {
        self.0.contains(name) || self.1.contains(name)
    }
    pub(super) fn has_rules(&self) -> bool {
        !self.0.is_empty() || !self.1.is_empty()
    }

    pub(super) fn apply(&self, entries: &mut [DirEntry]) -> i32 {
        let mut count = 0i32;
        for entry in entries {
            let name = entry.name.as_bytes();
            entry.view_hidden |= self.contains(name);
            if entry.hidden_in_view() {
                count = count.saturating_add(1);
            }
        }
        count
    }
}

impl qobject::FolderModel {
    pub fn hide_in_view(mut self: Pin<&mut Self>, row: i32, scope: i32) {
        let state = self.rust();
        if state.busy || state.refreshing || state.sorting || state.projecting {
            return;
        }
        let Some(parent) = state.uri.as_ref().filter(|uri| uri.is_local()).map(ToString::to_string)
        else {
            return;
        };
        if scope == 0 {
            self.as_mut().rust_mut().hidden_rules.leave();
            self.as_mut().rust_mut().hidden_rules.pane.remove(&parent);
            self.as_mut().set_personal_hidden(false);
        } else {
            let Some(entry) = self.entry_at_row(row) else { return };
            if entry.uri_override.is_some() || state.show_hidden {
                return;
            }
            let name = entry.name.as_bytes().to_vec();
            let mut state = self.as_mut().rust_mut();
            let set = match scope {
                1 => &mut state.hidden_rules.visit,
                2 => state.hidden_rules.pane.entry(parent).or_default(),
                _ => return,
            };
            Arc::make_mut(set).insert(name);
            drop(state);
            self.as_mut().set_personal_hidden(true);
            self.as_mut().clear_selection();
        }
        self.refresh();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_names_and_scopes() -> Result<(), Box<dyn std::error::Error>> {
        let names = parse(b"one\r\n\xff\n../bad\n\n.\n..\n two \n#literal\n*");
        assert_eq!(names.len(), 5, "only valid components are retained");
        for name in [b"one".as_slice(), b"\xff", b" two ", b"#literal", b"*"] {
            assert!(names.contains(name), "missing raw name {name:?}");
        }
        assert!(parse(b"one\n\0").is_empty(), "binary data must not hide a prefix");
        assert!(parse(&vec![1; LIMIT as usize + 1]).is_empty(), "oversized lists ignored");
        let here = Uri::parse("file:///here")?;
        let there = Uri::parse("file:///there")?;
        let mut rules = Rules::default();
        Arc::make_mut(&mut rules.visit).insert(b"visit".to_vec());
        rules.pane.insert(here.as_str().into(), Arc::new(names));
        assert!(rules.snapshot(&here).contains(b"visit"), "visit rule present");
        assert!(!rules.snapshot_child(&there).has_rules(), "other child untouched");
        rules.leave();
        assert!(!rules.snapshot(&here).contains(b"visit"), "visit rule expired");
        assert!(rules.snapshot(&here).contains(b"one"), "pane rule retained");
        assert!(!rules.snapshot(&there).has_rules(), "different folder not affected");
        Ok(())
    }

    #[tokio::test]
    async fn local_list_never_follows_a_symlink() -> Result<(), Box<dyn std::error::Error>> {
        use std::os::unix::ffi::OsStrExt;
        let dir = tempfile::tempdir()?;
        let uri = Uri::from_absolute_bytes(dir.path().as_os_str().as_bytes())?;
        let cx = OpContext::new(DirGeneration(1));
        let path = dir.path().join(".hidden");
        std::fs::write(&path, b"private\n")?;
        assert!(local_names(&uri, &cx).await.contains(b"private".as_slice()), "regular list");
        std::fs::rename(&path, dir.path().join("elsewhere"))?;
        std::os::unix::fs::symlink("elsewhere", &path)?;
        assert!(local_names(&uri, &cx).await.is_empty(), "no symlink target read");
        Ok(())
    }
}
