//! Independent cancellable metadata controller for a properties dialog.
#[cxx_qt::bridge(namespace = "hics")]
mod qobject {
    #[namespace = ""]
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }
    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qproperty(QString, owner)]
        #[qproperty(QString, property_value, cxx_name = "propertyValue")]
        #[qproperty(QString, link_target, cxx_name = "linkTarget")]
        type DetailColumns = super::DetailColumnsRust;
        #[qinvokable]
        #[cxx_name = "loadDetails"]
        fn load_details(
            self: Pin<&mut DetailColumns>,
            uri: &QString,
            owner: bool,
            link: bool,
            property: &QString,
        );
        #[qobject]
        #[qml_element]
        #[qproperty(QString, extensions)]
        #[qproperty(QString, extension_result, cxx_name = "extensionResult")]
        #[qproperty(bool, extension_busy, cxx_name = "extensionBusy")]
        #[qproperty(QString, display_name, cxx_name = "displayName")]
        #[qproperty(QString, requested_uri, cxx_name = "requestedUri")]
        #[qproperty(QString, name_bytes, cxx_name = "nameBytes")]
        #[qproperty(QString, error)]
        #[qproperty(bool, busy)]
        #[qproperty(bool, cloud_folder, cxx_name = "cloudFolder")]
        #[qproperty(QString, size)]
        #[qproperty(QString, permissions)]
        // REQ-META-118: the entries of an extended access ACL, one per line, empty when the
        // file has no ACL that grants anything beyond its mode.
        #[qproperty(QString, acl, cxx_name = "acl")]
        // Structured access/default ACL entries for the editor; names are resolved for display.
        #[qproperty(QString, acl_access, cxx_name = "aclAccess")]
        #[qproperty(QString, acl_default, cxx_name = "aclDefault")]
        #[qproperty(QString, acl_default_text, cxx_name = "aclDefaultText")]
        #[qproperty(bool, acl_available, cxx_name = "aclAvailable")]
        #[qproperty(bool, acl_saving, cxx_name = "aclSaving")]
        #[qproperty(QString, acl_error, cxx_name = "aclError")]
        // REQ-META-013: the number of hard links, "1" for a file with a single name.
        #[qproperty(QString, links)]
        #[qproperty(QString, owner)]
        #[qproperty(QString, inspection)]
        #[qproperty(QString, accessed)]
        #[qproperty(u32, accessed_nsec, cxx_name = "accessedNsec")]
        #[qproperty(QString, modified)]
        #[qproperty(u32, modified_nsec, cxx_name = "modifiedNsec")]
        #[qproperty(QString, created, cxx_name = "created")]
        #[qproperty(u32, created_nsec, cxx_name = "createdNsec")]
        #[qproperty(QString, changed, cxx_name = "changed")]
        #[qproperty(u32, changed_nsec, cxx_name = "changedNsec")]
        #[qproperty(QString, device, cxx_name = "device")]
        #[qproperty(QString, io_block_size, cxx_name = "ioBlockSize")]
        #[qproperty(QString, item_count, cxx_name = "itemCount")]
        #[qproperty(QString, file_type, cxx_name = "fileType")]
        #[qproperty(QString, icon_symbol, cxx_name = "iconSymbol")]
        #[qproperty(bool, type_detecting, cxx_name = "typeDetecting")]
        #[qproperty(bool, type_detection_available, cxx_name = "typeDetectionAvailable")]
        #[qproperty(QString, type_detection_error, cxx_name = "typeDetectionError")]
        #[qproperty(QString, usage)]
        #[qproperty(u64, skipped)]
        #[qproperty(QString, checksum)]
        #[qproperty(bool, checking)]
        #[qproperty(bool, can_checksum, cxx_name = "canChecksum")]
        #[qproperty(bool, measuring)]
        #[qproperty(i32, kind)]
        // REQ-META-005: the current low-nine-bit mode, which the editor starts from.
        #[qproperty(u32, mode)]
        // REQ-META-005: set when the object carries any of setuid/setgid/sticky, so the
        // dialog can leave the grid locked until a person says they want to edit bits.
        #[qproperty(bool, special_bits, cxx_name = "specialBits")]
        // REQ-META-047: a symbolic link has no permissions of its own, so the field is
        // disabled — and the reason is carried, not guessed in QML.
        #[qproperty(QString, ownership_identity, cxx_name = "ownershipIdentity")]
        #[qproperty(bool, mode_editable, cxx_name = "modeEditable")]
        // REQ-META-048: why the last change failed, already localized; empty otherwise.
        #[qproperty(QString, mode_error, cxx_name = "modeError")]
        #[qproperty(i32, annotation_status, cxx_name = "annotationStatus")]
        #[qproperty(bool, saving)]
        type PropertiesModel = super::PropertiesModelRust;
        #[qinvokable]
        #[cxx_name = "editAnnotation"]
        fn edit_annotation(self: Pin<&mut PropertiesModel>, action: &QString, value: &QString);
        #[qinvokable]
        #[cxx_name = "extensionRequest"]
        fn extension_request(self: Pin<&mut PropertiesModel>, index: i32);
        #[qinvokable]
        fn inspect(self: Pin<&mut PropertiesModel>, uri: &QString, name: &QString);
        #[qinvokable]
        fn cancel(self: Pin<&mut PropertiesModel>);
        /// Lazily sniff the file content when the user asks for the type.
        #[qinvokable]
        #[cxx_name = "detectType"]
        fn detect_type(self: Pin<&mut PropertiesModel>);
        #[qinvokable]
        fn measure(self: Pin<&mut PropertiesModel>);
        #[qinvokable]
        #[cxx_name = "calculateChecksum"]
        fn calculate_checksum(self: Pin<&mut PropertiesModel>);
        /// Apply structured ACL entries. The UI never sends raw xattr bytes.
        #[qinvokable]
        #[cxx_name = "applyAcl"]
        fn apply_acl(self: Pin<&mut PropertiesModel>, entries: &QString, default_acl: bool);
        /// Apply one bit of the nine `rwx` bits (REQ-META-005).
        #[qinvokable]
        #[cxx_name = "togglePermission"]
        fn toggle_permission(self: Pin<&mut PropertiesModel>, shift: i32);
        /// Apply all nine bits at once, from a parsed octal text field.
        #[qinvokable]
        #[cxx_name = "applyMode"]
        fn apply_mode(self: Pin<&mut PropertiesModel>, octal: &QString);
        /// Drop setuid, setgid and sticky on purpose (REQ-META-005 "do not set by accident").
        #[qinvokable]
        #[cxx_name = "clearSpecialBits"]
        fn clear_special_bits(self: Pin<&mut PropertiesModel>);
    }
    impl cxx_qt::Threading for DetailColumns {}
    impl cxx_qt::Threading for PropertiesModel {}
}
mod annotations;
#[path = "detail_columns.rs"]
mod details;
mod extensions;
use crate::model::{codes, message};
use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
pub use details::DetailColumnsRust;
pub(crate) use details::column_class;
use hics_fm_backend_local::LocalBackend;
use hics_fm_core::{DirGeneration, EntryId, EntryName, Uri};
use hics_fm_vfs::{DirEntry, EntryKind, Follow, OpContext, StatSync, VfsBackend, VfsError};
use std::{
    pin::Pin,
    time::{Duration, Instant},
};
use tokio_util::sync::CancellationToken;

