//! Optional local URI provider. Never send queries without explicit opt-in.
use super::{
    Json, MAX_ROWS, Path, Result, SearchError, Uri, fs, hit, json, presentation, visible, walk,
};
use gio::prelude::CancellableExt;
use std::{
    collections::{HashMap, HashSet},
    os::unix::ffi::OsStrExt,
    sync::mpsc,
    time::{Duration, Instant},
};

const MAX_IDS: usize = 1000;
const MAX_ID_BYTES: usize = 16384;

struct Candidates {
    ranked: Vec<(usize, String)>,
    truncated: bool,
}

// Decode only the accepted prefix. Extracting Vec<String> from the entire
// variant would keep allocating after the GIO call had already returned.
fn decode(reply: &gio::glib::Variant, cancel: &impl Fn() -> bool) -> Option<Candidates> {
    if cancel() || reply.type_().as_str() != "(as)" {
        return None;
    }
    let ids = reply.child_value(0);
    let count = ids.n_children();
    let mut ranked = Vec::with_capacity(count.min(MAX_IDS));
    for rank in 0..count.min(MAX_IDS) {
        if cancel() {
            return None;
        }
        let value = ids.child_value(rank);
        let id = value.str()?;
        if id.len() <= MAX_ID_BYTES && id.starts_with("file://") {
            ranked.push((rank, id.to_owned()));
        }
    }
    (!cancel()).then_some(Candidates { ranked, truncated: count > MAX_IDS })
}

fn request(query: &str, stop: &gio::Cancellable) -> Option<Candidates> {
    use gio::{BusType, DBusCallFlags, glib::variant::ToVariant};
    let conn = gio::bus_get_sync(BusType::Session, Some(stop)).ok()?;
    if stop.is_cancelled() {
        return None;
    }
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
            Some(stop),
        )
        .ok()?;
    decode(&reply, &|| stop.is_cancelled())
}

fn bounded(
    fetch: impl FnOnce(&gio::Cancellable) -> Option<Candidates> + Send + 'static,
    cancel: &impl Fn() -> bool,
) -> Option<Candidates> {
    if cancel() {
        return None;
    }
    let deadline = Instant::now() + Duration::from_secs(2);
    let stop = gio::Cancellable::new();
    let worker = stop.clone();
    let (tx, rx) = mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("search-provider".into())
        .spawn(move || {
            if !worker.is_cancelled() {
                drop(tx.send(fetch(&worker)));
            }
        })
        .ok()?;
    // The search callback borrows its owner. Keep it on this worker and
    // propagate cancellation to both synchronous GIO calls.
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if cancel() || remaining.is_zero() {
            stop.cancel();
            return None;
        }
        match rx.recv_timeout(remaining.min(Duration::from_millis(20))) {
            Ok(reply) if !cancel() && Instant::now() < deadline => return reply,
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            _ => return None,
        }
    }
}

fn mark_incomplete(report: &mut Json) {
    if let Some(fields) = report.as_object_mut() {
        fields.insert("providerIncomplete".into(), Json::Bool(true));
        fields.insert("partial".into(), Json::Bool(true));
    }
}

fn merge(
    root: &Path,
    report: &mut Json,
    ids: Option<Candidates>,
    cancel: &impl Fn() -> bool,
) -> Result<()> {
    if cancel() {
        return Err(SearchError::Cancelled);
    }
    let Some(ids) = ids else {
        mark_incomplete(report);
        return Ok(());
    };
    let rows = report.get_mut("rows").and_then(Json::as_array_mut).ok_or("missing rows")?;
    let mut seen = HashSet::new();
    for row in rows.iter() {
        if cancel() {
            return Err(SearchError::Cancelled);
        }
        if let Some(uri) = row.get("uri").and_then(Json::as_str) {
            seen.insert(uri);
        }
    }
    let mut wanted = HashMap::new();
    for (rank, id) in &ids.ranked {
        if cancel() {
            return Err(SearchError::Cancelled);
        }
        if seen.contains(id.as_str()) {
            continue;
        }
        if let Ok(uri) = Uri::parse(id) {
            let path = Path::new(std::ffi::OsStr::from_bytes(uri.local_bytes()));
            if path != root && path.starts_with(root) {
                wanted.entry(path.to_owned()).or_insert(*rank);
            }
        }
    }
    crate::checkpoint(cancel)?;
    if wanted.is_empty() || rows.len() >= MAX_ROWS {
        if ids.truncated {
            mark_incomplete(report);
        }
        return Ok(());
    }
    let folder = fs::File::open(root)?;
    let mut extra = Vec::new();
    // Intersect candidates with our own visibility and exclusion policy.
    let scan = walk(None, root, true, cancel, None, 32, |p, m, _| {
        if let Some(rank) = wanted.remove(p)
            && visible(&folder, p.strip_prefix(root)?, &m.into())
        {
            let mut row = hit(p, m)?;
            presentation::explain(&mut row, "", None)?;
            let fields = row.as_object_mut().ok_or("missing provider row")?;
            fields.insert("provider".into(), json!("Nautilus"));
            fields.insert("providerRank".into(), json!(rank + 1));
            extra.push((rank, row));
        }
        Ok(true)
    })?;
    crate::checkpoint(cancel)?;
    extra.sort_by_key(|e| e.0);
    let room = MAX_ROWS - rows.len();
    let incomplete = scan.incomplete() || extra.len() > room || ids.truncated;
    if cancel() {
        return Err(SearchError::Cancelled);
    }
    rows.extend(extra.into_iter().take(room).map(|e| e.1));
    if incomplete {
        mark_incomplete(report);
    }
    Ok(())
}

