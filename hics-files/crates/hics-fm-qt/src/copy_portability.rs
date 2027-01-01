//! An advisory snapshot, deliberately separate from copy inputs and conflict decisions.
use super::*;
use hics_fm_core::portability::{Risk, Target};

// Read immediate children, including implicit directories and hidden names.
// No member payloads are needed. Never treat a partial listing as an empty ZIP.
async fn zip_names(source: Source, token: CancellationToken) -> Option<Vec<EntryName>> {
    use hics_fm_backend_archive::{Address, ArchiveBackend};
    let expected = source.expected?;
    let mut cx = OpContext::new(DirGeneration(0));
    cx.cancellation = token;
    let same_file = || async {
        let stat = LocalBackend
            .stat(&source.uri, Follow::NoFollow, StatSync::Refresh, cx.child())
            .await
            .ok()?;
        (stat.kind == EntryKind::File && expected.matches_observation(stat.local_identity?))
            .then_some((stat.size, stat.mtime, stat.ctime))
    };
    let before = same_file().await?;
    let root = Address::container_root(&source.uri).ok()?;
    let mut options = hics_fm_vfs::ListOptions::default();
    options.include_hidden = true;
    let mut stream = ArchiveBackend::default().list(&root, options, cx.child()).ok()?;
    let result = async {
        let mut names = Vec::new();
        let mut bytes = 0usize;
        loop {
            cx.check().ok()?;
            let batch = stream.next().await?.ok()?;
            for entry in batch.entries {
                bytes = bytes.checked_add(entry.name.as_bytes().len())?;
                if entry.archive_truncated || names.len() >= 100_000 || bytes > 16 * 1024 * 1024 {
                    return None;
                }
                names.push(entry.name);
            }
            if batch.complete {
                return Some(names);
            }
        }
    }
    .await;
    stream.close().await.ok()?;
    let names = result?;
    (before == same_file().await?).then_some(names)
}

async fn inspect(
    snapshot: String,
    profile: String,
    guard: CancellationToken,
) -> Option<(Arc<Value>, String)> {
    let mut sources =
        tokio::task::spawn_blocking(move || copy_sources::decode(&snapshot)).await.ok()?.ok()?;
    let mut existing = Vec::new();
    let mut profile = profile;
    if let Some(index) = profile.strip_prefix("zip-add-") {
        let index = index.parse::<usize>().ok()?;
        if sources.len() != 2 || index >= sources.len() {
            return None;
        }
        existing = zip_names(sources.remove(index), guard.clone()).await?;
        profile = "zip".into();
    }
    tokio::task::spawn_blocking(move || {
        if guard.is_cancelled() {
            return None;
        }
        let map = prepare(sources, &profile, &existing).ok()?;
        let rows = map["entries"]
            .as_array()?
            .iter()
            .filter(|row| row["issues"].as_array().is_some_and(|v| !v.is_empty()))
            .take(100)
            .collect::<Vec<_>>();
        let preview = json!({"affected":map["affected"],"rows":rows,"uncertain":map["uncertain"]})
            .to_string();
        Some((Arc::new(map), preview))
    })
    .await
    .ok()
    .flatten()
}

fn prepare(sources: Vec<Source>, profile: &str, existing: &[EntryName]) -> Result<Value, String> {
    let target = match profile {
        "fat" => Target::Fat,
        "exfat" => Target::ExFat,
        "smb" => Target::Smb,
        "zip" => Target::Zip,
        _ => Target::Unknown,
    };
    let names = sources
        .iter()
        .map(|source| {
            if !source.uri.is_local() {
                return Err("unsupported".to_owned());
            }
            let bytes = source.uri.local_bytes().rsplit(|b| *b == b'/').next().unwrap_or_default();
            EntryName::new(bytes.to_vec()).map_err(|e| e.to_string())
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut entries=names.iter().zip(&sources).map(|(name,source)|json!({
        "uri":source.uri.as_str(),"original":name.edit_text(),"proposed":name.edit_text(),"issues":[]
    })).collect::<Vec<_>>();
    let findings = target.check(&names, existing, None, 0);
    for finding in &findings {
        let row = &mut entries[finding.index];
        row["proposed"] = json!(finding.suggestion.as_ref().map(EntryName::edit_text));
        row["issues"] = json!(
            finding
                .risks
                .iter()
                .map(|risk| match risk {
                    Risk::Character => "character",
                    Risk::Length => "length",
                    Risk::Collision => "collision",
                    Risk::Encoding => "encoding",
                })
                .collect::<Vec<_>>()
        );
    }
    Ok(
        json!({"version":1,"profile":profile,"uncertain":target.uncertain(),"affected":findings.len(),"entries":entries}),
    )
}

impl qobject::CopyJob {
    pub fn review_names(mut self: Pin<&mut Self>, snapshot: &QString, profile: &QString) {
        let token = CancellationToken::new();
        {
            let mut state = self.as_mut().rust_mut();
            state.name_token.cancel();
            state.name_token = token.clone();
            state.name_map = None;
        }
        self.as_mut().set_saving_map(false);
        self.as_mut().set_map_status(QString::default());
        self.as_mut().set_name_review(QString::default());
        if snapshot.is_empty() {
            return;
        }
        let Some(runtime) = crate::runtime_handle() else {
            self.set_name_review(QString::from(r#"{"failed":true}"#));
            return;
        };
        let snapshot = snapshot.to_string();
        let profile = profile.to_string();
        let qt = self.qt_thread();
        runtime.spawn(async move {
            let result = inspect(snapshot, profile, token.clone()).await;
            crate::delivery(qt.queue(move |mut job| {
                crate::require_gui_thread();
                if token.is_cancelled() {
                    return;
                }
                if let Some((map, preview)) = result {
                    job.as_mut().rust_mut().name_map = Some(map);
                    job.set_name_review(QString::from(&preview));
                } else {
                    job.set_name_review(QString::from(r#"{"failed":true}"#));
                }
            }));
        });
    }

    pub fn save_name_map(mut self: Pin<&mut Self>) {
        if *self.saving_map() {
            return;
        }
        let Some(map) = self.rust().name_map.clone() else { return };
        let Some(runtime) = crate::runtime_handle() else { return };
        let token = self.rust().name_token.clone();
        let qt = self.qt_thread();
        self.as_mut().set_saving_map(true);
        self.as_mut().set_map_status(crate::model::message("report_saving", &[]));
        runtime.spawn(async move {
            let guard = token.clone();
            let result = tokio::task::spawn_blocking(move || -> Result<_, String> {
                let journal = crate::operations::journal_path().map_err(|e| e.to_string())?;
                let dir = journal.parent().ok_or("state")?.join("reports");
                crate::report_store::save_name_map(&map, &dir, &|| guard.is_cancelled())
                    .map_err(|e| e.to_string())
            })
            .await
            .map_err(|e| e.to_string())
            .and_then(|v| v);
            crate::delivery(qt.queue(move |mut job| {
                crate::require_gui_thread();
                if token.is_cancelled() {
                    return;
                }
                job.as_mut().set_saving_map(false);
                job.set_map_status(match result {
                    Ok(saved) => {
                        let status = if let Some(detail) = saved.durability_warning {
                            crate::model::message("report_durability", &[&detail])
                        } else {
                            crate::model::message("report_saved", &[])
                        };
                        QString::from(&format!("{} {}", status, saved.path.display()))
                    },
                    Err(error) => crate::model::message("report_save_failed", &[&error]),
                });
            }));
        });
    }
}