#[derive(Default)]
pub struct PropertiesModelRust {
    extensions: QString,
    extension_result: QString,
    extension_busy: bool,
    extension_token: CancellationToken,
    extension_host: hics_fm_api::unstable::actions::ActionHost,
    extension_session: Option<extensions::Session>,
    display_name: QString,
    requested_uri: QString,
    name_bytes: QString,
    error: QString,
    busy: bool,
    cloud_folder: bool,
    size: QString,
    permissions: QString,
    acl: QString,
    acl_access: QString,
    acl_default: QString,
    acl_default_text: QString,
    acl_available: bool,
    acl_saving: bool,
    acl_error: QString,
    links: QString,
    owner: QString,
    inspection: QString,
    accessed: QString,
    accessed_nsec: u32,
    modified: QString,
    modified_nsec: u32,
    created: QString,
    created_nsec: u32,
    changed: QString,
    changed_nsec: u32,
    device: QString,
    io_block_size: QString,
    item_count: QString,
    file_type: QString,
    icon_symbol: QString,
    type_detecting: bool,
    type_detection_available: bool,
    type_detection_error: QString,
    sniff_target: Option<(Uri, DirEntry)>,
    usage: QString,
    skipped: u64,
    measuring: bool,
    measurement: CancellationToken,
    checksum: QString,
    checking: bool,
    can_checksum: bool,
    checksum_token: CancellationToken,
    kind: i32,
    mode: u32,
    special_bits: bool,
    ownership_identity: QString,
    mode_editable: bool,
    mode_error: QString,
    annotation_status: i32,
    saving: bool,
    /// The URI the dialog describes. A change is addressed by this and never by the name
    /// shown, so a row whose display name was lossy still edits the right entry.
    uri: Option<Uri>,
    inspected_identity: Option<hics_fm_vfs::LocalIdentity>,
    generation: u64,
    cancellation: CancellationToken,
}
impl Drop for PropertiesModelRust {
    fn drop(&mut self) {
        self.cancellation.cancel();
        self.checksum_token.cancel();
    }
}
impl qobject::PropertiesModel {
    pub fn measure(mut self: Pin<&mut Self>) {
        if *self.measuring() {
            self.rust().measurement.cancel();
            self.set_measuring(false);
            return;
        }
        if *self.busy()
            || *self.kind() != 1
            || *self.cloud_folder()
            || self.rust().cancellation.is_cancelled()
        {
            return;
        }
        let (Some(uri), Some(runtime)) = (self.rust().uri.clone(), crate::runtime_handle()) else {
            return;
        };
        let mut context = OpContext::new(DirGeneration(self.rust().generation));
        context.deadline = Some(Instant::now() + Duration::from_secs(120));
        let token = self.rust().cancellation.child_token();
        context.cancellation = token.clone();
        self.as_mut().rust_mut().measurement = token.clone();
        self.as_mut().set_skipped(0);
        self.as_mut().set_usage(QString::default());
        self.as_mut().set_measuring(true);
        let qt = self.qt_thread();
        runtime.spawn(async move {
            let (value, skipped) = crate::worker::recover_worker(
                "measure",
                LocalBackend.directory_size(&uri, context),
            )
            .await
            .ok()
            .and_then(Result::ok)
            .map_or_else(|| ("error".to_owned(), 0), |t| (t.allocated().to_string(), t.skipped));
            crate::delivery(qt.queue(move |mut model| {
                crate::require_gui_thread();
                if token.is_cancelled() {
                    return;
                }
                model.as_mut().set_skipped(skipped);
                model.as_mut().set_usage(QString::from(&value));
                model.set_measuring(false);
            }));
        });
    }

    /// Lazily read the inspected file's content and update the displayed type. This is the
    /// only property path which may open the file for magic; the initial inspection and the
    /// listing stay name-only.
    pub fn detect_type(mut self: Pin<&mut Self>) {
        if *self.busy()
            || *self.saving()
            || *self.acl_saving()
            || *self.type_detecting()
            || !*self.type_detection_available()
        {
            return;
        }
        let Some((parent, entry)) = self.rust().sniff_target.clone() else {
            return;
        };
        let Some(runtime) = crate::runtime_handle() else {
            self.as_mut().set_type_detection_error(message(codes::RUNTIME_UNAVAILABLE, &[]));
            return;
        };
        let Some(generation) = self.rust().generation.checked_add(1) else {
            self.as_mut().set_type_detection_error(message("properties_unavailable", &[]));
            return;
        };
        let mut context = OpContext::new(DirGeneration(generation));
        context.deadline = Some(Instant::now() + Duration::from_secs(5));
        self.as_mut().rust_mut().generation = generation;
        self.as_mut().rust_mut().cancellation = context.cancellation.clone();
        let cancellation = context.cancellation.clone();
        self.as_mut().set_type_detecting(true);
        self.as_mut().set_type_detection_error(QString::default());
        let qt = self.qt_thread();
        runtime.spawn(async move {
            let result = tokio::task::spawn_blocking(move || {
                crate::row::sniff_entry(&parent, &entry, &context).map(|mime| describe_mime(&mime))
            })
            .await;
            let result = match result {
                Ok(Ok(value)) => Ok(value),
                Ok(Err(error)) => Err(error),
                Err(error) => Err(VfsError::worker_failure("qt.properties.join", error)),
            };
            crate::delivery(qt.queue(move |mut model| {
                crate::require_gui_thread();
                if cancellation.is_cancelled() || model.rust().generation != generation {
                    return;
                }
                model.as_mut().set_type_detecting(false);
                match result {
                    Ok((description, symbol)) => {
                        model.as_mut().set_file_type(QString::from(&description));
                        model.as_mut().set_icon_symbol(QString::from(&symbol));
                        model.as_mut().set_type_detection_error(QString::default());
                    },
                    Err(error) => {
                        model.as_mut().set_type_detection_error(describe_read_error(&error))
                    },
                }
            }));
        });
    }

    pub fn calculate_checksum(mut self: Pin<&mut Self>) {
        if *self.checking() {
            self.rust().checksum_token.cancel();
            self.set_checking(false);
            return;
        }
        if *self.busy() || !*self.can_checksum() || self.rust().cancellation.is_cancelled() {
            return;
        }
        let (Some(uri), Some(id), Some(runtime)) =
            (self.rust().uri.clone(), self.rust().inspected_identity, crate::runtime_handle())
        else {
            self.set_checksum(message("properties_unavailable", &[]));
            return;
        };
        let mut cx = OpContext::new(DirGeneration(self.rust().generation));
        cx.deadline = Some(Instant::now() + Duration::from_secs(600));
        let token = cx.cancellation.clone();
        self.as_mut().rust_mut().checksum_token = token.clone();
        self.as_mut().set_checksum(QString::default());
        self.as_mut().set_checking(true);
        let qt = self.qt_thread();
        runtime.spawn(async move {
            let result = crate::worker::recover_worker(
                "checksum",
                hics_fm_backend_local::checksum_crc32c(uri, id, cx),
            )
            .await;
            crate::delivery(qt.queue(move |mut model| {
                crate::require_gui_thread();
                if token.is_cancelled() {
                    return;
                }
                model.as_mut().set_checksum(match result {
                    Ok(Ok(value)) => QString::from(&format!("{value:08x}")),
                    _ => message("properties_unavailable", &[]),
                });
                model.set_checking(false);
            }));
        });
    }

    pub fn cancel(mut self: Pin<&mut Self>) {
        self.rust().checksum_token.cancel();
        self.as_mut().set_checking(false);
        self.as_mut().set_can_checksum(false);
        self.as_mut().set_checksum(QString::default());
        self.as_mut().extension_request(-2);
        self.as_mut().set_measuring(false);
        self.rust().cancellation.cancel();
        self.as_mut().set_busy(false);
        self.as_mut().set_type_detecting(false);
    }

