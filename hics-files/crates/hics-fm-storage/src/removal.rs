//! Revalidate the whole user-visible drive before each non-forced operation.
use super::{
    BLOCK, DRIVE, FS, Objects, Props, Result, SERVICE, StorageError, managed_objects, map_error,
    volume_rows, with_shares,
};
use gio::{Cancellable, glib::Variant, prelude::*};
use serde_json::{Value, json};

pub(super) fn attach(objects: &Objects, rows: &mut [Value]) {
    for (path, interfaces) in objects {
        let Some(drive) = interfaces.get(DRIVE) else { continue };
        if drive.get("Ejectable").and_then(Variant::get::<bool>) != Some(true) {
            continue;
        }
        let key = path.as_str();
        let mut members = Vec::new();
        let eligible = objects.iter().all(|(id, entry)| {
            let Some(block) = entry.get(BLOCK) else { return true };
            if block.get("Drive").and_then(Variant::str) != Some(key) {
                return true;
            }
            if block.get("HintSystem").and_then(Variant::get::<bool>) != Some(false) {
                return false;
            }
            let Some(fs) = entry.get(FS) else {
                // A partition table is not itself a filesystem. Don't silently
                // include swap, RAID or unlocked crypto containers in a plan.
                return block.get("IdUsage").and_then(Variant::str).is_some_and(str::is_empty);
            };
            let Some(row) = rows.iter().find(|r| r["id"] == id.as_str()) else { return false };
            if fs
                .get("MountPoints")
                .and_then(Variant::get::<Vec<Vec<u8>>>)
                .is_none_or(|paths| paths.len() > 1)
                || row["uri"] == "file:///"
            {
                return false;
            }
            members.push(json!({"id":row["id"], "device":row["device"], "uuid":row["uuid"],
                "label":row["label"], "uri":row["uri"]}));
            members.len() <= 64
        });
        if !eligible || members.is_empty() {
            continue;
        }
        let plan = json!({"drive":key, "members":members,
            "driveId":drive.get("Id").and_then(Variant::str)});
        for row in rows.iter_mut().filter(|row| members.iter().any(|m| m["id"] == row["id"])) {
            row["safeRemoval"] = plan.clone();
        }
    }
}

fn sequence(
    mut plan: Value,
    mut snapshot: impl FnMut() -> Result<Vec<Value>>,
    mut invoke: impl FnMut(&str, &str, &str) -> Result<()>,
) -> Result<()> {
    let count = plan["members"].as_array().ok_or(StorageError::Invalid)?.len();
    for index in 0..=count {
        if index < count && plan["members"][index]["uri"] == "" {
            continue;
        }
        let rows = snapshot()?;
        let current =
            rows.iter().find(|r| r["safeRemoval"] == plan).ok_or(StorageError::Changed)?;
        if index == count {
            let path = current["drive"].as_str().ok_or(StorageError::Changed)?;
            if plan["drive"] != path {
                return Err(StorageError::Changed);
            }
            return invoke(path, DRIVE, "Eject");
        }
        let member = &mut plan["members"][index];
        invoke(member["id"].as_str().ok_or(StorageError::Changed)?, FS, "Unmount")?;
        member["uri"] = json!("");
    }
    Err(StorageError::Unconfirmed)
}

