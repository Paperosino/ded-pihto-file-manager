//! An advisory snapshot, deliberately separate from copy inputs and conflict decisions.
use super::*;
use hics_fm_core::portability::{Risk, Target};

fn prepare(snapshot: &str, profile: &str) -> Result<Value, String> {
    let mut sources = copy_sources::decode(snapshot)?;
    // The existing archive is the destination, never a sibling being added.
    let profile = if let Some(index) = profile.strip_prefix("zip-add-") {
        let index = index.parse::<usize>().map_err(|e| e.to_string())?;
        if sources.len() != 2 || index >= sources.len() {
            return Err("invalid archive selection".into());
        }
        sources.remove(index);
        "zip"
    } else {
        profile
    };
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
    let findings = target.check(&names, &[], None, 0);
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
            let guard = token.clone();
            let result = tokio::task::spawn_blocking(move || {
                if guard.is_cancelled() {
                    return None;
                }
                let map = prepare(&snapshot, &profile).ok()?;
                let rows = map["entries"]
                    .as_array()?
                    .iter()
                    .filter(|row| row["issues"].as_array().is_some_and(|v| !v.is_empty()))
                    .take(100)
                    .collect::<Vec<_>>();
                let preview =
                    json!({"affected":map["affected"],"rows":rows,"uncertain":map["uncertain"]})
                        .to_string();
                Some((Arc::new(map), preview))
            })
            .await
            .ok()
            .flatten();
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
