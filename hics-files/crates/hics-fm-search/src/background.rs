//! Idle maintenance is owned by the application, not the search popup.
use super::*;

fn paused() -> bool {
    let load = hics_fm_vfs::resolution::load_average();
    if let (Ok(load), Ok(cpus)) = (load, std::thread::available_parallelism())
        && load > cpus.get() as f64
    {
        return true;
    }
    on_battery()
}

/// Read UPower on a blocking worker, with no service activation.
pub fn on_battery() -> bool {
    use gio::glib::{Variant, variant::ToVariant};
    let Ok(bus) = gio::bus_get_sync(gio::BusType::System, None::<&gio::Cancellable>) else {
        return false;
    };
    let reply = bus.call_sync(
        Some("org.freedesktop.UPower"),
        "/org/freedesktop/UPower",
        "org.freedesktop.DBus.Properties",
        "Get",
        Some(&("org.freedesktop.UPower", "OnBattery").to_variant()),
        None,
        gio::DBusCallFlags::NO_AUTO_START,
        200,
        None::<&gio::Cancellable>,
    );
    reply.ok().and_then(|v| v.get::<(Variant,)>()).and_then(|(v,)| v.get::<bool>()).unwrap_or(false)
}

fn wait_for(cancel: &impl Fn() -> bool, interval: Duration) {
    let until = Instant::now() + interval;
    while !cancel() && Instant::now() < until {
        std::thread::park_timeout(
            until.saturating_duration_since(Instant::now()).min(Duration::from_millis(40)),
        );
    }
}

/// # Errors: returns an error when the operation fails.
/// Maintain the last local catalog of each kind while idle. Both catalogs require a root
/// explicitly selected by a foreground search, including after a purge.
pub fn maintain(
    paths: &SearchPaths,
    cancel: impl Fn() -> bool,
    mut committed: impl FnMut(),
) -> Result<()> {
    lower_priority();
    let cache = private_cache(paths)?;
    let mut disabled = false;
    while !cancel() {
        let Ok((enabled, respect)) = settings(paths) else {
            wait_for(&cancel, Duration::from_secs(2));
            continue;
        };
        if !enabled {
            if !disabled {
                match clear_index_until(paths, &cancel) {
                    Ok(()) => {
                        disabled = true;
                        committed();
                    },
                    Err(SearchError::Cancelled) => return Ok(()),
                    Err(_) => {},
                }
            }
            wait_for(&cancel, Duration::from_secs(2));
            continue;
        }
        disabled = false;
        if paused() {
            wait_for(&cancel, Duration::from_secs(5));
            continue;
        }
        let next = std::cell::Cell::new(Instant::now() + Duration::from_secs(2));
        let stopped = std::cell::Cell::new(false);
        let interrupt = || {
            if cancel() || stopped.get() {
                return true;
            }
            if Instant::now() >= next.get() {
                next.set(Instant::now() + Duration::from_secs(2));
                stopped.set(settings(paths).ok() != Some((true, respect)) || paused());
            }
            stopped.get()
        };
        let mut watchers = Vec::new();
        let mut retry = false;
        for full in [false, true] {
            if interrupt() {
                break;
            }
            let root = match durable::previous_root(&cache, full) {
                Ok(p) => p,
                Err(_) => continue,
            };
            if exclusions().iter().any(|p| root.starts_with(p))
                || !indexing_allowed(&root).unwrap_or(false)
            {
                continue;
            }
            let result = durable::obtain(&root, &cache, respect, full, true, &interrupt);
            match result {
                Ok(snapshot) if !snapshot.scan.incomplete() => {
                    drop(snapshot);
                    if let Ok(w) = durable::Changes::attach(&cache, full, &interrupt) {
                        watchers.push(w);
                    } else {
                        retry = true;
                    }
                },
                _ => retry = true,
            }
        }
        if interrupt() {
            continue;
        }
        if !watchers.is_empty() {
            committed();
        }
        if retry || watchers.is_empty() {
            wait_for(&cancel, Duration::from_secs(2));
            continue;
        }
        // Watch notifications unpark this worker. Reconcile policy on the slower deadline.
        let mut policy_check = Instant::now() + Duration::from_secs(2);

        loop {
            if cancel() {
                return Ok(());
            }
            if watchers.iter().any(|w| w.pending()) {
                wait_for(&cancel, Duration::from_millis(120));
                break;
            }
            if interrupt() {
                break;
            }
            if Instant::now() >= policy_check {
                if watchers.iter().any(durable::Changes::policy_changed) {
                    break;
                }
                policy_check = Instant::now() + Duration::from_secs(2);
            }
            std::thread::park_timeout(policy_check.saturating_duration_since(Instant::now()));
        }
    }
    Ok(())
}