    pub fn inspect(mut self: Pin<&mut Self>, uri: &QString, name: &QString) {
        self.as_mut().cancel();
        self.as_mut().rust_mut().inspected_identity = None;
        self.as_mut().set_display_name(name.clone());
        self.as_mut().set_requested_uri(uri.clone());
        self.as_mut().set_name_bytes(QString::default());
        self.as_mut().set_error(QString::default());
        self.as_mut().set_cloud_folder(false);
        self.as_mut().set_size(QString::default());
        self.as_mut().set_permissions(QString::default());
        self.as_mut().set_acl(QString::default());
        self.as_mut().set_acl_access(QString::default());
        self.as_mut().set_acl_default(QString::default());
        self.as_mut().set_acl_default_text(QString::default());
        self.as_mut().set_acl_available(false);
        self.as_mut().set_annotation_status(0);
        self.as_mut().set_acl_saving(false);
        self.as_mut().set_acl_error(QString::default());
        self.as_mut().set_links(QString::default());
        self.as_mut().set_owner(QString::default());
        self.as_mut().set_inspection(QString::default());
        self.as_mut().set_accessed(QString::default());
        self.as_mut().set_accessed_nsec(0);
        self.as_mut().set_modified(QString::default());
        self.as_mut().set_modified_nsec(0);
        self.as_mut().set_created(QString::default());
        self.as_mut().set_created_nsec(0);
        self.as_mut().set_changed(QString::default());
        self.as_mut().set_changed_nsec(0);
        self.as_mut().set_device(QString::default());
        self.as_mut().set_io_block_size(QString::default());
        self.as_mut().set_item_count(QString::default());
        self.as_mut().set_kind(0);
        self.as_mut().set_skipped(0);
        self.as_mut().set_usage(QString::default());
        self.as_mut().set_file_type(QString::default());
        self.as_mut().set_icon_symbol(QString::default());
        self.as_mut().set_type_detecting(false);
        self.as_mut().set_type_detection_available(false);
        self.as_mut().set_type_detection_error(QString::default());
        self.as_mut().rust_mut().sniff_target = None;
        self.as_mut().set_mode(0);
        self.as_mut().set_special_bits(false);
        self.as_mut().set_ownership_identity(QString::default());
        self.as_mut().set_mode_editable(false);
        self.as_mut().set_mode_error(QString::default());
        self.as_mut().set_saving(false);
        self.as_mut().rust_mut().uri = None;
        let parsed = match Uri::parse(&uri.to_string()) {
            Ok(uri) => uri,
            Err(_) => {
                self.set_error(message("properties_invalid_uri", &[]));
                return;
            },
        };
        if crate::model::local_uri_bytes(&parsed).is_err() {
            self.set_error(message("properties_invalid_uri", &[]));
            return;
        }
        self.as_mut().rust_mut().uri = Some(parsed.clone());
        let bytes = parsed.local_bytes().rsplit(|b| *b == b'/').next().unwrap_or_default();
        let hex = bytes.iter().map(|byte| format!("{byte:02X}")).collect::<Vec<_>>().join(" ");
        self.as_mut().set_name_bytes(QString::from(&hex));
        if let Ok(name) = hics_fm_core::EntryName::new(bytes.to_vec()) {
            self.as_mut().set_display_name(QString::from(name.display_one_line().as_ref()));
        }
        let Some(runtime) = crate::runtime_handle() else {
            self.set_error(message(codes::RUNTIME_UNAVAILABLE, &[]));
            return;
        };
        let Some(generation) = self.rust().generation.checked_add(1) else {
            self.set_error(crate::model::internal_state("metadata_generation"));
            return;
        };
        let mut context = OpContext::new(DirGeneration(generation));
        context.deadline = Some(Instant::now() + Duration::from_secs(10));
        self.as_mut().rust_mut().generation = generation;
        self.as_mut().rust_mut().cancellation = context.cancellation.clone();
        let cancellation = context.cancellation.clone();
        self.as_mut().set_busy(true);
        let qt = self.qt_thread();
        let active = cancellation.clone();
        let host = runtime.clone();
        let fallback = qt.clone();
        let work = async move {
            let mut result =
                LocalBackend.stat(&parsed, Follow::NoFollow, StatSync::Refresh, context).await;
            // REQ-META-028: the link count bounds only the number of *subdirectories*, so a
            // directory shown as "2+" was never reporting its items. The exact count is
            // read here, in the async part, and replaces the bound below.
            let cloud_folder = matches!(&result, Ok(meta) if meta.kind == hics_fm_vfs::EntryKind::Directory)
                && hics_fm_storage::cloud_mount(parsed.local_bytes());
            let exact_entries = match &result {
                _ if cloud_folder => None,
                Ok(meta) if meta.kind == hics_fm_vfs::EntryKind::Directory => {
                    let mut count_context = OpContext::new(DirGeneration(generation));
                    count_context.cancellation = cancellation.clone();
                    count_context.deadline = Some(Instant::now() + Duration::from_secs(10));
                    LocalBackend.count_entries(&parsed, count_context).await.ok()
                },
                _ => None,
            };
            let mut inspection = String::new();
            let mut acl = None;
            let mut acl_access_entries = None;
            let mut acl_default_entries = None;
            let mut sniff_target = None;
            let identity = result
                .as_ref()
                .ok()
                .filter(|m| {
                    !cloud_folder && matches!(m.kind, EntryKind::File | EntryKind::Directory)
                })
                .and_then(|m| m.local_identity);
            if let Some(expected) = identity {
                let mut extra = OpContext::new(DirGeneration(generation));
                extra.cancellation = cancellation.clone();
                extra.deadline = Some(Instant::now() + Duration::from_secs(5));
                match hics_fm_backend_local::inspect_file(parsed.clone(), expected, extra).await {
                    Ok(snapshot) => {
                        let uri = parsed.clone();
                        let token = cancellation.clone();
                        let own = tokio::task::spawn_blocking(move || {
                            if token.is_cancelled() {
                                return None;
                            }
                            read_user_fields(&uri, expected)
                        })
                        .await
                        .ok()
                        .flatten();
                        inspection = encode_inspection(&snapshot, own);
                        acl_access_entries = snapshot.acl_access;
                        acl_default_entries = snapshot.acl_default;
                        sniff_target = sniff_target_for(&parsed, &snapshot.stat);
                        acl = snapshot.acl;
                        result = Ok(snapshot.stat);
                    },
                    Err(error @ (VfsError::SourceChanged { .. } | VfsError::NotFound { .. })) => {
                        result = Err(error);
                    },
                    // Metadata can be stat-able even when the file is not readable.
                    Err(_) => {},
                }
            }
            if cancellation.is_cancelled() {
                return;
            }
            let (file_type, file_symbol) = if matches!(&result, Ok(m) if m.kind == EntryKind::File)
            {
                tokio::task::spawn_blocking(move || localized_type(&parsed))
                    .await
                    .ok()
                    .flatten()
                    .unwrap_or_default()
            } else {
                (String::new(), String::new())
            };
            let ids = result.as_ref().ok().and_then(|meta| meta.uid.zip(meta.gid));
            let extended = acl.is_some();
            let (owner, acl_display) = tokio::select! {
                () = cancellation.cancelled() => return,
                names = resolve_principals(ids, acl) => names,
            };
            let (acl_access_json, acl_default_json, acl_default_text, acl_available) = tokio::select! {
                () = cancellation.cancelled() => return,
                values = resolve_acl(acl_access_entries, acl_default_entries) => values,
            };
            crate::delivery(qt.queue(move |mut model| {
                crate::require_gui_thread();
                if cancellation.is_cancelled() || model.rust().generation != generation {
                    return;
                }
                match result {
                    Ok(meta) => {
                        model.as_mut().set_file_type(QString::from(&file_type));
                        model.as_mut().set_type_detection_available(sniff_target.is_some());
                        model.as_mut().rust_mut().sniff_target = sniff_target;
                        let icon_symbol = match meta.kind {
                            EntryKind::Directory => "folder",
                            EntryKind::Symlink => "link",
                            EntryKind::File => file_symbol.as_str(),
                            _ => "draft",
                        };
                        model.as_mut().set_icon_symbol(QString::from(icon_symbol));
                        model.as_mut().set_cloud_folder(cloud_folder);
                        model.as_mut().set_size(QString::from(
                            &meta
                                .size
                                .filter(|_| !cloud_folder)
                                .map(|n| n.to_string())
                                .unwrap_or_default(),
                        ));
                        // REQ-META-005: the symbolic form is what people read; the octal
                        // stays available in the same string so a tooltip needs no second
                        // lookup.
                        // REQ-META-118: the `+` a shell would show. A mode-only file gains
                        // no marker, and an ACL that only repeats the mode is not extended.
                        model.as_mut().set_permissions(QString::from(&meta.mode.map_or_else(
                            String::new,
                            |n| {
                                format!(
                                    "{} ({})",
                                    hics_fm_core::symbolic_mode_with_acl(n, extended),
                                    hics_fm_core::octal_mode(n)
                                )
                            },
                        )));
                        model.as_mut().set_acl(QString::from(&acl_display));
                        model.as_mut().set_acl_access(QString::from(&acl_access_json));
                        model.as_mut().set_acl_default(QString::from(&acl_default_json));
                        model.as_mut().set_acl_default_text(QString::from(&acl_default_text));
                        model.as_mut().set_acl_available(acl_available);
                        // REQ-META-013: the number of names the inode has. Shown for every
                        // kind because a directory's two is also a fact worth having.
                        model.as_mut().set_links(QString::from(
                            &meta.nlink.map_or_else(String::new, |n| n.to_string()),
                        ));
                        // REQ-META-006/007: a name when NSS knows it, the number otherwise.
                        model.as_mut().set_owner(QString::from(&owner));
                        model.as_mut().set_inspection(QString::from(&inspection));
                        model.as_mut().set_accessed(QString::from(
                            &meta.atime.map(|time| time.sec.to_string()).unwrap_or_default(),
                        ));
                        model.as_mut().set_accessed_nsec(meta.atime.map_or(0, |time| time.nsec));
                        model.as_mut().set_modified(QString::from(
                            &meta.mtime.map(|time| time.sec.to_string()).unwrap_or_default(),
                        ));
                        model.as_mut().set_modified_nsec(meta.mtime.map_or(0, |time| time.nsec));
                        // An absent creation time stays absent so the row can be hidden:
                        // a dash would suggest we looked and found nothing, when the
                        // filesystem simply cannot answer (REQ-META-011).
                        model.as_mut().set_created(QString::from(
                            &hics_fm_core::optional_time(meta.btime.map(|time| time.sec))
                                .unwrap_or_default(),
                        ));
                        model.as_mut().set_created_nsec(meta.btime.map_or(0, |time| time.nsec));
                        model.as_mut().set_changed(QString::from(
                            &meta.ctime.map(|time| time.sec.to_string()).unwrap_or_default(),
                        ));
                        model.as_mut().set_changed_nsec(meta.ctime.map_or(0, |time| time.nsec));
                        // REQ-META-015: only a device node has a device number; for an
                        // ordinary file the row is empty and therefore hidden.
                        model.as_mut().set_device(QString::from(
                            &hics_fm_core::device_number(
                                match meta.kind {
                                    hics_fm_vfs::EntryKind::Special => {
                                        hics_fm_core::EntryType::Special
                                    },
                                    hics_fm_vfs::EntryKind::Directory => {
                                        hics_fm_core::EntryType::Directory
                                    },
                                    hics_fm_vfs::EntryKind::Symlink => {
                                        hics_fm_core::EntryType::Symlink
                                    },
                                    hics_fm_vfs::EntryKind::File => hics_fm_core::EntryType::File,
                                    _ => hics_fm_core::EntryType::Unknown,
                                },
                                meta.rdev,
                            )
                            .unwrap_or_default(),
                        ));
                        // REQ-META-028: a directory reports its link count as a lower
                        // bound immediately; the exact count arrives below, when it does.
                        model.as_mut().set_item_count(QString::from(&match exact_entries {
                            _ if cloud_folder => String::new(),
                            Some(count) => count.to_string(),
                            None => hics_fm_core::EntryCount::from_nlink(meta.nlink.unwrap_or(0))
                                .map(|count| count.display())
                                .unwrap_or_default(),
                        }));
                        // REQ-META-016: the filesystem's preferred I/O size.
                        model.as_mut().set_io_block_size(QString::from(
                            &hics_fm_core::block_size_text(meta.blksize).unwrap_or_default(),
                        ));
                        model.as_mut().set_kind(match meta.kind {
                            EntryKind::Directory => 1,
                            EntryKind::File => 2,
                            EntryKind::Symlink => 3,
                            EntryKind::Special => 4,
                            _ => 0,
                        });
                        // REQ-META-005: the editor starts from the mode on disk. A link has
                        // no permissions of its own, and a special file has no bit grid, so
                        // the field is disabled for both rather than offering an action the
                        // kernel would refuse or, worse, apply to another object.
                        let mode = meta.mode.unwrap_or_default() & 0o7777;
                        model.as_mut().rust_mut().inspected_identity = meta.local_identity;
                        let ownership_target = meta.local_identity.filter(|_| {
                            matches!(meta.kind, EntryKind::File | EntryKind::Directory)
                                && model.rust().uri.as_ref().is_some_and(Uri::is_local)
                        });
                        if let Some(hics_fm_vfs::LocalIdentity {
                            device_major,
                            device_minor,
                            inode,
                            mount_id: Some(mount),
                            birth: Some((sec, ns)),
                        }) = ownership_target
                        {
                            let key =
                                format!("{device_major}:{device_minor}:{inode}:{mount}:{sec}:{ns}");
                            model.as_mut().set_ownership_identity(QString::from(&key));
                        }
                        let local_file = meta.kind == EntryKind::File
                            && meta.local_identity.is_some()
                            && model.rust().uri.as_ref().is_some_and(Uri::is_local);
                        model.as_mut().set_can_checksum(local_file);
                        model.as_mut().set_mode(mode);
                        model.as_mut().set_special_bits(mode & 0o7000 != 0);
                        model.as_mut().set_mode_editable(
                            meta.local_identity.is_some()
                                && meta.mode.is_some()
                                && matches!(meta.kind, EntryKind::File | EntryKind::Directory),
                        );
                    },
                    Err(error) => model.as_mut().set_error(describe_read_error(&error)),
                }
                model.set_busy(false);
            }));
        };
        host.spawn(async move {
            if crate::worker::recover_worker("inspect", work).await.is_err() {
                crate::delivery(fallback.queue(move |mut model| {
                    crate::require_gui_thread();
                    if active.is_cancelled() {
                        return;
                    }
                    model.as_mut().set_error(message("properties_unavailable", &[]));
                    model.set_busy(false);
                }));
            }
        });
    }
}

