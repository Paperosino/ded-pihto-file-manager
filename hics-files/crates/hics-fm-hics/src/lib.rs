//! Optional shell contracts. Resolution uses the caller's validated executable lookup.
use std::ffi::{OsStr, OsString};
use std::path::PathBuf;

/// Preserve argument boundaries and the direct launch fallback.
pub fn wrap_launch(args: &mut Vec<OsString>, lookup: impl FnOnce(&OsStr) -> Option<PathBuf>) {
    if let Some(launcher) = lookup(OsStr::new("hics-launch")) {
        args.splice(..0, [launcher.into_os_string(), "--".into()]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::ffi::OsStringExt;

    #[test]
    fn fallback_and_wrapped_launch_preserve_raw_arguments() {
        let raw = OsString::from_vec(vec![0xff, b' ', b'$']);
        let mut argv = vec![OsString::from("/a b"), raw.clone()];
        wrap_launch(&mut argv, |_| None);
        assert_eq!(argv, [OsString::from("/a b"), raw.clone()]);
        wrap_launch(&mut argv, |name| {
            assert_eq!(name, "hics-launch");
            Some(PathBuf::from("/bin/hics-launch"))
        });
        assert_eq!(argv, ["/bin/hics-launch".into(), "--".into(), "/a b".into(), raw]);
    }
}
