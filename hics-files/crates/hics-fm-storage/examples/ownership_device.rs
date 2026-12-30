//! Guest-only client. Never select a volume by label alone.
use hics_fm_storage::{Cancellable, StorageError, execute};
use std::{fs, os::unix::fs::MetadataExt};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    if rustix::process::geteuid().as_raw() != 2101
        || !fs::read_to_string("/proc/cmdline")?
            .split_whitespace()
            .any(|a| a == "hics_ownership_test=1")
        || !fs::read_to_string("/sys/class/dmi/id/sys_vendor")?.contains("QEMU")
        || fs::read_to_string("/sys/class/block/vdb/ro")?.trim() != "1"
    {
        return Err("outside read-only ownership guest".into());
    }
    let phase = fs::read_to_string("/run/device-phase")?;
    let token = Cancellable::new();
    let list = execute("list", "", &token)?;
    let device = fs::metadata("/dev/vdb")?.rdev().to_string();
    let row = list["rows"]
        .as_array()
        .and_then(|rows| {
            rows.iter().find(|row| {
                row["id"] == "/org/freedesktop/UDisks2/block_devices/vdb"
                    && row["device"] == device
                    && row["label"] == "HICS_TEST"
                    && row["uuid"] == "3870ef46-4242-4123-a222-000000000061"
                    && row["readOnly"].as_bool() == Some(true)
            })
        })
        .ok_or_else(|| format!("no matching read-only disk in {list}"))?;
    let uri = "file:///run/media/caller/HICS_TEST";
    let input = row.to_string();
    let phase = phase.trim();
    match phase {
        "deny" | "revoke" if row["uri"] == "" => match execute("mount", &input, &token) {
            Err(StorageError::Denied) => println!("CLIENT {phase} Denied"),
            other => return Err(format!("expected authorization denial, got {other:?}").into()),
        },
        "allow" if row["uri"] == "" => {
            let result = execute("mount", &input, &token)?;
            if result["open"] != uri
                || fs::read("/run/media/caller/HICS_TEST/proof")? != b"guest-only\n"
            {
                return Err(format!("wrong mount or payload {result}").into());
            }
            println!("CLIENT allow {uri}");
        },
        "unmount" if row["uri"] == uri => {
            let result = execute("unmount", &input, &token)?;
            if result.get("failure").is_some() {
                return Err(format!("unmount failed {result}").into());
            }
            println!("CLIENT unmount ok");
        },
        _ => return Err(format!("invalid phase {phase:?} or state {row}").into()),
    }
    Ok(())
}
