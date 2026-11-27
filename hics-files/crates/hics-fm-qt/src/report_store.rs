//! User-requested atomic export of the latest copy report, separate from the undo journal.
use serde_json::Value;
use std::{
    fs::{self, DirBuilder, File},
    io::{self, BufWriter, Read, Write},
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt},
    },
    path::{Path, PathBuf},
};
const MAX_BYTES: usize = 64 * 1024 * 1024;
/// Publication can succeed even if directory durability cannot be confirmed.
pub(crate) struct Saved {
    pub path: PathBuf,
    pub durability_warning: Option<String>,
}
struct Limited<W> {
    writer: W,
    remaining: usize,
}
impl<W: Write> Write for Limited<W> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() > self.remaining {
            return Err(io::Error::other(
                "Отчёт превышает лимит 64 МиБ; предыдущий файл не изменён.",
            ));
        }
        let written = self.writer.write(bytes)?;
        self.remaining -= written;
        Ok(written)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.writer.flush()
    }
}
pub(crate) fn save(report: &Value, directory: &Path) -> io::Result<Saved> {
    match DirBuilder::new().recursive(true).mode(0o700).create(directory) {
        Ok(()) => {},
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {},
        Err(error) => return Err(error),
    }
    let metadata = fs::symlink_metadata(directory)?;
    if !metadata.is_dir()
        || metadata.file_type().is_symlink()
        || metadata.permissions().mode() & 0o077 != 0
    {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Каталог отчётов должен быть приватным обычным каталогом, а не ссылкой. Существующий файл не изменён.",
        ));
    }
    let mut temporary = tempfile::NamedTempFile::new_in(directory)?;
    {
        let mut writer = Limited {
            writer: BufWriter::with_capacity(64 * 1024, temporary.as_file_mut()),
            remaining: MAX_BYTES,
        };
        serde_json::to_writer_pretty(&mut writer, report).map_err(io::Error::other)?;
        writer.write_all(b"\n")?;
        writer.flush()?;
    }
    temporary.as_file().sync_all()?;
    let path = directory.join("last-copy-report.json");
    temporary.persist(&path).map_err(|error| error.error)?;
    let durability_warning =
        File::open(directory).and_then(|file| file.sync_all()).err().map(|error| error.to_string());
    Ok(Saved { path, durability_warning })
}
/// A validated diagnostic snapshot; never an operation/replay capability.
pub(crate) struct Loaded {
    pub report: Value,
    pub summary: String,
    pub path: PathBuf,
}
fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}
/// Open a private direct directory and its fixed leaf without following leaf symlinks.
/// O_NONBLOCK prevents a replaced FIFO from blocking before metadata validation.
pub(crate) fn load(directory: &Path) -> io::Result<Option<Loaded>> {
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
    let uid = unsafe { libc::geteuid() };
    let metadata = dir.metadata()?;
    if metadata.uid() != uid || metadata.permissions().mode() & 0o077 != 0 {
        return Err(invalid(
            "Каталог сохранённого отчёта должен принадлежать пользователю и быть приватным.",
        ));
    }
    // SAFETY: dir owns a live directory fd; the fixed NUL-terminated name is not user input.
    let fd = unsafe {
        libc::openat(
            dir.as_raw_fd(),
            c"last-copy-report.json".as_ptr(),
            libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC,
        )
    };
    if fd < 0 {
        let error = io::Error::last_os_error();
        return if error.kind() == io::ErrorKind::NotFound { Ok(None) } else { Err(error) };
    }
    // SAFETY: successful openat returned a new owned fd, transferred exactly once.
    let file = unsafe { File::from_raw_fd(fd) };
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.uid() != uid || metadata.permissions().mode() & 0o077 != 0 {
        return Err(invalid(
            "Сохранённый отчёт должен быть приватным обычным файлом пользователя.",
        ));
    }
    if metadata.len() > MAX_BYTES as u64 {
        return Err(invalid("Сохранённый отчёт превышает 64 МиБ."));
    }
    let mut bytes = Vec::new();
    file.take(MAX_BYTES as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > MAX_BYTES {
        return Err(invalid("Сохранённый отчёт превышает 64 МиБ."));
    }
    let report: Value = serde_json::from_slice(&bytes).map_err(io::Error::other)?;
    let summary = validate(&report)?;
    Ok(Some(Loaded { report, summary, path: directory.join("last-copy-report.json") }))
}
fn validate(report: &Value) -> io::Result<String> {
    use hics_fm_core::Uri;
    use std::collections::HashSet;
    if report["format"] != "hics-copy-report"
        || report["version"].as_u64() != Some(1)
        || report["resultsComplete"] != true
    {
        return Err(invalid("Неподдерживаемый или неполный формат сохранённого отчёта."));
    }
    let requested =
        report["requestedSources"].as_array().ok_or_else(|| invalid("Нет списка источников."))?;
    let rows = report["results"].as_array().ok_or_else(|| invalid("Нет списка результатов."))?;
    if requested.len() > 10_000 || rows.len() > requested.len() {
        return Err(invalid("Слишком много записей в отчёте."));
    }
    let canonical = |value: &Value| -> io::Result<String> {
        let text = value.as_str().ok_or_else(|| invalid("URI должен быть строкой."))?;
        let uri = Uri::parse(text).map_err(|_| invalid("Некорректный URI отчёта."))?;
        if text != uri.as_str() {
            return Err(invalid("URI отчёта не канонический."));
        }
        Ok(text.to_owned())
    };
    let mut sources = HashSet::new();
    for source in requested {
        if !sources.insert(canonical(source)?) {
            return Err(invalid("Повторный источник отчёта."));
        }
    }
    let mut processed = HashSet::new();
    let (mut copied, mut failed, mut warnings) = (0_u64, 0_u64, 0_u64);
    let mut step_count = 0_usize;
    for row in rows {
        let uri = canonical(&row["uri"])?;
        if !sources.contains(&uri) || !processed.insert(uri) {
            return Err(invalid("Результат не соответствует источникам."));
        }
        for key in ["name", "detail"] {
            if !row[key].is_string() {
                return Err(invalid("Некорректное текстовое поле результата."));
            }
        }
        match row["status"].as_str() {
            Some("ok") => copied += 1,
            Some("warning") => {
                copied += 1;
                warnings += 1;
            },
            Some("error") => failed += 1,
            Some("cancelled") => {},
            _ => return Err(invalid("Неизвестный исход результата.")),
        }
        if let Some(target) = row.get("targetUri") {
            canonical(target)?;
        }
        for key in ["operationId", "logicalBytes"] {
            if let Some(value) = row.get(key) {
                let text =
                    value.as_str().ok_or_else(|| invalid("Некорректные данные операции."))?;
                if key == "logicalBytes" && text.parse::<u64>().is_err() {
                    return Err(invalid("Некорректный объём данных."));
                }
            }
        }
        if row.get("uncertain").is_some_and(|v| !v.is_boolean()) {
            return Err(invalid("Некорректный признак неопределённого исхода."));
        }
        if let Some(steps) = row.get("completedSteps") {
            let steps =
                steps.as_array().ok_or_else(|| invalid("Некорректный список шагов дерева."))?;
            step_count = step_count
                .checked_add(steps.len())
                .ok_or_else(|| invalid("Слишком много шагов дерева."))?;
            if step_count > 200_000 {
                return Err(invalid("Слишком много шагов дерева."));
            }
            for step in steps {
                canonical(&step["targetUri"])?;
                let id =
                    step["operationId"].as_str().ok_or_else(|| invalid("Нет ID шага дерева."))?;
                if id.len() != 26
                    || !id.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
                {
                    return Err(invalid("Некорректный ID шага дерева."));
                }
            }
        }
        if let Some(flags) = row.get("metadataWarnings") {
            if !flags.is_object()
                || ["xattrsUnsupported", "selinuxDenied", "capabilitiesDenied"]
                    .iter()
                    .any(|key| !flags[*key].is_boolean())
            {
                return Err(invalid("Некорректные предупреждения метаданных."));
            }
        }
    }
    let summary = &report["summary"];
    for (key, expected) in [
        ("total", requested.len() as u64),
        ("processed", rows.len() as u64),
        ("copied", copied),
        ("failed", failed),
        ("warnings", warnings),
        ("unprocessed", (requested.len() - rows.len()) as u64),
    ] {
        if summary[key].as_u64() != Some(expected) {
            return Err(invalid("Счётчики отчёта не соответствуют результатам."));
        }
    }
    if !matches!(summary["phase"].as_u64(), Some(3..=5)) || !summary["error"].is_string() {
        return Err(invalid("Отчёт не содержит завершённого задания."));
    }
    // Bound GUI transport separately from the preserved diagnostic archive.
    let error =
        summary["error"].as_str().ok_or_else(|| invalid("Некорректная причина завершения."))?;
    let truncated = error.chars().nth(4096).is_some();
    let mut visible_error: String = error.chars().take(4096).collect();
    if truncated {
        visible_error.push_str("\n… Полная причина сохранена в JSON-отчёте.");
    }
    Ok(serde_json::json!({"phase":summary["phase"],"total":requested.len(),"processed":rows.len(),
        "copied":copied,"failed":failed,"warnings":warnings,"error":visible_error,"errorTruncated":truncated})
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
                "metadataWarnings":{"xattrsUnsupported":true,"selinuxDenied":false,"capabilitiesDenied":false}},
                {"uri":"file:///source/cancelled","name":"cancelled","detail":"cancelled","status":"cancelled"}],
            "summary":{"phase":4,"total":3,"processed":2,"copied":1,"failed":0,"warnings":1,"unprocessed":1,"error":"cancelled"}})
    }
    #[test]
    fn load_roundtrip_preserves_raw_records_and_sanitizes_summary()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let directory = root.path().join("reports");
        assert!(load(&directory)?.is_none());
        let report = valid_report();
        let saved = save(&report, &directory)?;
        let loaded = load(&directory)?.ok_or("missing")?;
        assert_eq!(loaded.report, report);
        assert_eq!(loaded.path, saved.path);
        let summary: Value = serde_json::from_str(&loaded.summary)?;
        assert_eq!(summary["total"], 3);
        assert_eq!(summary["warnings"], 1);
        assert!(summary.get("rows").is_none());
        Ok(())
    }
    #[test]
    fn loaded_summary_transport_is_bounded_without_changing_archived_reason()
    -> Result<(), Box<dyn std::error::Error>> {
        for text in ["\0".repeat(20_000), "Ё🙂".repeat(20_000)] {
            let mut report = valid_report();
            report["summary"]["error"] = json!(text);
            let encoded = validate(&report)?;
            assert!(encoded.len() < 30 * 1024);
            let summary: Value = serde_json::from_str(&encoded)?;
            assert_eq!(summary["errorTruncated"], true);
            let visible = summary["error"].as_str().ok_or("error")?;
            assert!(visible.starts_with(&text.chars().take(4096).collect::<String>()));
            assert!(visible.ends_with("JSON-отчёте."));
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
        assert!(load(&directory).is_err());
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
        assert!(load(&directory).is_err());
        fs::set_permissions(&saved.path, fs::Permissions::from_mode(0o600))?;
        fs::set_permissions(&directory, fs::Permissions::from_mode(0o755))?;
        assert!(load(&directory).is_err());
        fs::set_permissions(&directory, fs::Permissions::from_mode(0o700))?;
        let linked_dir = root.path().join("link");
        std::os::unix::fs::symlink(&directory, &linked_dir)?;
        assert!(load(&linked_dir).is_err());
        fs::remove_file(&saved.path)?;
        let sentinel = root.path().join("sentinel");
        fs::write(&sentinel, b"preserve")?;
        std::os::unix::fs::symlink(&sentinel, &saved.path)?;
        assert!(load(&directory).is_err());
        assert_eq!(fs::read(&sentinel)?, b"preserve");
        fs::remove_file(&saved.path)?;
        use std::os::unix::ffi::OsStrExt;
        let path = std::ffi::CString::new(saved.path.as_os_str().as_bytes())?;
        // SAFETY: NUL-terminated path is valid for the duration of mkfifo.
        if unsafe { libc::mkfifo(path.as_ptr(), 0o600) } != 0 {
            return Err(io::Error::last_os_error().into());
        }
        assert!(load(&directory).is_err());
        fs::remove_file(&saved.path)?;
        let oversized = File::create(&saved.path)?;
        oversized.set_permissions(fs::Permissions::from_mode(0o600))?;
        oversized.set_len(MAX_BYTES as u64 + 1)?;
        assert!(load(&directory).is_err());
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
        assert!(saved.durability_warning.is_none());
        assert_eq!(serde_json::from_slice::<Value>(&fs::read(&saved.path)?)?, report);
        assert_eq!(fs::metadata(&saved.path)?.permissions().mode() & 0o777, 0o600);
        let sentinel = root.path().join("sentinel");
        fs::write(&sentinel, b"keep")?;
        fs::remove_file(&saved.path)?;
        std::os::unix::fs::symlink(&sentinel, &saved.path)?;
        save(&json!({"new":true}), &directory)?;
        assert_eq!(fs::read(sentinel)?, b"keep");
        assert!(!fs::symlink_metadata(saved.path)?.file_type().is_symlink());
        assert_eq!(fs::read_dir(directory)?.count(), 1);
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
        assert!(save(&oversized, &directory).is_err());
        assert_eq!(fs::read(&first.path)?, before);
        assert_eq!(fs::read_dir(&directory)?.count(), 1);
        fs::set_permissions(&directory, fs::Permissions::from_mode(0o755))?;
        assert!(save(&json!(null), &directory).is_err());
        fs::set_permissions(&directory, fs::Permissions::from_mode(0o700))?;
        let link = root.path().join("linked");
        std::os::unix::fs::symlink(&directory, &link)?;
        assert!(save(&json!(null), &link).is_err());
        assert_eq!(fs::read(first.path)?, before);
        Ok(())
    }
}
