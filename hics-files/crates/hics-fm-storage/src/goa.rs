//! GOA owns OAuth and all secrets. The only credential-related reply this
//! module accepts is EnsureCredentials' remaining lifetime in seconds.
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
type Schedule = tokio::sync::Mutex<Option<Instant>>;
static ACTIVE: LazyLock<Mutex<BTreeMap<String, Weak<Schedule>>>> = LazyLock::new(Mutex::default);
static SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(4);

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

fn resolve(folder: &Path, stop: &Cancellable) -> Option<String> {
    let bus = gio::bus_get_sync(gio::BusType::Session, Some(stop)).ok()?;
    let objects = bus
        .call_sync(
            Some(SERVICE_NAME),
            "/org/gnome/OnlineAccounts",
            "org.freedesktop.DBus.ObjectManager",
            "GetManagedObjects",
            None,
            None,
            gio::DBusCallFlags::NO_AUTO_START,
            3000,
            Some(stop),
        )
        .ok()?;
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

fn ensure(id: &str, stop: &Cancellable) -> Option<i32> {
    let bus = gio::bus_get_sync(gio::BusType::Session, Some(stop)).ok()?;
    let reply = bus
        .call_sync(
            Some(SERVICE_NAME),
            id,
            ACCOUNT,
            "EnsureCredentials",
            None,
            None,
            gio::DBusCallFlags::NO_AUTO_START,
            5000,
            Some(stop),
        )
        .ok()?;
    let (remaining,) = reply.get::<(i32,)>()?;
    Some(remaining)
}

async fn call<T: Send + 'static>(
    token: &CancellationToken,
    run: impl FnOnce(&Cancellable) -> Option<T> + Send + 'static,
) -> Option<T> {
    let cancel = Cancellable::new();
    let work = cancel.clone();
    tokio::select! {
        biased;
        _=token.cancelled()=>{cancel.cancel();None}
        result=async move{
            let permit=SLOTS.acquire().await.ok()?;
            tokio::task::spawn_blocking(move||{
                let _slot=permit;
                run(&work)
            }).await.ok().flatten()
        }=>result
    }
}

/// One timer per active account, shared by tabs and tied to folder lifetime.
pub async fn watch(folder: impl AsRef<std::path::Path>, token: CancellationToken) {
    let folder = folder.as_ref().to_path_buf();
    if !cloud_mount(folder.as_os_str().as_bytes()) {
        return;
    }
    let Some(id) = call(&token, move |stop| resolve(&folder, stop)).await else {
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
            let result = call(&token, move |stop| ensure(&account, stop)).await;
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