/// The bits the editor can change, in the order the grid shows them.
const GRID_BITS: [i32; 9] = [8, 7, 6, 5, 4, 3, 2, 1, 0];

/// Why a change is being made, which decides what happens to the special bits.
///
/// The grid and the text field never mention setuid/setgid/sticky, so a change they start
/// keeps them. Only the dedicated control starts [`Saving::ClearSpecial`], and that is the
/// one case where their absence is the request rather than an accident (REQ-META-005).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Saving {
    /// Keep whatever special bits the object has.
    Change,
    /// Drop setuid, setgid and sticky on purpose.
    ClearSpecial,
}

impl qobject::PropertiesModel {
    /// Apply one bit of the nine `rwx` bits (REQ-META-005).
    ///
    /// The new mode is computed here, from the mode the dialog shows, and the special bits
    /// are **kept**: a person clicking a grid did not ask to drop a set-uid bit, and a
    /// `chmod` that silently cleared it would be a second, unrequested change (spec 08
    /// §5.6: a clearing caused by the system must be reported, not done quietly).
    pub fn toggle_permission(mut self: Pin<&mut Self>, shift: i32) {
        let bit = u32::try_from(shift).ok().filter(|bit| GRID_BITS.contains(&(*bit as i32)));
        let Some(bit) = bit else {
            self.as_mut().refuse_change();
            return;
        };
        let mode = *self.mode();
        // The high bit is inside the grid, so the low three are shifted from 0 and the rest
        // from a one that is already there; `1 << bit` is exact for both.
        let flipped = mode ^ (1 << bit);
        self.as_mut().apply_mode_internal(flipped, Saving::Change);
    }

