//! GOA owns OAuth and all secrets. The only credential-related reply this
//! module accepts is EnsureCredentials' remaining lifetime in seconds.
mod transport;
use super::*;
use std::{
    sync::{Arc, LazyLock, Mutex, Weak},
    time::Duration,
};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

const SERVICE_NAME: &str = "org.gnome.OnlineAccounts";
const FILES: &str = "org.gnome.OnlineAccounts.Files";
const ACCOUNT: &str = "org.gnome.OnlineAccounts.Account";
static ACTIVE: LazyLock<Mutex<BTreeMap<String, Weak<Schedule>>>> = LazyLock::new(Mutex::default);
type Schedule = tokio::sync::Mutex<Option<Instant>>;

fn schedule(id: &str) -> Option<Arc<Schedule>> {
    let mut entries = ACTIVE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    entries.retain(|_, weak| weak.strong_count() > 0);
    if let Some(clock) = entries.get(id).and_then(Weak::upgrade) {
        return Some(clock);
    }
    if entries.len() >= 32 {
        return None;
    }
    let clock = Arc::new(Schedule::new(Some(Instant::now())));
    entries.insert(id.to_owned(), Arc::downgrade(&clock));
    Some(clock)
}

fn next_check(start: Instant, seconds: i32) -> Option<Instant> {
    // Unknown lifetime or a provider returning the same short-lived grant:
    // do not spin, and never retry a rejected authorization automatically.
    if seconds <= 60 {
        return None;
    }
    start.checked_add(Duration::from_secs(u64::try_from(seconds - 60).ok()?))
}

fn matching_account(
    objects: &Objects,
    folder: &Path,
    resolve: impl Fn(&str) -> Option<std::path::PathBuf>,
) -> Option<String> {
    let mut hits = objects.iter().filter_map(|(id, interfaces)| {
        let account = interfaces.get(ACCOUNT)?;
        if account.get("AttentionNeeded").and_then(Variant::get::<bool>) == Some(true) {
            return None;
        }
        let uri = interfaces.get(FILES)?.get("Uri")?.str()?;
        let root = resolve(uri)?;
        if !folder.starts_with(&root) || !root.is_absolute() {
            return None;
        }
        Some(id.as_str().to_owned())
    });
    let only = hits.next()?;
    hits.next().is_none().then_some(only)
}

async fn accounts() -> Option<Variant> {
    gio::bus_get_future(gio::BusType::Session)
        .await
        .ok()?
        .call_future(
            Some(SERVICE_NAME),
            "/org/gnome/OnlineAccounts",
            "org.freedesktop.DBus.ObjectManager",
            "GetManagedObjects",
            None,
            None,
            gio::DBusCallFlags::NO_AUTO_START,
            3000,
        )
        .await
        .ok()
}

fn resolve(folder: &Path, objects: Variant) -> Option<String> {
    let (objects,) = objects.get::<(Objects,)>()?;
    matching_account(&objects, folder, |s| {
        if !matches!(
            s.split_once("://")?.0,
            "google-drive" | "onedrive" | "owncloud" | "nextcloud" | "dav" | "davs"
        ) {
            return None;
        }
        let path = gio::File::for_uri(s).path()?;
        cloud_mount(path.as_os_str().as_bytes()).then_some(path)
    })
}

async fn ensure(id: &str) -> Option<Variant> {
    gio::bus_get_future(gio::BusType::Session)
        .await
        .ok()?
        .call_future(
            Some(SERVICE_NAME),
            id,
            ACCOUNT,
            "EnsureCredentials",
            None,
            None,
            gio::DBusCallFlags::NO_AUTO_START,
            5000,
        )
        .await
        .ok()
}

/// Read metadata only on explicit properties requests. GVfs has no mandatory
/// per-item sync attribute. Recognise explicit state emblems only, never infer
/// availability from size, access rights, timestamps or a successful stat.
pub async fn sync_info(path: &[u8], token: &CancellationToken) -> (String, bool) {
    if !cloud_mount(path) {
        return (String::new(), false);
    }
    let file = std::path::PathBuf::from(std::ffi::OsStr::from_bytes(path));
    transport::call(
        token,
        Duration::from_secs(3),
        move || async move {
            let info = gio::File::for_path(file)
                .query_info_future(
                    "metadata::emblems,access::can-read",
                    gio::FileQueryInfoFlags::NOFOLLOW_SYMLINKS,
                    glib::Priority::DEFAULT,
                )
                .await
                .ok()?;
            let state = sync_state(&info);
            let readable =
                info.has_attribute("access::can-read") && info.boolean("access::can-read");
            Some((state, readable).to_variant())
        },
        |reply| reply.get::<(String, bool)>(),
    )
    .await
    .unwrap_or_else(|| ("unknown".into(), false))
}

