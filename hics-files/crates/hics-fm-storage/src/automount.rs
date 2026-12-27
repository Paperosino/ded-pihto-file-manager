//! REQ-INT-043. Only the opted-in, newly arrived filesystem is eligible.
use super::{
    BLOCK, DRIVE, FS, Objects, Props, Result, SERVICE, StorageError, device_type, managed_objects,
    map_error,
};
use gio::{Cancellable, DBusCallFlags, glib::variant::ObjectPath, prelude::*};

/// Identity supplied by the bus signal, never by a user-entered URI.
#[derive(Debug)]
pub struct Arrival {
    /// Unique sender of the ObjectManager signal.
    pub sender: String,
    /// Object path from InterfacesAdded.
    pub path: String,
    /// Kernel device number, if Block arrived with Filesystem.
    pub device: Option<u64>,
    /// Filesystem UUID provided in that signal, when available.
    pub uuid: Option<String>,
}

fn eligible(objects: &Objects, event: &Arrival) -> Option<()> {
    let path = ObjectPath::try_from(event.path.as_str()).ok()?;
    let interfaces = objects.get(&path)?;
    let block = interfaces.get(BLOCK)?;
    let drive = block.get("Drive")?.get::<ObjectPath>()?;
    let drive = objects.get(&drive)?.get(DRIVE)?;
    let mounted = interfaces.get(FS)?.get("MountPoints")?.get::<Vec<Vec<u8>>>()?;
    let device = block.get("DeviceNumber")?.get::<u64>()?;
    let uuid = block.get("IdUUID")?.str()?;
    let fs = block.get("IdType")?.str()?;
    (mounted.is_empty()
        && !fs.is_empty()
        && device_type(fs)
        && block.get("IdUsage")?.str()? == "filesystem"
        && block.get("HintAuto")?.get::<bool>()?
        && !block.get("HintSystem")?.get::<bool>()?
        && !block.get("HintIgnore")?.get::<bool>()?
        && drive.get("Removable")?.get::<bool>()?
        && drive.get("MediaAvailable")?.get::<bool>()?
        && event.device.is_none_or(|id| id == device)
        && event.uuid.as_deref().is_none_or(|id| id == uuid))
    .then_some(())
}

/// Worker-only UDisks request. Never activates the service, prompts, opens
/// the mounted directory or retries an intentional unmount.
/// # Errors
/// Returns a device or authorization error on a failed D-Bus request.
pub fn mount(event: &Arrival, cancel: &Cancellable) -> Result<()> {
    if !event.path.starts_with("/org/freedesktop/UDisks2/block_devices/")
        || !gio::dbus_is_unique_name(&event.sender)
    {
        return Err(StorageError::Invalid);
    }
    let bus = gio::bus_get_sync(gio::BusType::System, Some(cancel))
        .map_err(|_| StorageError::Unavailable)?;
    let reply = bus
        .call_sync(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "GetNameOwner",
            Some(&(SERVICE,).to_variant()),
            None,
            DBusCallFlags::NO_AUTO_START,
            3000,
            Some(cancel),
        )
        .map_err(map_error)?;
    let (owner,) = reply.get::<(String,)>().ok_or(StorageError::Device)?;
    if owner != event.sender {
        return Err(StorageError::Changed);
    }
    let objects = managed_objects(&bus, &owner, cancel)?;
    if eligible(&objects, event).is_none() {
        return Ok(());
    }
    let options = Props::from([("auth.no_user_interaction".into(), true.to_variant())]);
    let response = bus.call_sync(
        Some(&owner),
        &event.path,
        FS,
        "Mount",
        Some(&(options,).to_variant()),
        None,
        DBusCallFlags::NO_AUTO_START,
        25000,
        Some(cancel),
    );
    match response {
        Ok(value) if value.get::<(String,)>().is_some_and(|(path,)| path.starts_with('/')) => {
            Ok(())
        },
        Ok(_) => Err(StorageError::Unconfirmed),
        Err(e)
            if gio::DBusError::remote_error(&e).as_deref()
                == Some("org.freedesktop.UDisks2.Error.AlreadyMounted") =>
        {
            Ok(())
        },
        Err(e) => Err(map_error(e)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn removable_media_only() -> std::result::Result<(), Box<dyn std::error::Error>> {
        let path = ObjectPath::try_from("/org/freedesktop/UDisks2/block_devices/test")?;
        let drive = ObjectPath::try_from("/org/freedesktop/UDisks2/drives/test")?;
        let block = Props::from([
            ("DeviceNumber".into(), 42u64.to_variant()),
            ("Drive".into(), drive.to_variant()),
            ("IdUUID".into(), "fixture".to_variant()),
            ("IdUsage".into(), "filesystem".to_variant()),
            ("IdType".into(), "vfat".to_variant()),
            ("HintSystem".into(), false.to_variant()),
            ("HintIgnore".into(), false.to_variant()),
            ("HintAuto".into(), true.to_variant()),
        ]);
        let fs = Props::from([("MountPoints".into(), Vec::<Vec<u8>>::new().to_variant())]);
        let properties = Props::from([
            ("Removable".into(), true.to_variant()),
            ("MediaAvailable".into(), true.to_variant()),
        ]);
        let objects = Objects::from([
            (drive.clone(), BTreeMap::from([(DRIVE.into(), properties)])),
            (path.clone(), BTreeMap::from([(BLOCK.into(), block), (FS.into(), fs)])),
        ]);
        let event = Arrival {
            sender: ":1.5".into(),
            path: path.as_str().into(),
            device: Some(42),
            uuid: Some("fixture".into()),
        };
        assert!(eligible(&objects, &event).is_some(), "unmounted removable drive skipped");
        for (id, interface, key, value) in [
            (&drive, DRIVE, "Removable", false.to_variant()),
            (&drive, DRIVE, "MediaAvailable", false.to_variant()),
            (&path, BLOCK, "HintAuto", false.to_variant()),
            (&path, BLOCK, "HintSystem", true.to_variant()),
            (&path, BLOCK, "HintIgnore", true.to_variant()),
            (&path, BLOCK, "DeviceNumber", 77u64.to_variant()),
            (&path, BLOCK, "IdUUID", "swapped".to_variant()),
            (&path, BLOCK, "IdUsage", "crypto".to_variant()),
            (&path, FS, "MountPoints", vec![b"/mounted\0".to_vec()].to_variant()),
        ] {
            let mut changed = objects.clone();
            let props =
                changed.get_mut(id).and_then(|v| v.get_mut(interface)).ok_or("bad fixture")?;
            props.insert(key.into(), value);
            assert!(eligible(&changed, &event).is_none(), "accepted invalid {key}");
            changed
                .get_mut(id)
                .and_then(|v| v.get_mut(interface))
                .ok_or("bad fixture")?
                .remove(key);
            assert!(eligible(&changed, &event).is_none(), "accepted missing {key}");
        }
        Ok(())
    }
}