    /// Apply all nine bits at once, from a text field such as `750` (REQ-META-005).
    ///
    /// Four digits are accepted so a value copied from `ls` (`4755`) is understood, but the
    /// special bits in it are **not** applied: a person typing a mode has not thereby asked
    /// to make a file set-uid. The dialog says so, and the dedicated control drops or keeps
    /// them.
    pub fn apply_mode(mut self: Pin<&mut Self>, octal: &QString) {
        let text = octal.to_string();
        match octal_mode_value(&text) {
            Some(value) => self.as_mut().apply_mode_internal(value, Saving::Change),
            None => self.as_mut().set_mode_error(message(codes::PERMISSIONS_INVALID_MODE, &[])),
        }
    }

    /// Drop setuid, setgid and sticky on purpose (REQ-META-005).
    ///
    /// This is the only path that clears a special bit, and it clears all three at once:
    /// a partial "keep set-gid but drop set-uid" control would need its own explanation,
    /// and the spec gives no rule for it.
    pub fn clear_special_bits(mut self: Pin<&mut Self>) {
        let normal = *self.mode() & 0o777;
        self.as_mut().apply_mode_internal(normal, Saving::ClearSpecial);
    }

    /// Apply the structured ACL sent by the editor. The previous entries are the ones
    /// this dialog loaded; the backend refuses the edit if the disk changed since.
    pub fn apply_acl(mut self: Pin<&mut Self>, entries: &QString, default_acl: bool) {
        if *self.busy() || *self.saving() || *self.acl_saving() {
            return;
        }
        if !*self.acl_available() {
            self.as_mut().set_acl_error(message(codes::ACL_UNAVAILABLE, &[]));
            return;
        }
        let kind =
            if default_acl { hics_fm_vfs::AclKind::Default } else { hics_fm_vfs::AclKind::Access };
        if default_acl && *self.kind() != 1 {
            self.as_mut().set_acl_error(message(codes::ACL_INVALID, &[]));
            return;
        }
        let Some(previous) = parse_acl_entries(&if default_acl {
            self.acl_default().to_string()
        } else {
            self.acl_access().to_string()
        }) else {
            self.as_mut().set_acl_error(message(codes::ACL_INVALID, &[]));
            return;
        };
        let Some(new_entries) = parse_acl_entries(&entries.to_string()) else {
            self.as_mut().set_acl_error(message(codes::ACL_INVALID, &[]));
            return;
        };
        let Some(uri) = self.rust().uri.clone() else { return };
        let Some(expected) = self.rust().inspected_identity else { return };
        let Some(runtime) = crate::runtime_handle() else {
            self.as_mut().set_acl_error(message(codes::RUNTIME_UNAVAILABLE, &[]));
            return;
        };
        let Some(generation) = self.rust().generation.checked_add(1) else {
            self.as_mut().set_acl_error(message(codes::ACL_INVALID, &[]));
            return;
        };
        let mut context = OpContext::new(DirGeneration(generation));
        context.deadline = Some(Instant::now() + Duration::from_secs(10));
        self.as_mut().rust_mut().generation = generation;
        self.as_mut().rust_mut().cancellation = context.cancellation.clone();
        let cancellation = context.cancellation.clone();
        let uri_text = self.requested_uri().clone();
        let display = self.display_name().clone();
        self.as_mut().set_acl_error(QString::default());
        self.as_mut().set_acl_saving(true);
        let qt = self.qt_thread();
        runtime.spawn(async move {
            let work = async {
                let engine = crate::operations::engine().await?;
                engine
                    .execute(
                        hics_fm_ops::Mutation::Acl {
                            source: uri,
                            expected,
                            kind,
                            previous,
                            entries: new_entries,
                        },
                        context,
                    )
                    .await
                    .map(|_| ())
            };
            let result = crate::worker::recover_worker("acl", work)
                .await
                .unwrap_or_else(|()| Err(hics_fm_ops::OperationError::Worker("acl".into())));
            crate::delivery(qt.queue(move |mut model| {
                crate::require_gui_thread();
                if cancellation.is_cancelled() || model.rust().generation != generation {
                    return;
                }
                model.as_mut().set_acl_saving(false);
                match result {
                    Ok(()) => model.as_mut().inspect(&uri_text, &display),
                    Err(hics_fm_ops::OperationError::Backend(error)) => {
                        model.as_mut().set_acl_error(describe_acl_error(&error))
                    },
                    Err(hics_fm_ops::OperationError::Uncertain { op, detail }) => {
                        model.as_mut().set_acl_error(message(
                            codes::NAMESPACE_UNCERTAIN,
                            &[&op.to_string(), &detail],
                        ))
                    },
                    Err(hics_fm_ops::OperationError::RecoveryRequired) => model
                        .as_mut()
                        .set_acl_error(message(codes::NAMESPACE_RECOVERY_REQUIRED, &[])),
                    Err(hics_fm_ops::OperationError::Journal(error)) => {
                        model.as_mut().set_acl_error(message(
                            codes::NAMESPACE_JOURNAL_FAILED,
                            &[&error.to_string()],
                        ))
                    },
                    Err(hics_fm_ops::OperationError::Busy) => {
                        model.as_mut().set_acl_error(message(codes::ACL_REFUSED, &[]))
                    },
                    Err(
                        hics_fm_ops::OperationError::Worker(_)
                        | hics_fm_ops::OperationError::WorkerFailure { .. },
                    ) => model.as_mut().set_acl_error(message(codes::ACL_REFUSED, &[])),
                    Err(_) => model.as_mut().set_acl_error(message(codes::ACL_REFUSED, &[])),
                }
            }));
        });
    }

