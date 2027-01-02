//! Called only for a bounded window with one validated parent.
use super::{Uri, VfsError};

// Uri shares immutable storage. Keep the validated suffix with its owner so
// the worker can borrow the same bytes used for duplicate detection.
pub(super) struct Destination {
    uri: Uri,
    start: usize,
}

impl Destination {
    pub(super) fn split(uri: &Uri) -> Result<(&[u8], Self), VfsError> {
        let (parent, name) = crate::namespace::split_entry(uri)?;
        let start = uri.local_bytes().len() - name.len();
        Ok((parent, Self { uri: uri.clone(), start }))
    }

    pub(super) fn uri(&self) -> &Uri {
        &self.uri
    }

    pub(super) fn name(&self) -> &[u8] {
        &self.uri.local_bytes()[self.start..]
    }
}

pub(super) fn unique<'a>(mut leaves: impl Iterator<Item = &'a [u8]> + Clone) -> bool {
    // Strict order proves uniqueness. On an inversion include the entire
    // prefix in the fallback so a later repeat cannot escape detection.
    if leaves.clone().is_sorted_by(|left, right| left < right) {
        return true;
    }
    let mut seen = std::collections::HashSet::with_capacity(leaves.size_hint().0);
    leaves.all(|leaf| seen.insert(leaf))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unordered_targets_include_the_sorted_prefix() {
        let alphabet: [&[u8]; 4] = [b"a", b"aa", b"%ff", b"\xff"];
        for mut pattern in 0..256 {
            let names: [&[u8]; 4] = std::array::from_fn(|_| {
                let name = alphabet[pattern % 4];
                pattern /= 4;
                name
            });
            let expected = names.iter().enumerate().all(|(i, n)| !names[..i].contains(n));
            assert_eq!(unique(names.into_iter()), expected);
        }
        let mut names: Vec<_> = (1..=64u8).map(|i| [i]).collect();
        assert!(
            unique(names.iter().map(<[_; 1]>::as_slice)),
            "ascending destinations must be unique"
        );
        names[63] = names[0];
        assert!(
            !unique(names.iter().map(<[_; 1]>::as_slice)),
            "duplicate destination was accepted"
        );
    }
}
