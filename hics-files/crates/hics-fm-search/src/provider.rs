//! Optional local URI provider. Never send queries without explicit opt-in.
use super::{Json, MAX_ROWS, Path, Result, Uri, fs, hit, json, presentation, visible, walk};
use std::{
    collections::{HashMap, HashSet},
    os::unix::ffi::OsStrExt,
    sync::mpsc,
    time::Duration,
};

fn request(query: String) -> Option<Vec<String>> {
    use gio::{BusType, DBusCallFlags, glib::variant::ToVariant};
    let conn = gio::bus_get_sync(BusType::Session, gio::Cancellable::NONE).ok()?;
    let terms = query.split_whitespace().collect::<Vec<_>>();
    let reply = conn
        .call_sync(
            Some("org.gnome.Nautilus"),
            "/org/gnome/Nautilus/SearchProvider",
            "org.gnome.Shell.SearchProvider2",
            "GetInitialResultSet",
            Some(&(terms,).to_variant()),
            None,
            DBusCallFlags::NO_AUTO_START,
            2000,
            gio::Cancellable::NONE,
        )
        .ok()?;
    reply.get::<(Vec<String>,)>().map(|v| v.0)
}

fn bounded(fetch: impl FnOnce() -> Option<Vec<String>> + Send + 'static) -> Option<Vec<String>> {
    let (tx, rx) = mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("search-provider".into())
        .spawn(move || {
            drop(tx.send(fetch()));
        })
        .ok()?;
    rx.recv_timeout(Duration::from_secs(2)).ok().flatten()
}

fn merge(
    root: &Path,
    report: &mut Json,
    ids: Option<Vec<String>>,
    cancel: &impl Fn() -> bool,
) -> Result<()> {
    let Some(ids) = ids else {
        report["providerIncomplete"] = json!(true);
        report["partial"] = json!(true);
        return Ok(());
    };
    let rows = report["rows"].as_array_mut().ok_or("missing rows")?;
    let seen: HashSet<_> = rows.iter().filter_map(|r| r["uri"].as_str()).collect();
    let mut wanted = HashMap::new();
    for (rank, id) in ids.iter().take(1000).enumerate() {
        if !id.starts_with("file://") || id.len() > 16384 || seen.contains(id.as_str()) {
            continue;
        }
        if let Ok(uri) = Uri::parse(id) {
            let path = Path::new(std::ffi::OsStr::from_bytes(uri.local_bytes()));
            if path != root && path.starts_with(root) {
                wanted.entry(path.to_owned()).or_insert(rank);
            }
        }
    }
    if wanted.is_empty() || rows.len() >= MAX_ROWS {
        return Ok(());
    }
    let folder = fs::File::open(root)?;
    let mut extra = Vec::new();
    // Intersect candidates with our own visibility and exclusion policy.
    let scan = walk(None, root, true, cancel, None, 32, |p, m, _| {
        if let Some(rank) = wanted.remove(p) {
            if visible(&folder, p.strip_prefix(root)?, &m.into()) {
                let mut row = hit(p, m)?;
                presentation::explain(&mut row, "", None)?;
                row["provider"] = json!("Nautilus");
                row["providerRank"] = json!(rank + 1);
                extra.push((rank, row));
            }
        }
        Ok(true)
    })?;
    extra.sort_by_key(|e| e.0);
    let room = MAX_ROWS - rows.len();
    let incomplete = scan.incomplete() || extra.len() > room || ids.len() > 1000;
    rows.extend(extra.into_iter().take(room).map(|e| e.1));
    if incomplete {
        report["providerIncomplete"] = json!(true);
        report["partial"] = json!(true);
    }
    Ok(())
}

pub(super) fn supplement(root: &Path, text: &str, report: &mut Json, cancel: &impl Fn() -> bool) {
    if std::env::var("HICS_FM_SEARCH_PROVIDER").as_deref() != Ok("nautilus")
        || report["excluded"] == true
    {
        return;
    }
    let query = text.to_owned();
    if merge(root, report, bounded(move || request(query)), cancel).is_err() {
        report["providerIncomplete"] = json!(true);
        report["partial"] = json!(true);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn provider_order_and_failure() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut ids = Vec::new();
        for n in ["z", "b", "a"] {
            let p = dir.path().join(n);
            fs::write(&p, b"x")?;
            ids.push(Uri::from_absolute_bytes(p.as_os_str().as_bytes())?.to_string());
        }
        let mut r = json!({"rows":[{"uri":ids[0]}]});
        merge(dir.path(), &mut r, None, &|| false)?;
        assert_eq!(r["providerIncomplete"], true);
        assert_eq!(r["rows"][0]["uri"], ids[0]);
        merge(dir.path(), &mut r, Some(ids.clone()), &|| false)?;
        assert_eq!(r["rows"].as_array().map(Vec::len), Some(3));
        for (i, id) in ids.iter().enumerate() {
            assert_eq!(r["rows"][i]["uri"], *id);
        }
        Ok(())
    }
    #[test]
    fn slow_provider_is_bounded() {
        let (tx, rx) = mpsc::channel();
        let start = std::time::Instant::now();
        let result = bounded(move || rx.recv().ok());
        assert!(result.is_none(), "unanswered provider returned results");
        assert!(
            (Duration::from_secs(2)..Duration::from_secs(3)).contains(&start.elapsed()),
            "wrong provider deadline"
        );
        drop(tx);
    }
}
