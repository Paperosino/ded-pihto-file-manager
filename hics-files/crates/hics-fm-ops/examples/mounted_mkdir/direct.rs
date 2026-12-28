//! Bounded mounted direct copy with a controlled statvfs report.
use super::*;
use hics_fm_vfs::{CopyFileOptions, CopySafety};
use std::fs;

pub(super) async fn exercise() -> Result<(), Box<dyn std::error::Error>> {
    let base = std::path::PathBuf::from(std::env::args_os().nth(1).ok_or("missing fixture")?);
    let backing = base.join("backing");
    let limit = backing.join("capacity-limited");
    fs::write(&limit, b"")?;
    let original = base.join("original-direct");
    let data = vec![0x67; 6144];
    fs::write(&original, &data)?;
    let uri = |p: &std::path::Path| Uri::from_absolute_bytes(p.as_os_str().as_bytes());
    let from = uri(&original)?;
    let mut options = CopyFileOptions::private_data();
    options.reflink = false;
    options.preserve_sparse = false;
    for case in ["deny", "occupied", "ok", "full", "late"] {
        let leaf = format!("direct-{case}");
        let path = backing.join(&leaf);
        let target = uri(&base.join("mount").join(&leaf))?;
        let mut context = OpContext::new(DirGeneration(1));
        context.direct_copy_confirmed = case != "deny";
        if case == "occupied" {
            fs::write(&path, b"competitor")?;
        }
        let mut op = LocalBackend.copy_file(&from, &target, options, context.child());
        if case == "late" {
            timeout(Duration::from_secs(3), async {
                while !backing.join("entered-direct-late").try_exists()? {
                    tokio::select! {
                        result = &mut op => return Err(format!("early {case} {result:?}").into()),
                        () = sleep(Duration::from_millis(10)) => {}
                    }
                }
                Ok::<_, Box<dyn std::error::Error>>(())
            })
            .await??;
            context.cancellation.cancel();
        }
        let result = timeout(Duration::from_secs(2), op).await;
        if case == "late" {
            fs::write(backing.join("release-direct-late"), b"")?;
        }
        let result = result?;
        match case {
            "deny" => {
                assert!(
                    matches!(result, Err(VfsError::NoSpace { needed: Some(_), .. })),
                    "no consent {result:?}"
                );
                assert!(!path.try_exists()?, "file created without confirmation");
            },
            "occupied" => {
                assert!(
                    matches!(&result,Err(VfsError::Io{source,..}) if source.kind()==std::io::ErrorKind::AlreadyExists),
                    "occupied {result:?}"
                );
                assert_eq!(fs::read(path)?, b"competitor");
            },
            "ok" => {
                let receipt = result?;
                assert_eq!(receipt.safety, CopySafety::Direct);
                assert_eq!(receipt.logical_bytes, 6144);
                assert_eq!(fs::read(path)?, data);
            },
            "full" => {
                assert!(
                    matches!(&result, Err(VfsError::Published { uri,source }) if uri==&target && source.raw_os_error()==Some(libc::ENOSPC)),
                    "full {result:?}"
                );
                assert!(path.try_exists()?, "published file not present");
            },
            _ => {
                assert!(
                    matches!(&result,Err(VfsError::Io{source,..}) if source.to_string()=="mounted mutation outcome unknown"),
                    "late {result:?}"
                );
                assert!(path.try_exists()?, "lost visible file");
            },
        }
        assert_eq!(fs::read(&original)?, data);
        println!("PASS mounted direct {case} verified");
    }
    fs::remove_file(limit)?;
    Ok(())
}
