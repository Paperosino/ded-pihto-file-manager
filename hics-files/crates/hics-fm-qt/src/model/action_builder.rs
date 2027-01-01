//! The selection and the one-shot command live on the host. A QML draft
//! can only request discovery, review, confirmation or invalidation.
use super::*;
use crate::view_store::action_presets::{self, Preset};
use hics_fm_api::unstable::actions::{ActionHost, PreparedAction};
use serde_json::{Value, json};

pub(crate) fn host() -> ActionHost {
    static HOST: std::sync::OnceLock<ActionHost> = std::sync::OnceLock::new();
    HOST.get_or_init(ActionHost::default).clone()
}

#[derive(PartialEq)]
struct Target {
    id: EntryId,
    uri: Uri,
    identity: Option<hics_fm_vfs::LocalIdentity>,
    mime: Option<String>,
    name: String,
}

struct Review {
    targets: Vec<Target>,
    plan: PreparedAction,
    draft: String,
}

#[derive(Default)]
pub(super) struct State {
    token: CancellationToken,
    review: Option<Review>,
}

impl Drop for State {
    fn drop(&mut self) {
        self.token.cancel();
    }
}

fn describe(arg: &std::ffi::OsStr) -> String {
    arg.as_bytes().iter().flat_map(|b| std::ascii::escape_default(*b)).map(char::from).collect()
}

async fn inspect(
    targets: Vec<Target>,
    draft: String,
    discover: bool,
) -> Option<(Value, Option<Review>)> {
    let catalog = host().discover().await.ok()?;
    let mimes: Vec<_> = targets
        .iter()
        .map(|t| {
            t.mime
                .clone()
                .or_else(|| hics_fm_backend_local::mime_by_name(&t.name))
                .unwrap_or_else(|| "application/octet-stream".to_owned())
        })
        .collect();
    let selection: Vec<_> = targets.iter().zip(&mimes).map(|(t, m)| (&t.uri, m.as_str())).collect();
    let (uri, mime) = *selection.first()?;
    let mut entries = catalog.matching(uri, mime);
    if discover {
        for &(other, kind) in selection.iter().skip(1) {
            let keys: BTreeSet<_> =
                catalog.matching(other, kind).into_iter().map(|r| (r.plugin, r.action)).collect();
            entries.retain(|row| keys.contains(&(row.plugin, row.action)));
            if entries.is_empty() {
                break;
            }
        }
        let rows: Vec<_> = entries
            .into_iter()
            .take(128)
            .map(|row| {
                let mut item = json!(row);
                item["program"] = json!(catalog.action_program(row.plugin, row.action));
                item
            })
            .collect();
        return Some((
            json!({"rows":rows,"issues":catalog.rejected(),"count":targets.len(),"mime":mime,"scheme":uri.scheme().as_str()}),
            None,
        ));
    }
    let p = Preset::parse(&draft)?;
    let entry = entries.iter().find(|row| row.plugin == p.plugin && row.action == p.action)?;
    let plan = catalog.prepare_action(&p.plugin, &p.action, &selection, &p.filter).ok()?;
    let arguments: Vec<_> = plan.arguments().iter().map(|arg| describe(arg)).collect();
    let payload = json!({"entry":entry,"program":plan.program(),"arguments":arguments,"permissions":plan.permissions(),"count":targets.len()});
    Some((payload, Some(Review { targets, plan, draft })))
}

impl qobject::FolderModel {
    pub fn action_presets(&self) -> QString {
        QString::from(&action_presets::load())
    }
    pub fn save_action_presets(&self, payload: &QString) -> bool {
        action_presets::save(&payload.to_string())
    }

    fn action_targets(&self) -> Option<Vec<Target>> {
        let state = self.rust();
        if *self.busy() || *self.refreshing() || state.projecting {
            return None;
        }
        let parent = state.uri.as_ref()?;
        let mut rows: Vec<_> = state
            .selection
            .ids()
            .take(257)
            .map(|id| state.row_by_id.get(&id).copied())
            .collect::<Option<_>>()?;
        if !(1..=256).contains(&rows.len()) {
            return None;
        }
        rows.sort_unstable();
        rows.into_iter()
            .map(|row| {
                let entry = self.entry_at_row(row)?;
                let uri = entry.resolve_uri(parent).ok()?;
                let mime = match entry.kind {
                    EntryKind::Directory => Some("inode/directory".to_owned()),
                    EntryKind::Symlink => Some("inode/symlink".to_owned()),
                    EntryKind::File => crate::row::cached_mime(parent, entry, &state.mime_rows),
                    _ => return None,
                };
                Some(Target {
                    id: entry.id,
                    uri,
                    identity: entry.local_identity,
                    name: entry.name.display_one_line().into_owned(),
                    mime,
                })
            })
            .collect()
    }

    // -1 invalidate, 0 discover, 1 preview, 2 explicit one-shot confirmation.
    pub fn action_builder(mut self: Pin<&mut Self>, mode: i32, payload: &QString) -> bool {
        let mut data = self.as_mut().rust_mut();
        let state = &mut data.action_builder;
        state.token.cancel();
        let review = state.review.take();
        if mode == -1 {
            return true;
        }
        let Some(runtime) = crate::runtime_handle() else { return false };
        let Some(targets) = self.action_targets() else { return false };
        let draft = payload.to_string();
        if draft.len() > 4096 || !(0..=2).contains(&mode) {
            return false;
        }
        if mode == 2 && !review.as_ref().is_some_and(|r| r.targets == targets && r.draft == draft) {
            return false;
        }
        let token = CancellationToken::new();
        self.as_mut().rust_mut().action_builder.token = token.clone();
        let qt = self.qt_thread();
        runtime.spawn(async move {
            let work = crate::worker::recover_worker("action.builder", async move {
                if mode == 2 {
                    let plan = review?.plan;
                    let grants = plan.permissions().to_vec();
                    let output = plan.invoke_once(&grants).await.ok()?;
                    return Some((json!({"output":String::from_utf8_lossy(&output)}), None));
                }
                inspect(targets, draft, mode == 0).await
            });
            let result = tokio::select! {
                _=token.cancelled()=>return,
                result=work=>result.ok().flatten(),
            };
            let (response, approval) = result.unwrap_or_else(|| (json!({"error":true}), None));
            let encoded = response.to_string();
            crate::delivery(qt.queue(move |mut model| {
                crate::require_gui_thread();
                if token.is_cancelled() {
                    return;
                }
                model.as_mut().rust_mut().action_builder.review = approval;
                model.action_builder_result(&QString::from(&encoded));
            }));
        });
        true
    }
}
