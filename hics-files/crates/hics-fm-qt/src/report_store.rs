//! User-requested atomic export of the latest copy report, separate from the undo journal.
use serde_json::Value;
use std::{
    fs::{self, DirBuilder, File},
    io::{self, BufWriter, Read, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
};
const MAX_BYTES: usize = 64 * 1024 * 1024;
/// Publication can succeed even if directory durability cannot be confirmed.
pub(crate) struct Saved {
    pub path: PathBuf,
    pub durability_warning: Option<String>,
}
struct Limited<'a, W> {
    cancelled: &'a dyn Fn() -> bool,
    writer: W,
    remaining: usize,
}
/// A validated diagnostic snapshot; never an operation/replay capability.
pub(crate) struct Loaded {
    pub report: Value,
    pub summary: String,
    pub path: PathBuf,
}
impl<W: Write> Write for Limited<'_, W> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        checkpoint(self.cancelled)?;
        if bytes.len() > self.remaining {
            return Err(io::Error::other(crate::model::message("report_limit", &[]).to_string()));
        }
        let written = self.writer.write(bytes)?;
        self.remaining -= written;
        Ok(written)
    }
    fn flush(&mut self) -> io::Result<()> {
        checkpoint(self.cancelled)?;
        self.writer.flush()
    }
}
fn checkpoint(cancelled: &dyn Fn() -> bool) -> io::Result<()> {
    if cancelled() {
        // Interrupted would make write_all retry an already cancelled request.
        return Err(io::Error::other(
            crate::model::message("operation_cancelled", &[]).to_string(),
        ));
    }
    Ok(())
}

#[cfg(test)]
pub(crate) fn save(report: &Value, directory: &Path) -> io::Result<Saved> {
    save_until(report, directory, &|| false)
}

pub(crate) fn save_until(
    report: &Value,
    directory: &Path,
    cancelled: &dyn Fn() -> bool,
) -> io::Result<Saved> {
    publish(report, directory, cancelled, false)
}

pub(crate) fn save_name_map(
    report: &Value,
    directory: &Path,
    cancelled: &dyn Fn() -> bool,
) -> io::Result<Saved> {
    publish(report, directory, cancelled, true)
}

fn publish(
    report: &Value,
    directory: &Path,
    cancelled: &dyn Fn() -> bool,
    name_map: bool,
) -> io::Result<Saved> {
    checkpoint(cancelled)?;
    match DirBuilder::new().recursive(true).mode(0o700).create(directory) {
        Ok(()) => {},
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {},
        Err(error) => return Err(error),
    }
    checkpoint(cancelled)?;
    let metadata = fs::symlink_metadata(directory)?;
    if !metadata.is_dir()
        || metadata.file_type().is_symlink()
        || metadata.permissions().mode() & 0o077 != 0
    {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            crate::model::message("report_private", &[]).to_string(),
        ));
    }
    checkpoint(cancelled)?;
    let mut temporary = tempfile::NamedTempFile::new_in(directory)?;
    {
        let mut writer = BufWriter::with_capacity(
            64 * 1024,
            Limited { writer: temporary.as_file_mut(), remaining: MAX_BYTES, cancelled },
        );
        serde_json::to_writer_pretty(&mut writer, report).map_err(io::Error::other)?;
        writer.write_all(b"\n")?;
        writer.flush()?;
    }
    checkpoint(cancelled)?;
    temporary.as_file().sync_all()?;
    let path =
        directory.join(if name_map { "last-name-map.json" } else { "last-copy-report.json" });
    // After publication report the actual durability result even if cancellation arrives.
    checkpoint(cancelled)?;
    temporary.persist(&path).map_err(|error| error.error)?;
    let durability_warning =
        File::open(directory).and_then(|file| file.sync_all()).err().map(|error| error.to_string());
    Ok(Saved { path, durability_warning })
}
fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}
#[cfg(test)]
pub(crate) fn load(directory: &Path) -> io::Result<Option<Loaded>> {
    load_until(directory, &|| false)
}

struct CheckedReader<'a> {
    file: io::Take<File>,
    stopped: bool,
    cancelled: &'a dyn Fn() -> bool,
}