    /// The one place a permission change starts, whichever control asked for it.
    fn apply_mode_internal(mut self: Pin<&mut Self>, requested: u32, intent: Saving) {
        let requested = requested & 0o7777;
        let Some(uri) = self.rust().uri.clone() else { return };
        if *self.busy() || *self.saving() || !*self.mode_editable() {
            return;
        }
        let Some(expected) = self.rust().inspected_identity else { return };
        let current = *self.mode();
        let clears = special_clears(current, requested, intent);
        // A click on a bit that is already in the requested state changes nothing; firing a
        // syscall for it would only move `ctime` and reload the panel for no reason.
        if requested & 0o777 == current & 0o777 && !clears {
            self.as_mut().set_mode_error(QString::default());
            return;
        }
        let Some(runtime) = crate::runtime_handle() else {
            self.as_mut().set_mode_error(message(codes::RUNTIME_UNAVAILABLE, &[]));
            return;
        };
        let Some(generation) = self.rust().generation.checked_add(1) else {
            self.as_mut().refuse_change();
            return;
        };
        let keep_special = !clears;
        let mut context = OpContext::new(DirGeneration(generation));
        context.deadline = Some(Instant::now() + Duration::from_secs(10));
        self.as_mut().rust_mut().generation = generation;
        self.as_mut().rust_mut().cancellation = context.cancellation.clone();
        let cancellation = context.cancellation.clone();
        self.as_mut().set_mode_error(QString::default());
        self.as_mut().set_saving(true);
        let qt = self.qt_thread();
        runtime.spawn(async move {
            let work = async {
                let receipt = crate::operations::engine()
                    .await?
                    .execute(
                        hics_fm_ops::Mutation::Permissions {
                            source: uri,
                            expected,
                            previous: current & 0o7777,
                            mode: requested,
                            keep_special,
                        },
                        context,
                    )
                    .await?;
                let (change, acl) = receipt.permissions.ok_or_else(|| {
                    hics_fm_ops::OperationError::Worker("missing permissions receipt".into())
                })?;
                let extended = acl.is_some();
                let (_, display) = resolve_principals(None, acl).await;
                Ok((change, extended, display))
            };
            let result =
                crate::worker::recover_worker("permissions", work).await.unwrap_or_else(|()| {
                    Err(hics_fm_ops::OperationError::Worker("permissions".into()))
                });
            crate::delivery(qt.queue(move |mut model| {
                crate::require_gui_thread();
                if cancellation.is_cancelled() || model.rust().generation != generation {
                    return;
                }
                model.as_mut().set_saving(false);
                match result {
                    Ok((change, extended, display)) => {
                        model.as_mut().set_acl(QString::from(&display));
                        // Show what the kernel reports, not what was asked for: a set-gid
                        // the caller cannot hold is cleared by the kernel itself.
                        model.as_mut().set_mode(change.applied);
                        model.as_mut().set_special_bits(change.applied & 0o7000 != 0);
                        model.as_mut().set_permissions(QString::from(&format!(
                            "{} ({})",
                            hics_fm_core::symbolic_mode_with_acl(change.applied, extended),
                            hics_fm_core::octal_mode(change.applied)
                        )));
                        model.as_mut().set_mode_error(if change.special_bits_cleared {
                            message(codes::PERMISSIONS_SPECIAL_CLEARED, &[])
                        } else {
                            QString::default()
                        });
                    },
                    Err(hics_fm_ops::OperationError::Backend(error)) => {
                        model.as_mut().set_mode_error(describe_change_error(&error))
                    },
                    Err(hics_fm_ops::OperationError::Uncertain { op, detail }) => {
                        model.as_mut().set_mode_editable(false);
                        model.as_mut().set_mode_error(message(
                            codes::NAMESPACE_UNCERTAIN,
                            &[&op.to_string(), &detail],
                        ));
                    },
                    Err(hics_fm_ops::OperationError::RecoveryRequired) => model
                        .as_mut()
                        .set_mode_error(message(codes::NAMESPACE_RECOVERY_REQUIRED, &[])),
                    Err(hics_fm_ops::OperationError::Journal(error)) => {
                        model.as_mut().set_mode_error(message(
                            codes::NAMESPACE_JOURNAL_FAILED,
                            &[&error.to_string()],
                        ))
                    },
                    Err(_) => model.as_mut().refuse_change(),
                }
            }));
        });
    }

    fn refuse_change(mut self: Pin<&mut Self>) {
        self.as_mut().set_mode_error(message(codes::PERMISSIONS_REFUSED, &[]));
    }
}

/// Whether the requested mode deliberately clears a special bit the object has.
///
/// The grid never sends special bits, so a request that omits them is not by itself a
/// request to clear them. Only [`qobject::PropertiesModel::clear_special_bits`] starts
/// [`Saving::ClearSpecial`], and that is the one case where their absence is the request
/// rather than an accident (REQ-META-005: a person must not lose a set-uid bit by chance).
fn special_clears(current: u32, requested: u32, intent: Saving) -> bool {
    intent == Saving::ClearSpecial && current & 0o7000 != 0 && requested == current & 0o777
}

/// Parse an octal mode a person typed: two to four digits, never more than `0o777`.
fn octal_mode_value(text: &str) -> Option<u32> {
    let trimmed = text.trim();
    if !(2..=4).contains(&trimmed.len()) || trimmed.starts_with('+') {
        return None;
    }
    u32::from_str_radix(trimmed, 8).ok().filter(|value| *value <= 0o777)
}

/// Never expose the backend diagnostic or its URI as a translated properties error.
fn describe_read_error(error: &VfsError) -> QString {
    let code = match error {
        VfsError::NotFound { .. } => "properties_gone",
        VfsError::PermissionDenied { .. } => "properties_denied",
        VfsError::Timeout => "properties_timeout",
        VfsError::Cancelled => codes::OPERATION_CANCELLED,
        VfsError::SourceChanged { .. } => codes::SOURCE_CHANGED,
        VfsError::Io { source, .. } => match source.kind() {
            std::io::ErrorKind::NotFound => "properties_gone",
            std::io::ErrorKind::PermissionDenied => "properties_denied",
            std::io::ErrorKind::TimedOut => "properties_timeout",
            _ => "properties_unavailable",
        },
        _ => "properties_unavailable",
    };
    message(code, &[])
}

mod acl_input;
use acl_input::parse_acl_entries;

fn describe_acl_error(error: &VfsError) -> QString {
    match error {
        VfsError::Unsupported { .. } => message(codes::ACL_UNSUPPORTED, &[]),
        VfsError::PermissionDenied { .. } => message(codes::ACL_PERMISSION, &[]),
        VfsError::InvalidInput(_) => message(codes::ACL_INVALID, &[]),
        VfsError::SourceChanged { .. } | VfsError::NotFound { .. } => {
            message(codes::ACL_CHANGED, &[])
        },
        VfsError::ReadOnly { .. } => message(codes::ACL_READ_ONLY, &[]),
        VfsError::Io { source, .. } if source.raw_os_error() == Some(libc::EROFS) => {
            message(codes::ACL_READ_ONLY, &[])
        },
        VfsError::Cancelled | VfsError::Timeout => message(codes::OPERATION_CANCELLED, &[]),
        _ => message(codes::ACL_REFUSED, &[]),
    }
}

fn describe_change_error(error: &VfsError) -> QString {
    match error {
        VfsError::PermissionDenied { .. } => message(codes::PERMISSIONS_NOT_OWNER, &[]),
        VfsError::ReadOnly { .. } => message(codes::PERMISSIONS_READ_ONLY, &[]),
        VfsError::Io { source, .. } => match source.raw_os_error() {
            Some(libc::EROFS) => message(codes::PERMISSIONS_READ_ONLY, &[]),
            Some(libc::ENXIO) => message(codes::PERMISSIONS_REFUSED, &[]),
            _ => message(codes::PERMISSIONS_REFUSED, &[]),
        },
        VfsError::SourceChanged { .. } | VfsError::NotFound { .. } => {
            message(codes::PERMISSIONS_CHANGED, &[])
        },
        VfsError::Cancelled | VfsError::Timeout => message(codes::OPERATION_CANCELLED, &[]),
        _ => message(codes::PERMISSIONS_REFUSED, &[]),
    }
}

