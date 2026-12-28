//! A real security.capability xattr must be parsed and tied to the inspected inode.
//!
//! The expected set comes from the independent `getcap` utility, not from the Rust
//! decoder or the properties JSON that renders the same value.
use hics_fm_backend_local::CapabilityInspection;
use hics_fm_backend_local::linux::observed_identity;
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_vfs::OpContext;
use std::fs::File;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::process::Command;
type TestResult = Result<(), Box<dyn std::error::Error>>;

enum CapabilityRead {
    Missing,
    Unsupported,
    Present,
}
struct Getcap {
    permitted: Vec<&'static str>,
    inheritable: Vec<&'static str>,
    effective: bool,
}

#[tokio::test]
async fn real_file_capability_matches_getcap_and_the_pinned_inode() -> TestResult {
    let candidates = ["/usr/bin/newuidmap", "/usr/bin/newgidmap"];
    let mut selected = None;
    let mut unsupported = 0;
    for candidate in candidates {
        let path = Path::new(candidate);
        let metadata = match std::fs::symlink_metadata(path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error.into()),
        };
        if !metadata.is_file() {
            continue;
        }
        match read_capability(path)? {
            CapabilityRead::Missing => continue,
            CapabilityRead::Unsupported => {
                unsupported += 1;
                continue;
            },
            CapabilityRead::Present => selected = Some(path),
        }
        if selected.is_some() {
            break;
        }
    }
    let Some(path) = selected else {
        hics_fm_core::test_support::skipped(
            "real_file_capability_matches_getcap_and_the_pinned_inode",
            if unsupported > 0 {
                "the host filesystem does not expose security.capability"
            } else {
                "no file with a capability xattr is available"
            },
        );
        return Ok(());
    };
    let expected = getcap_expected(path)?;
    let file = File::open(path)?;
    let identity = observed_identity(&file).ok_or("file identity unavailable")?;
    let uri = Uri::from_absolute_bytes(path.as_os_str().as_bytes())?;
    let inspection =
        hics_fm_backend_local::inspect_file(uri, identity, OpContext::new(DirGeneration(1)))
            .await?;
    let CapabilityInspection::Present(capabilities) = inspection.capabilities else {
        return Err(format!(
            "capability xattr was not present in inspection: {:?}",
            inspection.capabilities
        )
        .into());
    };
    let mut actual_permitted = capabilities.permitted.clone();
    let mut actual_inheritable = capabilities.inheritable.clone();
    let mut expected_permitted = expected.permitted;
    let mut expected_inheritable = expected.inheritable;
    actual_permitted.sort_unstable();
    actual_inheritable.sort_unstable();
    expected_permitted.sort_unstable();
    expected_inheritable.sort_unstable();
    assert_eq!(actual_permitted, expected_permitted, "permitted set from {path:?}");
    assert_eq!(actual_inheritable, expected_inheritable, "inheritable set from {path:?}");
    assert_eq!(capabilities.effective, expected.effective, "effective flag from {path:?}");
    assert_eq!(capabilities.root_id, None, "getcap did not report a user-namespace root");
    let after =
        observed_identity(&File::open(path)?).ok_or("identity after inspection unavailable")?;
    assert_eq!(after, identity, "fixture identity changed during inspection of {path:?}");
    Ok(())
}
fn read_capability(path: &Path) -> Result<CapabilityRead, Box<dyn std::error::Error>> {
    let file = File::open(path)?;
    let mut buffer = [0_u8; 256];
    match rustix::fs::fgetxattr(&file, c"security.capability", &mut buffer) {
        Ok(0) => Err(format!("empty capability xattr on {path:?}").into()),
        Ok(_) => Ok(CapabilityRead::Present),
        Err(rustix::io::Errno::NODATA) => Ok(CapabilityRead::Missing),
        Err(rustix::io::Errno::NOTSUP) => Ok(CapabilityRead::Unsupported),
        Err(error) => Err(format!("cannot read capability xattr on {path:?}: {error}").into()),
    }
}
fn getcap_expected(path: &Path) -> Result<Getcap, Box<dyn std::error::Error>> {
    let output = Command::new("getcap").arg(path).output();
    let output = match output {
        Ok(output) => output,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Err("getcap utility is unavailable for independent capability oracle".into());
        },
        Err(error) => return Err(error.into()),
    };
    if !output.status.success() {
        return Err(format!(
            "getcap failed for {path:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }
    let text = String::from_utf8(output.stdout)?;
    let mut result = Getcap { permitted: Vec::new(), inheritable: Vec::new(), effective: false };
    for line in text.lines() {
        let Some(spec) = line.split_whitespace().find(|word| word.contains('=')) else { continue };
        let Some((names, flags)) = spec.split_once('=') else { continue };
        let permitted = flags.contains('p') || flags.contains('e');
        for name in names.split(',').filter(|name| !name.is_empty()) {
            let name = match name {
                "cap_setuid" => "cap_setuid",
                "cap_setgid" => "cap_setgid",
                other => return Err(format!("unexpected getcap name {other:?} on {path:?}").into()),
            };
            if permitted {
                result.permitted.push(name);
            }
            if flags.contains('i') {
                result.inheritable.push(name);
            }
        }
        result.effective |= flags.contains('e');
    }
    if result.permitted.is_empty() && result.inheritable.is_empty() {
        return Err(format!("getcap reported no capabilities for {path:?}").into());
    }
    Ok(result)
}