impl Read for CheckedReader<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        // A decoder may read again while locating an error. Cancellation is
        // terminal for this load, even if the callback is an edge trigger.
        self.stopped = self.stopped || (self.cancelled)();
        checkpoint(&|| self.stopped)?;
        self.file.read(buf)
    }
}

/// Open a private direct directory and its fixed leaf without following leaf symlinks.
/// O_NONBLOCK prevents a replaced FIFO from blocking before metadata validation.
pub(crate) fn load_until(
    directory: &Path,
    cancelled: &dyn Fn() -> bool,
) -> io::Result<Option<Loaded>> {
    checkpoint(cancelled)?;
    let dir = match fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(directory)
    {
        Ok(dir) => dir,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    // SAFETY: geteuid has no arguments or ownership requirements.
    let uid = hics_fm_backend_local::linux::effective_uid();
    let metadata = dir.metadata()?;
    if metadata.uid() != uid || metadata.permissions().mode() & 0o077 != 0 {
        return Err(invalid(&crate::model::message("report_owner", &[]).to_string()));
    }
    checkpoint(cancelled)?;
    let file = match hics_fm_backend_local::linux::open_report(&dir, c"last-copy-report.json") {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.uid() != uid || metadata.permissions().mode() & 0o077 != 0 {
        return Err(invalid(&crate::model::message("report_file", &[]).to_string()));
    }
    if metadata.len() > MAX_BYTES as u64 {
        return Err(invalid(&crate::model::message("report_size", &[]).to_string()));
    }
    let mut input =
        CheckedReader { file: file.take(MAX_BYTES as u64 + 1), stopped: false, cancelled };
    let reader = io::BufReader::with_capacity(64 * 1024, &mut input);
    let report: Value = serde_json::from_reader(reader).map_err(io::Error::other)?;
    if input.file.limit() == 0 {
        return Err(invalid(&crate::model::message("report_size", &[]).to_string()));
    }
    checkpoint(cancelled)?;
    let summary = validate_until(&report, cancelled)?;
    checkpoint(cancelled)?;
    Ok(Some(Loaded { report, summary, path: directory.join("last-copy-report.json") }))
}
#[cfg(test)]
fn validate(report: &Value) -> io::Result<String> {
    validate_until(report, &|| false)
}
fn validate_until(report: &Value, cancelled: &dyn Fn() -> bool) -> io::Result<String> {
    use hics_fm_core::Uri;
    use std::collections::HashSet;
    if report.get("format").and_then(Value::as_str) != Some("hics-copy-report")
        || report.get("version").and_then(|v| v.as_u64()) != Some(1)
        || report.get("resultsComplete").and_then(Value::as_bool) != Some(true)
    {
        return Err(invalid(&crate::model::message("report_format", &[]).to_string()));
    }
    let requested = report.get("requestedSources").and_then(|v| v.as_array()).ok_or_else(|| {
        invalid(&crate::model::message("report_sources_missing", &[]).to_string())
    })?;
    let rows = report.get("results").and_then(|v| v.as_array()).ok_or_else(|| {
        invalid(&crate::model::message("report_results_missing", &[]).to_string())
    })?;
    if requested.len() > 10_000 || rows.len() > requested.len() {
        return Err(invalid(&crate::model::message("report_entries", &[]).to_string()));
    }
    let canonical = |value: &Value| -> io::Result<String> {
        let text = value
            .as_str()
            .ok_or_else(|| invalid(&crate::model::message("report_uri_type", &[]).to_string()))?;
        let uri = Uri::parse(text)
            .map_err(|_| invalid(&crate::model::message("report_uri", &[]).to_string()))?;
        if text != uri.as_str() {
            return Err(invalid(&crate::model::message("report_canonical", &[]).to_string()));
        }
        Ok(text.to_owned())
    };
    let mut sources = HashSet::new();
    for source in requested {
        checkpoint(cancelled)?;
        if !sources.insert(canonical(source)?) {
            return Err(invalid(&crate::model::message("report_duplicate", &[]).to_string()));
        }
    }
    let mut processed = HashSet::new();
    let (mut copied, mut failed, mut warnings) = (0_u64, 0_u64, 0_u64);
    let mut skipped = 0_u64;
    let mut unconfirmed = false;
    let mut step_count = 0_usize;
    for row in rows {
        checkpoint(cancelled)?;
        let uri = canonical(row.get("uri").unwrap_or(&Value::Null))?;
        if !sources.contains(&uri) || !processed.insert(uri) {
            return Err(invalid(&crate::model::message("report_mismatch", &[]).to_string()));
        }
        for key in ["name", "detail"] {
            if !row.get(key).is_some_and(Value::is_string) {
                return Err(invalid(&crate::model::message("report_text", &[]).to_string()));
            }
        }
        match row.get("status").and_then(|v| v.as_str()) {
            Some("ok") => copied += 1,
            Some("warning") => {
                copied += 1;
                warnings += 1;
            },
            Some("error") => failed += 1,
            Some("skipped") => {
                failed += 1;
                skipped += 1;
            },
            Some("cancelled") => {},
            _ => return Err(invalid(&crate::model::message("report_outcome", &[]).to_string())),
        }
        if let Some(target) = row.get("targetUri") {
            canonical(target)?;
        }
        for key in ["operationId", "logicalBytes"] {
            if let Some(value) = row.get(key) {
                let text = value.as_str().ok_or_else(|| {
                    invalid(&crate::model::message("report_operation", &[]).to_string())
                })?;
                if key == "logicalBytes" && text.parse::<u64>().is_err() {
                    return Err(invalid(&crate::model::message("report_bytes", &[]).to_string()));
                }
            }
        }
        if row.get("dataBytes").is_some() || row.get("holeBytes").is_some() {
            let count = |key: &str| row.get(key)?.as_str()?.parse::<u64>().ok();
            let total = count("dataBytes").and_then(|n| n.checked_add(count("holeBytes")?));
            if total.is_none() || total != count("logicalBytes") {
                return Err(invalid(&crate::model::message("report_bytes", &[]).to_string()));
            }
        }
        if row.get("nfsInDetail").is_some_and(|v| !v.is_boolean()) {
            return Err(invalid(&crate::model::message("report_warnings", &[]).to_string()));
        }
        unconfirmed |= row.get("uncertain").and_then(Value::as_bool) == Some(true);
        if row.get("uncertain").is_some_and(|v| !v.is_boolean()) {
            return Err(invalid(&crate::model::message("report_uncertain", &[]).to_string()));
        }
        if let Some(steps) = row.get("completedSteps") {
            let steps = steps
                .as_array()
                .ok_or_else(|| invalid(&crate::model::message("report_steps", &[]).to_string()))?;
            step_count = step_count.checked_add(steps.len()).ok_or_else(|| {
                invalid(&crate::model::message("report_many_steps", &[]).to_string())
            })?;
            if step_count > 200_000 {
                return Err(invalid(&crate::model::message("report_many_steps", &[]).to_string()));
            }
            for step in steps {
                checkpoint(cancelled)?;
                canonical(step.get("targetUri").unwrap_or(&Value::Null))?;
                let id = step.get("operationId").and_then(|v| v.as_str()).ok_or_else(|| {
                    invalid(&crate::model::message("report_missing_id", &[]).to_string())
                })?;
                if id.len() != 26
                    || !id.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
                {
                    return Err(invalid(&crate::model::message("report_step_id", &[]).to_string()));
                }
            }
        }
        if let Some(flags) = row.get("metadataWarnings") {
            // Reports saved before ownership warnings existed omit the optional
            // fields. Their absence means false; if present, each must be boolean.
            if !flags.is_object()
                || ["xattrsUnsupported", "selinuxDenied", "capabilitiesDenied"]
                    .iter()
                    .any(|key| !flags.get(*key).is_some_and(Value::is_boolean))
                || ["ownerDenied", "specialBitsCleared", "nfsServerDenied"]
                    .iter()
                    .filter_map(|key| flags.get(*key))
                    .any(|value| !value.is_boolean())
            {
                return Err(invalid(&crate::model::message("report_warnings", &[]).to_string()));
            }
        }
    }
    let summary = report
        .get("summary")
        .ok_or_else(|| invalid(&crate::model::message("report_incomplete", &[]).to_string()))?;
    for (key, expected) in [
        ("total", requested.len() as u64),
        ("processed", rows.len() as u64),
        ("copied", copied),
        ("failed", failed),
        ("warnings", warnings),
        ("unprocessed", (requested.len() - rows.len()) as u64),
    ] {
        if summary.get(key).and_then(Value::as_u64) != Some(expected) {
            return Err(invalid(&crate::model::message("report_counters", &[]).to_string()));
        }
    }
    // Older v1 reports predate the split. New skipped rows require both counters.
    for (key, expected) in [("skipped", skipped), ("errors", failed - skipped)] {
        if (skipped > 0 || summary.get(key).is_some())
            && summary.get(key).and_then(Value::as_u64) != Some(expected)
        {
            return Err(invalid(&crate::model::message("report_counters", &[]).to_string()));
        }
    }
    if !matches!(summary.get("phase").and_then(|v| v.as_u64()), Some(3..=5))
        || !summary.get("error").is_some_and(|v| v.is_string())
    {
        return Err(invalid(&crate::model::message("report_incomplete", &[]).to_string()));
    }
    // Bound GUI transport separately from the preserved diagnostic archive.
    let error = summary
        .get("error")
        .and_then(Value::as_str)
        .ok_or_else(|| invalid(&crate::model::message("report_reason", &[]).to_string()))?;
    let truncated = error.chars().nth(4096).is_some();
    let mut visible_error: String = error.chars().take(4096).collect();
    if truncated {
        visible_error = crate::model::message("report_truncated", &[&visible_error]).to_string();
    }
    Ok(serde_json::json!({"unconfirmed":unconfirmed,"phase":summary["phase"],"total":requested.len(),"processed":rows.len(),
        "copied":copied,"failed":failed,"skipped":skipped,"errors":failed-skipped,"warnings":warnings,"error":visible_error,"errorTruncated":truncated})
    .to_string())
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn valid_report() -> Value {
        json!({"format":"hics-copy-report","version":1,"resultsComplete":true,
            "requestedSources":["file:///source/raw-%FF%0A","file:///source/cancelled","file:///source/unprocessed"],
            "results":[{"uri":"file:///source/raw-%FF%0A","name":"raw-\\xFF\\n","detail":"reason\nfull",
                "status":"warning","targetUri":"file:///target/raw-%FF%0A","operationId":"op1","logicalBytes":"123",
                "metadataWarnings":{"xattrsUnsupported":true,"selinuxDenied":false,"capabilitiesDenied":false,"ownerDenied":false,"specialBitsCleared":false}},
                {"uri":"file:///source/cancelled","name":"cancelled","detail":"cancelled","status":"cancelled"}],
            "summary":{"phase":4,"total":3,"processed":2,"copied":1,"failed":0,"warnings":1,"unprocessed":1,"error":"cancelled"}})
    }
    #[test]
    fn report_reconstructs_unconfirmed_outcome_from_rows() -> io::Result<()> {
        let mut report = valid_report();
        report["results"][1]["status"] = json!("error");
        report["summary"]["failed"] = json!(1);
        report["results"][1]["uncertain"] = json!(true);
        let summary: Value = serde_json::from_str(&validate(&report)?)?;
        assert_eq!(summary["unconfirmed"], true, "retain unconfirmed outcome after reload");
        report["results"][1]["uncertain"] = json!(false);
        let summary: Value = serde_json::from_str(&validate(&report)?)?;
        assert_eq!(summary["unconfirmed"], false, "an ordinary error has a known result");
        Ok(())
    }
    #[test]
    fn report_distinguishes_skips_from_errors() -> io::Result<()> {
        let mut report = valid_report();
        report["results"][1]["status"] = json!("skipped");
        report["summary"]["failed"] = json!(1);
        report["summary"]["errors"] = json!(0);
        report["summary"]["skipped"] = json!(1);
        let summary: Value = serde_json::from_str(&validate(&report)?)?;
        assert_eq!(summary["skipped"], 1, "preserve explicit skips");
        assert_eq!(summary["errors"], 0, "a skip is not a transfer error");
        for key in ["failed", "errors", "skipped"] {
            let mut damaged = report.clone();
            damaged["summary"][key] = json!(2);
            assert!(validate(&damaged).is_err(), "reject inconsistent {key}");
            damaged["summary"][key] = Value::Null;
            assert!(validate(&damaged).is_err(), "reject missing {key}");
        }
        Ok(())
    }

    #[test]
    fn report_reader_retry_after_cancellation_cannot_advance_file() -> io::Result<()> {
        use std::{cell::Cell, io::Seek};
        let mut file = tempfile::tempfile()?;
        file.write_all(b"firstsecond")?;
        file.rewind()?;
        let checks = Cell::new(0);
        let cancelled = || {
            checks.set(checks.get() + 1);
            checks.get() == 2
        };
        let mut reader =
            CheckedReader { file: file.take(11), stopped: false, cancelled: &cancelled };
        let mut bytes = [0; 5];
        reader.read_exact(&mut bytes)?;
        assert_eq!(&bytes, b"first");
        for attempt in 1..=2 {
            let result = reader.read(&mut bytes);
            assert_eq!(
                reader.file.get_mut().stream_position()?,
                5,
                "advanced on attempt {attempt}"
            );
            assert_eq!(reader.file.limit(), 6);
            assert_eq!(&bytes, b"first");
            assert!(result.is_err(), "cancelled read succeeded on attempt {attempt}");
        }
        assert_eq!(checks.get(), 2);
        Ok(())
    }
    #[test]
    fn report_load_cancellation_stops_read_validation_and_allows_retry()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let directory = root.path().join("reports");
        let mut report = valid_report();
        report["padding"] = json!("x".repeat(150_000));
        let saved = save(&report, &directory)?;
        let bytes = fs::read(&saved.path)?;
        let count = std::cell::Cell::new(0);
        let hit = |stop| {
            count.set(count.get() + 1);
            count.get() == stop
        };
        let loaded = load_until(&directory, &|| hit(0))?.ok_or("missing")?;
        assert_eq!(loaded.report, report);
        let total = count.get();
        assert!(total >= 13, "missing block or row checkpoints");
        for stop in 1..=total {
            count.set(0);
            assert!(load_until(&directory, &|| hit(stop)).is_err(), "published at step {stop}");
            assert_eq!(count.get(), stop, "continued after cancellation");
        }
        assert_eq!(fs::read(saved.path)?, bytes);
        assert_eq!(load(&directory)?.ok_or("missing retry")?.report, report);
        Ok(())
    }

    #[test]
    fn load_roundtrip_preserves_raw_records_and_sanitizes_summary()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let directory = root.path().join("reports");
        assert!(load(&directory)?.is_none(), "empty report store returned an archive");
        let report = valid_report();
        let saved = save(&report, &directory)?;
        let loaded = load(&directory)?.ok_or("missing")?;
        assert_eq!(loaded.report, report);
        assert_eq!(loaded.path, saved.path);
        let summary: Value = serde_json::from_str(&loaded.summary)?;
        assert_eq!(summary["total"], 3);
        assert_eq!(summary["warnings"], 1);
        assert!(summary.get("rows").is_none(), "summary leaked detailed rows");
        Ok(())
    }
    #[test]
    fn old_warning_rows_without_new_categories_still_validate()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut report = valid_report();
        let warnings = report["results"][0]["metadataWarnings"]
            .as_object_mut()
            .ok_or("missing metadataWarnings fixture")?;
        warnings.remove("ownerDenied");
        warnings.remove("specialBitsCleared");
        validate(&report)?;
        Ok(())
    }
    #[test]
    fn loaded_summary_transport_is_bounded_without_changing_archived_reason()
    -> Result<(), Box<dyn std::error::Error>> {
        for text in ["\0".repeat(20_000), "Ё🙂".repeat(20_000)] {
            let mut report = valid_report();
            report["summary"]["error"] = json!(text);
            let encoded = validate(&report)?;
            assert!(encoded.len() < 30 * 1024, "summary exceeded 30 KiB: {} bytes", encoded.len());
            let summary: Value = serde_json::from_str(&encoded)?;
            assert_eq!(summary["errorTruncated"], true);
            let visible = summary.get("error").and_then(|v| v.as_str()).ok_or("error")?;
            assert!(
                visible.starts_with(&text.chars().take(4096).collect::<String>()),
                "summary lost first 4096 characters"
            );
            assert_eq!(
                visible,
                crate::model::message(
                    "report_truncated",
                    &[&text.chars().take(4096).collect::<String>()]
                )
                .to_string(),
                "truncation must preserve the prefix and include the localized JSON notice"
            );
            assert_eq!(report["summary"]["error"], text);
        }
        let mut report = valid_report();
        report["summary"]["error"] = json!("a".repeat(4096));
        let summary: Value = serde_json::from_str(&validate(&report)?)?;
        assert_eq!(summary["errorTruncated"], false);
        assert_eq!(summary["error"], report["summary"]["error"]);
        Ok(())
    }
    #[test]
    fn extent_totals_must_be_complete_and_match_the_logical_size() {
        let mut report = valid_report();
        assert!(validate(&report).is_ok(), "legacy report without extent counts");
        report["results"][0]["holeBytes"] = json!("23");
        assert!(validate(&report).is_err(), "missing data count");
        report["results"][0]["dataBytes"] = json!("100");
        assert!(validate(&report).is_ok(), "100 bytes plus 23 skipped bytes");
        for bad in ["101", "-1", "18446744073709551615"] {
            report["results"][0]["dataBytes"] = json!(bad);
            assert!(validate(&report).is_err(), "invalid extent value {bad}");
        }
    }

    #[test]
    fn damaged_or_inconsistent_archives_are_rejected_without_rewriting()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let directory = root.path().join("reports");
        for (pointer, value) in [
            ("/version", json!(2)),
            ("/resultsComplete", json!(false)),
            ("/summary/phase", json!(2)),
            ("/summary/processed", json!(1)),
            ("/summary/copied", json!(0)),
            ("/summary/error", json!(null)),
            ("/results/0/status", json!("unknown")),
            ("/results/0/name", json!(false)),
            ("/results/0/targetUri", json!("file:///bad-%ff")),
            ("/results/0/logicalBytes", json!("-1")),
            ("/results/0/metadataWarnings/selinuxDenied", json!("false")),
            ("/requestedSources/2", json!("file:///source/cancelled")),
            ("/results/1/uri", json!("file:///outside")),
        ] {
            let mut report = valid_report();
            *report.pointer_mut(pointer).ok_or("pointer")? = value;
            let saved = save(&report, &directory)?;
            let before = fs::read(&saved.path)?;
            assert!(load(&directory).is_err(), "{pointer}");
            assert_eq!(fs::read(saved.path)?, before);
        }
        let saved = save(&valid_report(), &directory)?;
        fs::write(&saved.path, b"{broken")?;
        assert!(load(&directory).is_err(), "damaged report accepted");
        assert_eq!(fs::read(saved.path)?, b"{broken");
        Ok(())
    }
    #[test]
    fn unsafe_files_and_size_are_refused_without_following_or_waiting()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let directory = root.path().join("reports");
        let saved = save(&valid_report(), &directory)?;
        fs::set_permissions(&saved.path, fs::Permissions::from_mode(0o644))?;
        assert!(load(&directory).is_err(), "read report file with unsafe mode 0644");
        fs::set_permissions(&saved.path, fs::Permissions::from_mode(0o600))?;
        fs::set_permissions(&directory, fs::Permissions::from_mode(0o755))?;
        assert!(load(&directory).is_err(), "read report inside directory with unsafe mode 0755");
        fs::set_permissions(&directory, fs::Permissions::from_mode(0o700))?;
        let linked_dir = root.path().join("link");
        std::os::unix::fs::symlink(&directory, &linked_dir)?;
        assert!(load(&linked_dir).is_err(), "linked report directory followed");
        fs::remove_file(&saved.path)?;
        let sentinel = root.path().join("sentinel");
        fs::write(&sentinel, b"preserve")?;
        std::os::unix::fs::symlink(&sentinel, &saved.path)?;
        assert!(load(&directory).is_err(), "followed symlink at report path to {sentinel:?}");
        assert_eq!(fs::read(&sentinel)?, b"preserve");
        fs::remove_file(&saved.path)?;
        use std::os::unix::ffi::OsStrExt;
        let path = std::ffi::CString::new(saved.path.as_os_str().as_bytes())?;
        rustix::fs::mkfifoat(
            rustix::fs::CWD,
            path.as_c_str(),
            rustix::fs::Mode::from_bits_retain(0o600),
        )
        .map_err(io::Error::from)?;
        assert!(load(&directory).is_err(), "report loader accepted FIFO");
        fs::remove_file(&saved.path)?;
        let oversized = File::create(&saved.path)?;
        oversized.set_permissions(fs::Permissions::from_mode(0o600))?;
        oversized.set_len(MAX_BYTES as u64 + 1)?;
        assert!(load(&directory).is_err(), "archived report over {MAX_BYTES} bytes accepted");
        assert_eq!(fs::metadata(saved.path)?.len(), MAX_BYTES as u64 + 1);
        Ok(())
    }
    #[test]
    fn all_records_survive_and_export_replaces_only_application_report()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let directory = root.path().join("reports");
        let results: Vec<_> = (0..500)
            .map(|i| json!({"uri":format!("file:///source/{i}"),"detail":"line\nraw \\xff"}))
            .collect();
        let report = json!({"version":1,"results":results});
        let saved = save(&report, &directory)?;
        assert!(
            saved.durability_warning.is_none(),
            "clean report save returned a durability warning"
        );
        assert_eq!(serde_json::from_slice::<Value>(&fs::read(&saved.path)?)?, report);
        assert_eq!(fs::metadata(&saved.path)?.permissions().mode() & 0o777, 0o600);
        let sentinel = root.path().join("sentinel");
        fs::write(&sentinel, b"keep")?;
        fs::remove_file(&saved.path)?;
        std::os::unix::fs::symlink(&sentinel, &saved.path)?;
        save(&json!({"new":true}), &directory)?;
        assert_eq!(fs::read(sentinel)?, b"keep");
        assert!(
            !fs::symlink_metadata(saved.path)?.file_type().is_symlink(),
            "saved report is still a symlink"
        );
        assert_eq!(fs::read_dir(directory)?.count(), 1);
        Ok(())
    }
    #[test]
    fn report_export_cancellation_preserves_previous_snapshot()
    -> Result<(), Box<dyn std::error::Error>> {
        use std::cell::Cell;

        let root = tempfile::tempdir()?;
        let directory = root.path().join("reports");
        let saved = save(&json!({"old":true}), &directory)?;
        let before = fs::read(&saved.path)?;
        let report = json!({"new":"x".repeat(128 * 1024)});
        let checks = Cell::new(0);
        let reference = root.path().join("reference");
        save_until(&report, &reference, &|| {
            checks.set(checks.get() + 1);
            false
        })?;
        let total = checks.get();
        assert!(total >= 6, "missing export checkpoints: {total}");
        for stop in 1..=total {
            checks.set(0);
            let result = save_until(&report, &directory, &|| {
                checks.set(checks.get() + 1);
                checks.get() >= stop
            });
            assert!(result.is_err(), "published at cancellation checkpoint {stop}");
            assert_eq!(fs::read(&saved.path)?, before);
            assert_eq!(fs::read_dir(&directory)?.count(), 1);
        }
        save(&report, &directory)?;
        assert_eq!(serde_json::from_slice::<Value>(&fs::read(saved.path)?)?, report);
        Ok(())
    }

    #[test]
    fn unsafe_directory_and_failed_budget_never_replace_previous_report()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let directory = root.path().join("reports");
        let first = save(&json!({"old":true}), &directory)?;
        let before = fs::read(&first.path)?;
        let oversized = Value::String("x".repeat(MAX_BYTES));
        assert!(save(&oversized, &directory).is_err(), "oversized report accepted for storage");
        assert_eq!(fs::read(&first.path)?, before);
        assert_eq!(fs::read_dir(&directory)?.count(), 1);
        fs::set_permissions(&directory, fs::Permissions::from_mode(0o755))?;
        assert!(save(&json!(null), &directory).is_err(), "null report accepted by unsafe store");
        fs::set_permissions(&directory, fs::Permissions::from_mode(0o700))?;
        let link = root.path().join("linked");
        std::os::unix::fs::symlink(&directory, &link)?;
        assert!(save(&json!(null), &link).is_err(), "save followed symlink directory");
        assert_eq!(fs::read(first.path)?, before);
        Ok(())
    }
}
