//! An isolated process owns the injected mount reader. Only the mountinfo
//! records are synthetic. All files and directory descriptors are real.
use hics_fm_backend_local::{batch_directory, batch_readable, readable_copy_window};
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_vfs::{CopyFileOptions, OpContext, mounts};
use std::{fs, path::Path, sync::OnceLock};

static TABLE: OnceLock<Vec<u8>> = OnceLock::new();

fn fixture_table() -> std::io::Result<Vec<u8>> {
    TABLE.get().cloned().ok_or_else(|| std::io::Error::other("missing mount fixture"))
}

fn uri(path: &Path) -> Result<Uri, hics_fm_core::UriError> {
    Uri::from_absolute_bytes(path.as_os_str().as_encoded_bytes())
}

#[tokio::test]
async fn mixed_mount_admission_rejects_fat_ntfs_network_and_unavailable_volumes()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let mut table = b"1 0 8:1 / / rw - ext4 /dev/example rw\n".to_vec();
    let kinds = [
        "vfat",
        "exfat",
        "ntfs",
        "ntfs3",
        "fuseblk",
        "cifs",
        "smb3",
        "nfs",
        "nfs4",
        "fuse.sshfs",
        "autofs",
        "unknown",
        "ext4",
    ];
    for (number, kind) in kinds.iter().enumerate() {
        let path = root.join(kind);
        fs::create_dir(&path)?;
        fs::write(path.join("source"), b"a")?;
        let mount = number + 2;
        let point = path
            .to_str()
            .ok_or("non-UTF8 fixture root")?
            .replace('\\', "\\134")
            .replace(' ', "\\040")
            .replace('\t', "\\011")
            .replace('\n', "\\012");
        let row = format!("{mount} 1 9:{number} / {point} rw - {kind} /dev/other rw\n");
        table.extend_from_slice(row.as_bytes());
    }
    TABLE.set(table).map_err(|_| "fixture already installed")?;
    mounts::install_reader(fixture_table);
    let ctx = || OpContext::new(DirGeneration(1));
    fs::write(root.join("local"), b"x")?;
    let local = uri(&root.join("local"))?;
    let options = CopyFileOptions::private_data();
    for kind in kinds {
        let path = root.join(kind);
        if kind == "ext4" {
            let plan = mounts::cached_plan()?;
            let id = plan.at(&path).ok_or("volume missing")?.key.mount;
            mounts::mark(id, Some(mounts::MountIssue::Disconnected));
        }
        let source = uri(&path.join("source"))?;
        assert!(
            !batch_readable(vec![local.clone(), source.clone()], ctx()).await,
            "mixed-source batch accepted {kind}"
        );
        assert!(
            batch_directory(uri(&path)?, ctx()).await.is_none(),
            "directory reuse accepted {kind}"
        );
        for (src, dest) in [(source, root), (local.clone(), path.as_path())] {
            let requests = vec![
                (local.clone(), uri(&dest.join("one"))?, options, 1),
                (src, uri(&dest.join("two"))?, options, 1),
            ];
            assert!(
                readable_copy_window(requests, ctx()).await.is_none(),
                "copy window accepted {kind} at {dest:?}"
            );
            for name in ["one", "two"] {
                hics_fm_test_fs::assert_absent!(
                    dest.join(name),
                    "admission modified disk at {dest:?}"
                );
            }
        }
    }
    Ok(())
}