pub(super) fn supplement(root: &Path, text: &str, report: &mut Json, cancel: &impl Fn() -> bool) {
    if std::env::var("HICS_FM_SEARCH_PROVIDER").as_deref() != Ok("nautilus")
        || report.get("excluded").and_then(Json::as_bool) == Some(true)
    {
        return;
    }
    let query = text.to_owned();
    let ids = bounded(move |stop| request(&query, stop), cancel);
    if merge(root, report, ids, cancel).is_err() && !cancel() {
        mark_incomplete(report);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use gio::glib::variant::ToVariant;

    #[test]
    fn cancelled_provider_decode_discards_prefix_and_preserves_original_ranks() -> Result<()> {
        let mut ids = vec!["file:///candidate".to_owned(); MAX_IDS + 1];
        ids[0] = "file:///".to_owned() + &"x".repeat(MAX_ID_BYTES);
        ids[1] = "smb://remote".to_owned();
        let reply = (ids,).to_variant();
        let checks = std::cell::Cell::new(0);
        let stopped = decode(&reply, &|| {
            checks.set(checks.get() + 1);
            checks.get() == 8
        });
        assert!(stopped.is_none(), "partial provider response survived cancellation");
        assert_eq!(checks.get(), 8, "provider continued after cancellation");
        let retry = decode(&reply, &|| false).ok_or("valid provider reply rejected on retry")?;
        assert!(retry.truncated, "oversized provider reply was considered complete");
        assert_eq!(retry.ranked.len(), MAX_IDS - 2, "wrong provider prefix");
        assert_eq!(retry.ranked.first().map(|p| p.0), Some(2), "provider ranks shifted");
        assert_eq!(retry.ranked.last().map(|p| p.0), Some(MAX_IDS - 1), "read beyond prefix");
        assert!(decode(&false.to_variant(), &|| false).is_none(), "invalid reply type");
        Ok(())
    }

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
        let reply = (ids.clone(),).to_variant();
        merge(dir.path(), &mut r, decode(&reply, &|| false), &|| false)?;
        assert_eq!(r["rows"].as_array().map(Vec::len), Some(3));
        for (i, id) in ids.iter().enumerate() {
            assert_eq!(r["rows"][i]["uri"], *id);
        }
        Ok(())
    }
    #[test]
    fn cancellation_interrupts_provider_and_rejects_late_ids() -> Result<()> {
        let (started, ready) = mpsc::channel();
        let (release, wait) = mpsc::channel();
        let (done, finished) = mpsc::channel();
        let start = Instant::now();
        let result = bounded(
            move |stop| {
                started.send(()).ok()?;
                wait.recv_timeout(Duration::from_secs(3)).ok()?;
                done.send(stop.is_cancelled()).ok()?;
                decode(&(vec!["file:///late"],).to_variant(), &|| false)
            },
            &|| ready.try_recv().is_ok(),
        );
        release.send(()).map_err(|_| "worker stopped before release")?;
        assert!(result.is_none(), "cancelled provider returned rows");
        assert!(start.elapsed() < Duration::from_secs(1), "provider waited for its deadline");
        assert_eq!(finished.recv_timeout(Duration::from_secs(1)), Ok(true));

        let mut report = json!({"rows":[]});
        let before = report.clone();
        let ids = decode(&(vec!["file:///late"],).to_variant(), &|| false);
        let status = merge(Path::new("/"), &mut report, ids, &|| true);
        assert!(matches!(status, Err(SearchError::Cancelled)), "{status:?}");
        assert_eq!(report, before);
        Ok(())
    }

    #[test]
    fn slow_provider_is_bounded() {
        let (tx, rx) = mpsc::channel();
        let start = std::time::Instant::now();
        let result = bounded(move |_| rx.recv().ok(), &|| false);
        assert!(result.is_none(), "unanswered provider returned results");
        assert!(
            (Duration::from_secs(2)..Duration::from_secs(3)).contains(&start.elapsed()),
            "wrong provider deadline"
        );
        drop(tx);
    }
}
