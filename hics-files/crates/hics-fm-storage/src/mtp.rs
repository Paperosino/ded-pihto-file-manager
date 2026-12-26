//! Only connect to a currently enumerated USB device. GVfs owns the MTP session.
use super::*;
use tokio::sync::Semaphore;

pub(crate) static SESSION: Semaphore = Semaphore::const_new(1);

fn device(bus: u16, number: u16, generation: u64, model: &str) -> Option<Value> {
    if !(1..=999).contains(&bus) || !(1..=127).contains(&number) || generation == 0 {
        return None;
    }
    let uri = format!("mtp://[usb:{bus:03},{number:03}]/");
    let name: String = model.chars().filter(|c| !c.is_control()).take(80).collect();
    Some(
        json!({"network":true,"mtp":true,"uri":uri,"id":generation.to_string(),"label":format!("MTP · {}",name.replace('_'," "))}),
    )
}

pub(super) fn devices() -> Vec<Value> {
    let Ok(mut scan) = udev::Enumerator::new() else {
        return Vec::new();
    };
    if scan.match_subsystem("usb").is_err() || scan.match_property("ID_MTP_DEVICE", "1").is_err() {
        return Vec::new();
    }
    let Ok(devices) = scan.scan_devices() else {
        return Vec::new();
    };
    devices
        .filter_map(|d| {
            let attr = |name: &str| d.attribute_value(name)?.to_str()?.parse::<u16>().ok();
            let generation = d.property_value("USEC_INITIALIZED")?.to_str()?.parse().ok()?;
            let name = d.property_value("ID_MODEL").and_then(|v| v.to_str()).unwrap_or("USB");
            device(attr("busnum")?, attr("devnum")?, generation, name)
        })
        .collect()
}

/// # Errors: returns an error when the operation fails.
#[must_use = "handle the opened resource or propagate the failure"]
pub(super) fn open(row: &Value, cancel: &Cancellable) -> Result<Value> {
    let _guard = SESSION.try_acquire().map_err(|_| crate::StorageError::Busy)?;
    if !devices().contains(row) {
        return Err(crate::StorageError::MtpUnavailable);
    }
    let result = mount_gvfs(
        row.get("uri").and_then(Value::as_str).ok_or(crate::StorageError::Invalid)?,
        "mtp",
        cancel,
    );
    if !devices().contains(row) {
        return Err(crate::StorageError::MtpUnavailable);
    }
    match result {
        Err(crate::StorageError::Unsupported) => Err(crate::StorageError::MtpProvider),
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn device_generation_and_exclusive_admission() -> Result<()> {
        let row = device(2, 7, 1, "Phone").ok_or(crate::StorageError::Missing)?;
        assert_eq!(row["uri"], "mtp://[usb:002,007]/");
        assert_ne!(device(2, 7, 2, "Phone"), Some(row.clone()));
        assert!(
            device(1, 128, 1, "bad").is_none(),
            "invalid USB device address (1, 128, 1) was accepted"
        );
        let guard = SESSION.try_acquire().map_err(|_| crate::StorageError::Busy)?;
        assert_eq!(open(&row, &Cancellable::new()), Err(crate::StorageError::Busy));
        drop(guard);
        assert_eq!(
            open(&Value::Null, &Cancellable::new()),
            Err(crate::StorageError::MtpUnavailable)
        );
        assert_eq!(
            execute("unmount", &row.to_string(), &Cancellable::new()),
            Err(crate::StorageError::Invalid)
        );
        Ok(())
    }
}