/// The ACL entries as one line each, the way `getfacl` writes them.
///
/// The dialog shows this text verbatim: it is what a person compares against
/// `getfacl` output in a terminal, so it is not translated and keeps the `user:`/`group:`
/// keywords (REQ-META-118). The permissions are the entry's own, before the mask; the
/// kernel applies the mask, so a reader who needs the effective grant sees it in the
/// `mask::` line right below.
fn acl_entries_text(
    entries: &[hics_fm_vfs::AclEntry],
    lookup: impl Fn(bool, u32) -> Option<String>,
) -> String {
    let permission = |bits: u16| {
        [
            if bits & 0o4 != 0 { 'r' } else { '-' },
            if bits & 0o2 != 0 { 'w' } else { '-' },
            if bits & 0o1 != 0 { 'x' } else { '-' },
        ]
        .into_iter()
        .collect::<String>()
    };
    entries
        .iter()
        .map(|entry| {
            let (kind, id) = match entry.tag {
                0x01 => ("user", String::new()),
                0x02 => ("user", acl_id(entry.id, false, &lookup)),
                0x04 => ("group", String::new()),
                0x08 => ("group", acl_id(entry.id, true, &lookup)),
                0x10 => ("mask", String::new()),
                _ => ("other", String::new()),
            };
            if id.is_empty() {
                format!("{kind}::{}", permission(entry.permissions))
            } else {
                format!("{kind}:{id}:{}", permission(entry.permissions))
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn acl_text(
    acl: &hics_fm_vfs::AclSnapshot,
    lookup: impl Fn(bool, u32) -> Option<String>,
) -> String {
    acl_entries_text(&acl.entries, lookup)
}

fn acl_entries_json(
    entries: &[hics_fm_vfs::AclEntry],
    lookup: impl Fn(bool, u32) -> Option<String>,
) -> String {
    let values = entries
        .iter()
        .map(|entry| {
            let group = entry.tag == 0x08;
            let name = if matches!(entry.tag, 0x02 | 0x08) {
                entry.id.and_then(|id| lookup(group, id)).unwrap_or_default()
            } else {
                String::new()
            };
            serde_json::json!({
                "tag": entry.tag,
                "id": entry.id,
                "name": name,
                "permissions": entry.permissions,
            })
        })
        .collect::<Vec<_>>();
    serde_json::Value::Array(values).to_string()
}

async fn resolve_acl(
    access: Option<Vec<hics_fm_vfs::AclEntry>>,
    default: Option<Vec<hics_fm_vfs::AclEntry>>,
) -> (String, String, String, bool) {
    let available = access.is_some();
    let Some(access) = access else {
        return (String::new(), String::new(), String::new(), false);
    };
    let default = default.unwrap_or_default();
    let numeric_access = access.clone();
    let numeric_default = default.clone();
    static SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(4);
    if let Ok(permit) = SLOTS.try_acquire() {
        let worker = tokio::task::spawn_blocking(move || {
            let _permit = permit;
            (
                acl_entries_json(&access, lookup_acl_id),
                acl_entries_json(&default, lookup_acl_id),
                acl_entries_text(&default, lookup_acl_id),
            )
        });
        if let Ok(Ok(values)) = tokio::time::timeout(Duration::from_secs(2), worker).await {
            let (access_json, default_json, default_text) = values;
            return (access_json, default_json, default_text, available);
        }
    }
    (
        acl_entries_json(&numeric_access, |_, _| None),
        acl_entries_json(&numeric_default, |_, _| None),
        acl_entries_text(&numeric_default, |_, _| None),
        available,
    )
}

/// One named ACL entry's identity: the name when NSS knows it, the number otherwise.
///
/// A named entry is the reason a file shows `+` at all, so it has to be readable: a person
/// comparing this with `getfacl` in a terminal sees the same `user:nobody:` spelling, and a
/// deleted user still shows as a number rather than as nothing (REQ-META-006/007/118).
fn acl_id(id: Option<u32>, group: bool, lookup: &impl Fn(bool, u32) -> Option<String>) -> String {
    match id {
        Some(id) => lookup(group, id).unwrap_or_else(|| id.to_string()),
        None => String::new(),
    }
}

/// Resolve an ACL entry's id through the same name service the owner row uses.
fn lookup_acl_id(group: bool, id: u32) -> Option<String> {
    if group { lookup_group(id) } else { lookup_user(id) }
}

fn describe_mime(mime: &str) -> (String, String) {
    let cache = hics_fm_backend_local::MimeCache::shared();
    let description =
        crate::model::qobject::hics_mime_description(&QString::from(mime)).to_string();
    let symbol = cache
        .and_then(|cache| {
            hics_fm_core::symbol_for_mime_with_parents(mime, |parent| cache.parents(parent))
        })
        .unwrap_or_else(|| hics_fm_core::symbol_for(mime, false));
    (description, symbol.to_owned())
}

fn localized_type(uri: &Uri) -> Option<(String, String)> {
    let bytes = uri.local_bytes().rsplit(|b| *b == b'/').next()?;
    let name = hics_fm_core::EntryName::new(bytes.to_vec()).ok()?;
    let cache = hics_fm_backend_local::MimeCache::shared()?;
    let mime = cache.lookup(&name.display_one_line())?;
    Some(describe_mime(&mime))
}

pub(crate) fn sniff_target_for(
    uri: &Uri,
    stat: &hics_fm_vfs::StatxLike,
) -> Option<(Uri, DirEntry)> {
    if stat.kind != EntryKind::File {
        return None;
    }
    let path = uri.local_bytes();
    let split = path.iter().rposition(|byte| *byte == b'/')?;
    let name = path.get(split + 1..)?;
    if name.is_empty() {
        return None;
    }
    let parent_bytes = if split == 0 { b"/".as_slice() } else { path.get(..split)? };
    let parent = Uri::from_absolute_bytes(parent_bytes).ok()?;
    let name = EntryName::new(name.to_vec()).ok()?;
    let mut entry = DirEntry::new(EntryId(0), name, stat.kind);
    entry.size = stat.size;
    entry.modified = stat.mtime;
    entry.local_identity = stat.local_identity;
    Some((parent, entry))
}

fn principal_text(
    ids: Option<(u32, u32)>,
    acl: Option<&hics_fm_vfs::AclSnapshot>,
    lookup: impl Fn(bool, u32) -> Option<String>,
) -> (String, String) {
    let owner = ids
        .map(|(uid, gid)| {
            hics_fm_core::Owner::pair(
                &hics_fm_core::Owner::resolve(uid, |id| lookup(false, id)),
                &hics_fm_core::Owner::resolve(gid, |id| lookup(true, id)),
            )
        })
        .unwrap_or_default();
    (owner, acl.map(|a| acl_text(a, lookup)).unwrap_or_default())
}

async fn resolve_principals(
    ids: Option<(u32, u32)>,
    acl: Option<hics_fm_vfs::AclSnapshot>,
) -> (String, String) {
    // A running NSS call cannot be interrupted. Hold the permit in the worker
    // even after a dialog closes or stops waiting for a remote provider.
    static SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(4);
    if let Ok(permit) = SLOTS.try_acquire() {
        let snapshot = acl.clone();
        let worker = tokio::task::spawn_blocking(move || {
            let _permit = permit;
            principal_text(ids, snapshot.as_ref(), lookup_acl_id)
        });
        if let Ok(Ok(names)) = tokio::time::timeout(Duration::from_secs(2), worker).await {
            return names;
        }
    }
    principal_text(ids, acl.as_ref(), |_, _| None)
}

fn lookup_user(uid: u32) -> Option<String> {
    nix::unistd::User::from_uid(nix::unistd::Uid::from_raw(uid)).ok().flatten().map(|u| u.name)
}

fn lookup_group(gid: u32) -> Option<String> {
    nix::unistd::Group::from_gid(nix::unistd::Gid::from_raw(gid)).ok().flatten().map(|g| g.name)
}

/// Attribute names are byte strings and may contain slashes or embedded newlines.
fn escaped_attribute(raw: &[u8]) -> String {
    let mut out = String::new();
    for piece in raw.utf8_chunks() {
        for c in piece.valid().chars() {
            if c == '\\'
                || c.is_control()
                || hics_fm_core::contains_bidi_controls(c.encode_utf8(&mut [0; 4]))
            {
                out.extend(c.escape_default());
            } else {
                out.push(c);
            }
        }
        for byte in piece.invalid() {
            out.push_str(&format!("\\x{byte:02X}"));
        }
    }
    out
}

fn read_user_fields(uri: &Uri, id: hics_fm_vfs::LocalIdentity) -> Option<serde_json::Value> {
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt, path::Path};
    let cache = crate::qt_profile::current()?.search.cache_root();
    let path = Path::new(OsStr::from_bytes(uri.local_bytes()));
    let mut own = hics_fm_meta::own::inspect(
        &cache.join("hics-fm"),
        path,
        (id.device_major, id.device_minor, id.inode),
    )
    .ok()?;
    if own.get("warnings").and_then(|v| v.as_array()).is_some_and(|fields| !fields.is_empty()) {
        use std::io::Write;
        // Last-resort stderr diagnostic. Do not recurse if the sink is closed.
        writeln!(
            std::io::stderr().lock(),
            "hics-fm: invalid metadata, check rating or custom fields"
        )
        .ok();
    }
    if let (Some(tags), Some(config)) = (
        own.get("values").and_then(|v| v.get("tags")).and_then(|v| v.as_array()),
        crate::view_store::views_path(),
    ) {
        if let Ok(colors) = hics_fm_meta::own::tag_colors(&config.with_file_name("tags.toml"), tags)
        {
            own.as_object_mut()?.insert("tagColors".into(), serde_json::Value::Array(colors));
        }
    }
    Some(own)
}
fn encode_capabilities(
    inspection: &hics_fm_backend_local::CapabilityInspection,
) -> (serde_json::Value, serde_json::Value) {
    use hics_fm_backend_local::CapabilityInspection;
    match inspection {
        CapabilityInspection::Present(caps) => (
            serde_json::json!({
                "permitted":caps.permitted, "inheritable":caps.inheritable,
                "effective":caps.effective, "rootId":caps.root_id
            }),
            serde_json::Value::Null,
        ),
        CapabilityInspection::Absent => (serde_json::Value::Null, serde_json::Value::Null),
        CapabilityInspection::Unsupported => {
            (serde_json::Value::Null, serde_json::json!("unsupported"))
        },
        CapabilityInspection::PermissionDenied => {
            (serde_json::Value::Null, serde_json::json!("denied"))
        },
        CapabilityInspection::Unreadable => {
            (serde_json::Value::Null, serde_json::json!("unreadable"))
        },
        CapabilityInspection::Invalid => (serde_json::Value::Null, serde_json::json!("invalid")),
        _ => (serde_json::Value::Null, serde_json::json!("unreadable")),
    }
}
fn encode_inspection(
    snapshot: &hics_fm_backend_local::FileInspection,
    own: Option<serde_json::Value>,
) -> String {
    let names = snapshot
        .attributes
        .as_ref()
        .map(|list| list.iter().map(|name| escaped_attribute(name)).collect::<Vec<_>>());
    let runs = snapshot.regions.as_ref().map(|list| {
        list.iter()
            .map(|region| {
                serde_json::json!({"hole":region.hole, "offset":region.start.to_string(),
                           "length":(region.end-region.start).to_string()})
            })
            .collect::<Vec<_>>()
    });
    let (capabilities, capability_issue) = encode_capabilities(&snapshot.capabilities);
    serde_json::json!({
        "attributes":names, "own":own,
        "label":snapshot.selinux.as_deref().map(escaped_attribute),
        "capabilities":capabilities,
        "capabilityIssue":capability_issue,
        "flags":snapshot.flags,
        "project":snapshot.project,
        "sharedBlocks":snapshot.shared_blocks,
        "allocated":snapshot.stat.blocks.and_then(|n| n.checked_mul(512)).map(|n| n.to_string()),
        "regions":runs
    })
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    mod count_wiring {

        /// A usable directory link count produces a lower bound ending in `+`; filesystems
        /// without that convention need an exact count instead.
        #[test]
        fn a_directory_reports_a_count_from_its_link_count() -> Result<(), std::io::Error> {
            use std::os::unix::fs::MetadataExt;
            let root = tempfile::tempdir()?;
            std::fs::create_dir(root.path().join("sub-a"))?;
            std::fs::create_dir(root.path().join("sub-b"))?;
            std::fs::write(root.path().join("file.txt"), b"x")?;
            let nlink = u32::try_from(std::fs::metadata(root.path())?.nlink())
                .map_err(|_| std::io::Error::other("link count does not fit"))?;
            let bound = hics_fm_core::EntryCount::from_nlink(nlink);
            if nlink >= 2 {
                let count = bound.ok_or_else(|| std::io::Error::other("missing usable bound"))?;
                // Two subdirectories contribute links; the file contributes none.
                assert_eq!(count.lower(), 2);
                assert_eq!(count.display(), "2+");
            } else {
                // btrfs reports nlink=1 for directories, without a subdirectory estimate.
                assert_eq!(bound, None, "do not fabricate a lower bound");
            }
            let counted =
                std::fs::read_dir(root.path())?.collect::<Result<Vec<_>, _>>()?.len() as u64;
            assert_eq!(counted, 3, "count both subdirectories and the file");
            let exact = hics_fm_core::EntryCount::best(Some(counted), Some(nlink));
            assert_eq!(exact, Some(hics_fm_core::EntryCount::Exact(3)));
            assert_eq!(exact.map(|count| count.display()), Some("3".to_owned()));
            Ok(())
        }
    }

    #[test]
    fn unresolved_principals_fall_back_independently() {
        let ids = Some((21, 42));
        assert_eq!(principal_text(ids, None, |_, _| None).0, "21:42");
        assert_eq!(
            principal_text(ids, None, |group, _| group.then(|| "staff".into())).0,
            "21:staff"
        );
        assert_eq!(
            principal_text(ids, None, |group, _| (!group).then(|| "user".into())).0,
            "user:42"
        );
    }

    #[test]
    fn capability_states_retain_their_distinct_reason_in_validation_json() {
        use hics_fm_backend_local::{CapabilityInspection, CapabilitySet};
        let present = CapabilitySet {
            permitted: vec!["cap_setuid"],
            inheritable: vec!["cap_dac_read_search"],
            effective: true,
            root_id: Some(1000),
        };
        let (encoded, issue) = encode_capabilities(&CapabilityInspection::Present(present));
        assert_eq!(encoded["permitted"], serde_json::json!(["cap_setuid"]), "permitted set");
        assert_eq!(
            encoded["inheritable"],
            serde_json::json!(["cap_dac_read_search"]),
            "inheritable set"
        );
        assert_eq!(encoded["effective"], serde_json::json!(true), "effective flag");
        assert_eq!(encoded["rootId"], serde_json::json!(1000), "root id");
        assert!(issue.is_null(), "present capabilities must not carry an issue");
        for (state, expected) in [
            (CapabilityInspection::Absent, serde_json::Value::Null),
            (CapabilityInspection::Unsupported, serde_json::json!("unsupported")),
            (CapabilityInspection::PermissionDenied, serde_json::json!("denied")),
            (CapabilityInspection::Unreadable, serde_json::json!("unreadable")),
            (CapabilityInspection::Invalid, serde_json::json!("invalid")),
        ] {
            let (encoded, issue) = encode_capabilities(&state);
            assert!(encoded.is_null(), "capability payload must stay empty for {state:?}");
            assert_eq!(issue, expected, "issue category for {state:?}");
        }
    }

    #[test]
    fn xattr_names_escape_control_bytes_and_distinguish_literal_backslashes() {
        assert_eq!(escaped_attribute(b"user.\xff"), r"user.\xFF");
        assert_eq!(escaped_attribute(br"user.\xFF"), r"user.\\xFF");
        assert_eq!(escaped_attribute("user.я/\n".as_bytes()), r"user.я/\n");
        assert_eq!(escaped_attribute("user.\u{202e}".as_bytes()), r"user.\u{202e}");
    }

    #[test]
    fn acl_error_causes_keep_their_distinct_localized_messages()
    -> Result<(), Box<dyn std::error::Error>> {
        let uri = hics_fm_core::Uri::parse("file:///var/tmp/x")?;
        let unsupported = VfsError::Unsupported { op: "set_acl", scheme: "file" };
        let denied = VfsError::PermissionDenied { uri: uri.clone() };
        let invalid = VfsError::InvalidInput("bad acl".into());
        let changed = VfsError::SourceChanged { uri: uri.clone() };
        let read_only = VfsError::from_io(std::io::Error::from_raw_os_error(libc::EROFS), &uri);
        assert_eq!(describe_acl_error(&unsupported), message(codes::ACL_UNSUPPORTED, &[]));
        assert_eq!(describe_acl_error(&denied), message(codes::ACL_PERMISSION, &[]));
        assert_eq!(describe_acl_error(&invalid), message(codes::ACL_INVALID, &[]));
        assert_eq!(describe_acl_error(&changed), message(codes::ACL_CHANGED, &[]));
        assert_eq!(describe_acl_error(&read_only), message(codes::ACL_READ_ONLY, &[]));
        assert_eq!(
            describe_acl_error(&VfsError::Cancelled),
            message(codes::OPERATION_CANCELLED, &[])
        );
        Ok(())
    }
}