fn sync_state(info: &gio::FileInfo) -> &'static str {
    if info.attribute_type("metadata::emblems") != gio::FileAttributeType::Stringv {
        return "unknown";
    }
    let badges = info.attribute_stringv("metadata::emblems");
    let mut state = "unknown";
    for badge in &badges {
        let next = match badge.as_str() {
            "cloud-only" | "online-only" => "cloud",
            "available-offline" | "locally-available" => "local",
            "sync-conflict" | "emblem-sync-conflict" => "conflict",
            "sync-error" | "emblem-sync-error" => "error",
            _ => continue,
        };
        if state != "unknown" && state != next {
            return "unknown";
        }
        state = next;
    }
    state
}

/// One timer per active account, shared by tabs and tied to folder lifetime.
pub async fn watch(folder: impl AsRef<std::path::Path>, token: CancellationToken) {
    let folder = folder.as_ref().to_path_buf();
    if !cloud_mount(folder.as_os_str().as_bytes()) {
        return;
    }
    let Some(id) = transport::call(&token, Duration::from_secs(3), accounts, move |reply| {
        resolve(&folder, reply)
    })
    .await
    else {
        return;
    };
    watch_account(&id, token).await;
}
async fn watch_account(id: &str, token: CancellationToken) {
    let Some(clock) = schedule(id) else {
        return;
    };
    loop {
        let mut state = tokio::select! {
            _=token.cancelled()=>return,
            lock=clock.lock()=>lock,
        };
        let Some(at) = *state else {
            return;
        };
        let now = Instant::now();
        if now >= at {
            let account = id.to_owned();
            let result = transport::call(
                &token,
                Duration::from_secs(5),
                move || async move { ensure(&account).await },
                |reply| reply.get::<(i32,)>().map(|(seconds,)| seconds),
            )
            .await;
            if token.is_cancelled() {
                return;
            }
            *state = result
                .and_then(|seconds| next_check(now, seconds))
                .filter(|when| *when > Instant::now());
            continue;
        }
        drop(state);
        tokio::select! {
            _=token.cancelled()=>return,
            _=tokio::time::sleep_until(at)=>{}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cloud_emblems_need_explicit_consistent_evidence() {
        let info = gio::FileInfo::new();
        assert_eq!(sync_state(&info), "unknown", "missing status is not success");
        for (badge, expected) in [
            ("cloud-only", "cloud"),
            ("available-offline", "local"),
            ("sync-conflict", "conflict"),
            ("sync-error", "error"),
            ("emblem-default", "unknown"),
        ] {
            info.set_attribute_stringv("metadata::emblems", [badge]);
            assert_eq!(sync_state(&info), expected, "wrong status for {badge}");
        }
        info.set_attribute_stringv("metadata::emblems", ["cloud-only", "available-offline"]);
        assert_eq!(
            sync_state(&info),
            "unknown",
            "contradictory status must not imply availability"
        );
    }

    #[test]
    fn one_minute_lead_without_retry_loop() {
        let now = Instant::now();
        for seconds in [i32::MIN, -1, 0, 1, 60] {
            assert_eq!(next_check(now, seconds), None);
        }
        assert_eq!(next_check(now, 61), Some(now + Duration::from_secs(1)));
        assert_eq!(next_check(now, 3600), Some(now + Duration::from_secs(3540)));
    }

    #[test]
    fn only_one_matching_provider_and_timer() -> Result<()> {
        let path = ObjectPath::try_from("/org/gnome/OnlineAccounts/Accounts/a")
            .map_err(|_| crate::StorageError::Invalid)?;
        let view = BTreeMap::from([
            (ACCOUNT.into(), Props::new()),
            (FILES.into(), BTreeMap::from([("Uri".into(), "test://example".to_variant())])),
        ]);
        let mut objects = Objects::from([(path.clone(), view.clone())]);
        let lookup =
            |s: &str| (s == "test://example").then(|| std::path::PathBuf::from("/cloud/a"));
        let folder = Path::new("/cloud/a/sub");
        assert_eq!(matching_account(&objects, folder, lookup).as_deref(), Some(path.as_str()));
        assert!(
            matching_account(&objects, Path::new("/cloud/ab"), lookup).is_none(),
            "GOA account matching crossed a component boundary at /cloud/ab"
        );
        objects.insert(
            ObjectPath::try_from("/org/gnome/OnlineAccounts/Accounts/b")
                .map_err(|_| crate::StorageError::Invalid)?,
            view,
        );
        assert!(
            matching_account(&objects, folder, lookup).is_none(),
            "ambiguous GOA accounts produced a match at {folder:?}"
        );
        let one = schedule(path.as_str()).ok_or(crate::StorageError::Clock)?;
        let two = schedule(path.as_str()).ok_or(crate::StorageError::Clock)?;
        assert!(
            Arc::ptr_eq(&one, &two),
            "second request rebuilt the GOA snapshot instead of sharing the cached allocation"
        );
        Ok(())
    }
}

#[cfg(all(test, feature = "network-acceptance"))]
#[path = "../../../tests/network/goa.rs"]
mod private_bus;