pub(super) fn execute(
    bus: &gio::DBusConnection,
    row: &Value,
    request: &Value,
    cancel: &Cancellable,
) -> Result<Value> {
    let plan = row.get("safeRemoval").ok_or(StorageError::Changed)?;
    if request.get("safeRemoval") != Some(plan) {
        return Err(StorageError::Changed);
    }
    let drive = plan["drive"].as_str().ok_or(StorageError::Changed)?;
    let owner = bus
        .call_sync(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "GetNameOwner",
            Some(&(SERVICE,).to_variant()),
            None,
            gio::DBusCallFlags::NO_AUTO_START,
            3000,
            Some(cancel),
        )
        .map_err(map_error)?
        .get::<(String,)>()
        .ok_or(StorageError::Changed)?
        .0;
    let mut attempted = None;
    let result = sequence(
        plan.clone(),
        || volume_rows(&managed_objects(bus, &owner, cancel)?),
        |path, interface, method| {
            if cancel.is_cancelled() {
                return Err(StorageError::Cancelled);
            }
            attempted = (method == "Unmount").then(|| path.to_owned());
            bus.call_sync(
                Some(&owner),
                path,
                interface,
                method,
                Some(&(Props::new(),).to_variant()),
                Some(gio::glib::VariantTy::UNIT),
                gio::DBusCallFlags::ALLOW_INTERACTIVE_AUTHORIZATION,
                25000,
                Some(cancel),
            )
            .map_err(map_error)?;
            Ok(())
        },
    );
    let after = managed_objects(bus, &owner, cancel).map_err(|_| StorageError::Unconfirmed)?;
    let mut response = with_shares(volume_rows(&after)?, cancel);
    if let Err(error) = result {
        if matches!(error, StorageError::Busy)
            && let Some(path) = attempted
            && let Some(member) = plan["members"]
                .as_array()
                .and_then(|members| members.iter().find(|m| m["id"] == path))
            && response["rows"].as_array().is_some_and(|rows| {
                rows.iter().any(|r| {
                    r["safeRemoval"]["drive"] == drive
                        && r["safeRemoval"]["driveId"] == plan["driveId"]
                        && ["id", "uuid", "device", "uri"].iter().all(|key| r[*key] == member[*key])
                })
            })
        {
            response["holderTarget"] = member.clone();
        }
        response["failure"] = json!(error.code());
    } else if after.iter().any(|(id, object)| {
        id.as_str() == drive
            || object.get(BLOCK).and_then(|block| block.get("Drive")).and_then(Variant::str)
                == Some(drive)
    }) {
        response["failure"] = json!(StorageError::Unconfirmed.code());
    }
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    fn plan(count: usize) -> Value {
        let members:Vec<_>=(0..count).map(|i|json!({"id":format!("/p{i}"),"uri":format!("file:///mnt/{i}"),"uuid":format!("uuid{i}")})).collect();
        json!({"drive":"/disk","members":members})
    }

    fn snapshot(plan: &Value) -> Vec<Value> {
        let ready = plan["members"]
            .as_array()
            .is_some_and(|members| members.iter().all(|member| member["uri"] == ""));
        vec![json!({"safeRemoval":plan,"drive":ready.then_some("/disk")})]
    }

    #[test]
    fn one_and_two_partitions_are_rechecked_before_eject() -> Result<()> {
        for count in [1, 2] {
            let current = RefCell::new(plan(count));
            let mut calls = Vec::new();
            sequence(
                plan(count),
                || Ok(snapshot(&current.borrow())),
                |path, _, method| {
                    if calls.len() < count {
                        assert_eq!(path, format!("/p{}", calls.len()));
                        assert_eq!(method, "Unmount");
                        current.borrow_mut()["members"][calls.len()]["uri"] = json!("");
                    } else {
                        assert_eq!((path, method), ("/disk", "Eject"));
                    }
                    calls.push(method.to_owned());
                    Ok(())
                },
            )?;
            assert_eq!(calls.len(), count + 1);
        }
        Ok(())
    }

    #[test]
    fn failed_unmount_never_continues() {
        for err in [
            StorageError::Busy,
            StorageError::Denied,
            StorageError::Cancelled,
            StorageError::Unconfirmed,
        ] {
            let mut calls = 0;
            let result = sequence(
                plan(2),
                || Ok(snapshot(&plan(2))),
                |_, _, method| {
                    calls += 1;
                    assert_eq!(method, "Unmount");
                    Err(err)
                },
            );
            assert_eq!(result, Err(err));
            assert_eq!(calls, 1);
        }
    }

    #[test]
    fn stale_reply_removed_or_replaced_drive_stops_at_boundary() {
        for case in 0..4 {
            let mut current = plan(2);
            let mut reads = 0;
            let mut calls = 0;
            let result = sequence(
                plan(2),
                || {
                    reads += 1;
                    if reads == 2 {
                        match case {
                            0 => return Ok(Vec::new()),
                            1 => current["members"][1]["uuid"] = json!("changed"),
                            2 => current = plan(3),
                            _ => (), // Unmount replied but mount is still present.
                        }
                    }
                    Ok(snapshot(&current))
                },
                |_, _, method| {
                    calls += 1;
                    assert_eq!(method, "Unmount");
                    Ok(())
                },
            );
            assert_eq!(result, Err(StorageError::Changed));
            assert_eq!(calls, 1);
        }
    }
}
