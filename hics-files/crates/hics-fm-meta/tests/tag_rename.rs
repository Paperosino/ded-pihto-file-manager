//! Race injection between admission and the real xattr write.
use hics_fm_meta::rename::Plan;
use std::{fs, os::unix::fs::symlink, path::Path};
const TAG: &str = "user.xdg.tags";
type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;
fn put(path: &Path, text: &str) -> Result {
    rustix::fs::setxattr(path, TAG, text.as_bytes(), rustix::fs::XattrFlags::empty())?;
    Ok(())
}
fn get(path: &Path) -> Result<String> {
    let mut b = [0; 512];
    let len = rustix::fs::getxattr(path, TAG, &mut b[..])?;
    Ok(String::from_utf8(b[..len].to_vec())?)
}
#[test]
fn refusal_before_and_after_admission() -> Result {
    for mode in ["changed", "replace", "redirect", "root", "denied"] {
        let d = tempfile::tempdir()?;
        let root = d.path().join("tree");
        let sub = root.join("inner");
        fs::create_dir_all(&sub)?;
        let file = sub.join("a");
        fs::write(&file, b"original")?;
        put(&file, "Old,untouched")?;
        let plan = Plan::prepare(&root, "old", "new", |_, _| true)?;
        plan.validate(|| true)?;
        let saved = d.path().join("saved");
        let other = d.path().join("other");
        fs::write(&other, b"replacement")?;
        put(&other, "Old")?;
        let result = plan.apply(0, &d.path().join("cache"), |_| {
            match mode {
                "changed" => {
                    rustix::fs::setxattr(&file, TAG, b"Newer", rustix::fs::XattrFlags::REPLACE)?
                },
                "replace" => {
                    fs::rename(&file, &saved)?;
                    fs::hard_link(&other, &file)?;
                },
                "redirect" => {
                    fs::rename(&sub, &saved)?;
                    symlink(&saved, &sub)?;
                },
                "root" => {
                    fs::rename(&root, &saved)?;
                    fs::create_dir(&root)?;
                },
                _ => return Err(hics_fm_meta::Error::Conflict),
            }
            Ok(())
        });
        assert!(result.is_err(), "unsafe publication for {mode}");
        assert_eq!(get(&other)?, "Old");
        let original = match mode {
            "root" => saved.join("inner/a"),
            "replace" => saved,
            _ => file,
        };
        assert_eq!(get(&original)?, if mode == "changed" { "Newer" } else { "Old,untouched" });
    }
    Ok(())
}
#[test]
fn late_conflict_preserves_first_commit_and_cancellation_does_not_write() -> Result {
    let d = tempfile::tempdir()?;
    let root = d.path().join("root");
    fs::create_dir(&root)?;
    let a = root.join("a");
    let b = root.join("b");
    for path in [&a, &b] {
        fs::write(path, b"x")?;
        put(path, "Old,NEW, keep ,Old")?;
    }
    assert!(
        Plan::prepare(&root, "old", "New", |i, _| i == 0).is_err(),
        "ignored cancellation during discovery"
    );
    let plan = Plan::prepare(&root, "old", "New", |_, _| true)?;
    assert!(plan.validate(|| false).is_err(), "ignored cancellation before publication");
    assert_eq!(get(&a)?, "Old,NEW, keep ,Old");
    let cache = d.path().join("cache");
    plan.apply(0, &cache, |_| Ok(()))?;
    put(&b, "external")?;
    assert!(plan.apply(1, &cache, |_| Ok(())).is_err(), "overwrote a concurrent edit");
    assert_eq!(get(&a)?, "New, keep ");
    assert_eq!(get(&b)?, "external");
    Ok(())
}
