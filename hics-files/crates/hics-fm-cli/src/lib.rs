//! Local listing, metadata and explicit journal-review CLI.
#![forbid(unsafe_code)]
mod actions;
mod archive;
mod archive_edit;
mod archive_mount;
mod commands;
mod desktop;
mod extract;
#[cfg(feature = "gvfs")]
mod gvfs;
mod meta;
mod watch;

use hics_fm_backend_local::LocalBackend;
use hics_fm_core::{DirGeneration, Uri, natural_compare};
use hics_fm_vfs::{
    EntryKind, Follow, ListOptions, OpContext, StatSync, StatxLike, Timestamp, VfsBackend,
};
use std::{
    env,
    error::Error,
    io::{self, Write},
    os::unix::ffi::OsStrExt,
    process::ExitCode,
};

// stderr is the last fallback. A broken diagnostic sink cannot be reported
// recursively and must not overwrite the original operation's exit status.
fn diagnostic(message: std::fmt::Arguments<'_>) {
    writeln!(io::stderr().lock(), "{message}").ok();
}

fn stdout_failed(error: &io::Error) {
    diagnostic(format_args!("hics-fm-cli: stdout write failed ({:?})", error.kind()));
}

fn report_failure(value: serde_json::Value) {
    if let Err(error) = extract::emit(value) {
        stdout_failed(&error);
    }
}

mod usage;
use usage::Usage;
/// Scheduling requested by a command after validation.
#[derive(Clone, Copy)]
#[non_exhaustive]
pub enum RuntimeMode {
    /// Poll the command on its calling thread.
    Local,
    /// Use the host worker pool for listing and metadata.
    Parallel,
}
/// The binary constructs each command's executor only when needed.
pub type RuntimeFactory = fn(RuntimeMode) -> io::Result<tokio::runtime::Runtime>;

/// Shared command entry for the public binary and its compatibility name.
pub fn run_cli(factory: RuntimeFactory) -> ExitCode {
    if let Some(status) = hics_fm_backend_local::mounted_read_process() {
        return status;
    }
    hics_fm_backend_local::install_mount_reader();
    if let Some(ok) =
        hics_fm_backend_archive::archive_process().or_else(hics_fm_search::document_process)
    {
        return ExitCode::from(if ok { 0 } else { 3 });
    }
    if let Err(release) = hics_fm_vfs::check_linux_release() {
        crate::diagnostic(format_args!(
            "HICS Files requires Linux 6.18 or newer (uname -r: {release})"
        ));
        return ExitCode::from(3);
    }
    let mut op = env::args_os().skip(1);
    if let Some(command) = op.next() {
        if command == "--portal-trash-fd" && op.next().is_none() {
            return match desktop::trash_fd(factory) {
                Ok(1) => ExitCode::SUCCESS,
                Ok(0) => ExitCode::from(42),
                _ => ExitCode::from(43),
            };
        }
        if command == "--receive-file-transfer" {
            return if op.next().is_none() && desktop::receive_transfer(factory).is_ok() {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            };
        }
        if command == "--diagnose" {
            if op.next().is_some() {
                crate::diagnostic(format_args!("usage: hics-fm-cli --diagnose"));
                return ExitCode::from(2);
            }
            let kernel = std::fs::read_to_string("/proc/sys/kernel/osrelease")
                .map(|v| v.trim().to_owned())
                .unwrap_or_else(|_| "unavailable".to_owned());
            let mut filesystems: Vec<String> = std::fs::read_to_string("/proc/filesystems")
                .map(|v| {
                    v.lines()
                        .filter_map(|line| line.split_whitespace().last().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default();
            filesystems.sort();
            filesystems.dedup();
            let mount_count = std::fs::read_to_string("/proc/self/mountinfo")
                .map(|v| v.lines().count())
                .unwrap_or(0);
            let rss_pages = std::fs::read_to_string("/proc/self/statm")
                .ok()
                .and_then(|v| v.split_whitespace().nth(1).map(str::to_owned))
                .unwrap_or_else(|| "unavailable".to_owned());
            let backends =
                if cfg!(feature = "gvfs") { "local, archive, gvfs" } else { "local, archive" };
            let mut gpus: Vec<String> = std::fs::read_dir("/sys/class/drm")
                .map(|entries| {
                    entries
                        .filter_map(Result::ok)
                        .filter_map(|entry| {
                            let name = entry.file_name().to_string_lossy().into_owned();
                            if !name.starts_with("card") || name.contains('-') {
                                return None;
                            }
                            let vendor =
                                std::fs::read_to_string(entry.path().join("device/vendor")).ok()?;
                            let device =
                                std::fs::read_to_string(entry.path().join("device/device")).ok()?;
                            Some(format!("{} {}:{}", name, vendor.trim(), device.trim()))
                        })
                        .collect()
                })
                .unwrap_or_default();
            gpus.sort();
            if let Err(error) = writeln!(
                io::stdout().lock(),
                "HICS Files diagnostic\nversion: {}\nkernel: {}\nhome: ~\nfilesystems: {}\nmounts: {}\nqt: not linked in CLI\ngpu: {}\nbackends: {}\nperformance counters: rss pages {}\nsecrets: excluded\npaths: home-relative only\nfile contents: excluded",
                env!("CARGO_PKG_VERSION"),
                kernel,
                if filesystems.is_empty() {
                    "unavailable".to_owned()
                } else {
                    filesystems.join(", ")
                },
                mount_count,
                if gpus.is_empty() { "none".to_owned() } else { gpus.join(", ") },
                backends,
                rss_pages
            ) {
                stdout_failed(&error);
                return ExitCode::from(3);
            }
            return ExitCode::SUCCESS;
        }
        if command == "--meta" {
            return meta::run(factory, op.collect());
        }
        if command == "--op"
            || command == "--search"
            || command == "--probe"
            || command == "--bench"
            || command == "--saved"
        {
            return commands::run(factory, command, op.collect());
        }
    }
    match run(factory) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            crate::diagnostic(format_args!(
                "hics-fm-cli: {}",
                hics_fm_core::log_name(error.to_string().as_bytes())
            ));
            ExitCode::from(
                if error.is::<Usage>()
                    || error.is::<std::num::ParseIntError>()
                    || error.is::<hics_fm_core::UriError>()
                {
                    2
                } else {
                    3
                },
            )
        },
    }
}

// Only for local list/stat. A cancelled read can leave a blocking syscall
// stuck on NFS. Bound teardown after the operation returns, including errors.
// Mutating commands must still join their workers.
fn finish_local_read<F: Future>(runtime: tokio::runtime::Runtime, read: F) -> F::Output {
    let result = runtime.block_on(read);
    runtime.shutdown_timeout(std::time::Duration::from_millis(100));
    result
}

fn run(factory: RuntimeFactory) -> Result<(), Box<dyn Error>> {
    let mut args = env::args_os().skip(1);
    let command = args.next().unwrap_or_default();
    if command == "--open" || command == "--select" {
        return desktop::dispatch(factory, command == "--select", args.collect());
    }
    if command == "--journal" {
        let json = match args.collect::<Vec<_>>().as_slice() {
            [] => false,
            [flag] if flag == "--json" => true,
            _ => return Err(Usage("expected --journal [--json]").into()),
        };
        let path = extract::journal().map_err(|_| Usage("absolute state directory required"))?;
        let report = hics_fm_ops::inspect_history(&path)?;
        let mut out = io::BufWriter::new(io::stdout().lock());
        if json {
            serde_json::to_writer(&mut out, &report)?;
        } else {
            serde_json::to_writer_pretty(&mut out, &report)?;
        }
        writeln!(out)?;
        out.flush()?;
        return Ok(());
    }
    if command == "archive" {
        return archive_edit::run(factory, args.collect());
    }
    if command == "actions" {
        return actions::run(factory, args);
    }
    if command == "--help" || command == "-h" {
        writeln!(io::stdout().lock(), "{}", archive_edit::HELP)?;
        writeln!(
            io::stdout().lock(),
            "Usage: hics-fm-cli --journal [--json]\n       hics-fm-cli --open DIR... | --select PATH...\n       hics-fm-cli actions list URI MIME\n       hics-fm-cli actions run URI MIME --enable-once PLUGIN ACTION GRANT...\n       hics-fm-cli watch ABSOLUTE_PATH [--depth N [--max-dirs N]]\n       hics-fm-cli list ABSOLUTE_PATH [--json] [--hidden] [--details]\n       hics-fm-cli stat ABSOLUTE_PATH [--json] [--follow] [--refresh]\n       hics-fm-cli journal ABSOLUTE_JOURNAL_PATH [--json] [--ack-reviewed ULID]"
        )?;
        writeln!(
            io::stdout().lock(),
            "       hics-fm-cli --meta PATH tags-set|tags-add|tags-remove JSON_LIST [--json]\n       hics-fm-cli --meta PATH tag-move|field-create|field-update|field-rename JSON_PAIR [--json]\n       hics-fm-cli --meta PATH field-remove KEY | fields-merge JSON_MAP [--json]\n       hics-fm-cli --meta PATH rating-adjust|xdg-rating-adjust DELTA [--json]\n       hics-fm-cli --meta PATH comment-append|xdg-comment-append TEXT [--json]\n       hics-fm-cli --meta DIR tag-rename OLD NEW (--dry-run | --apply) [--json]\n       hics-fm-cli --meta PATH [names | tag-add|tag-remove|rating|xdg-rating|comment|xdg-comment|fields|color VALUE] [--json]\n       hics-fm-cli --op copy|move SRC... DST [--dry-run] [--json]\n       hics-fm-cli --op rename SRC NEWNAME [--dry-run] [--json]\n       hics-fm-cli --op delete SRC... --trash [--dry-run] [--json]\n       hics-fm-cli --search QUERY --path DIR [--walk] [--json]\n       hics-fm-cli --saved list|add [--places] ID NAME QUERY DIR|export ID|import FILE|open ID|file FILE|remove ID\n       hics-fm-cli --probe DIR [DIR...] [--json]\n       hics-fm-cli --bench archive ZIP [--iterations N] [--json]\n       hics-fm-cli --op undo-extract BEGIN_OP --json\n       hics-fm-cli --op extract SRC DST|--beside [--raw-names] [--confirm-ratio] [--json]\n       hics-fm-cli list|stat archive:///PATH.zip!/DIR/ [--hidden] [--json] [--encoding=cp866|cp1251] [--archive.max_chain_depth=2]\n       hics-fm-cli read archive:///PATH.zip!/FILE [--archive.max_chain_depth=2] [--archive.io_chunk_bytes=262144]"
        )?;
        #[cfg(feature = "gvfs")]
        writeln!(
            io::stdout().lock(),
            "       hics-fm-cli gvfs mounts\n       hics-fm-cli gvfs monitor\n       hics-fm-cli gvfs list MOUNT_ID /PATH [--full]\n       hics-fm-cli gvfs stat MOUNT_ID /PATH"
        )?;
        return Ok(());
    }
    #[cfg(feature = "gvfs")]
    if command == "gvfs" {
        return gvfs::run(factory, args);
    }
    if command == "watch" {
        return watch::run(factory, args);
    }
    if command == "journal" {
        return journal_command(args);
    }
    if command != "list" && command != "stat" && command != "read" {
        return Err(crate::Usage("unknown command; see --help").into());
    }
    let path = args.next().ok_or(crate::Usage("missing path or archive URI"))?;
    if command == "read" || path.as_bytes().starts_with(b"archive://") {
        return archive::run(command.to_str().ok_or(crate::Usage("invalid command"))?, path, args);
    }
    let mut json = false;
    let mut hidden = false;
    let mut details = false;
    let mut follow = Follow::NoFollow;
    let mut sync = StatSync::Cached;
    for arg in args {
        match arg.to_str() {
            Some("--json") => json = true,
            Some("--hidden") if command == "list" => hidden = true,
            Some("--details") if command == "list" => details = true,
            Some("--follow") if command == "stat" => follow = Follow::Follow,
            Some("--refresh") if command == "stat" => sync = StatSync::Refresh,
            _ => return Err(crate::Usage("unknown option").into()),
        }
    }
    if details && !json {
        return Err(Usage("--details requires --json").into());
    }
    let uri = if path.as_bytes().starts_with(b"file://") {
        Uri::parse(path.to_str().ok_or(crate::Usage("URI must be valid UTF-8"))?)?
    } else {
        Uri::from_absolute_bytes(path.as_bytes())?
    };
    let runtime = factory(RuntimeMode::Parallel)?;
    if command == "stat" {
        let metadata = finish_local_read(
            runtime,
            LocalBackend.stat(&uri, follow, sync, OpContext::new(DirGeneration(1))),
        )?;
        let value = metadata_json(&metadata, &uri);
        let mut out = io::BufWriter::new(io::stdout().lock());
        if json {
            serde_json::to_writer(&mut out, &value)?;
        } else {
            serde_json::to_writer_pretty(&mut out, &value)?;
        }
        writeln!(out)?;
        out.flush()?;
        return Ok(());
    }
    let entries = finish_local_read(runtime, async {
        let mut options = ListOptions::default();
        options.include_hidden = hidden;
        options.stat_all = details;
        options.allow_missing_metadata = details;
        let mut stream = LocalBackend.list(&uri, options, OpContext::new(DirGeneration(1)))?;
        let mut entries = Vec::new();
        let mut complete = false;
        while let Some(batch) = stream.next().await {
            let batch = batch?;
            complete |= batch.complete;
            entries.extend(batch.entries);
        }
        stream
            .close()
            .await
            .map_err(|error| hics_fm_vfs::VfsError::InvalidInput(error.to_string()))?;
        if !complete {
            return Err(hics_fm_vfs::VfsError::Cancelled);
        }
        entries.sort_by(|a, b| {
            (a.kind != EntryKind::Directory)
                .cmp(&(b.kind != EntryKind::Directory))
                .then_with(|| natural_compare(a.name.as_bytes(), b.name.as_bytes()))
        });
        Ok::<_, hics_fm_vfs::VfsError>(entries)
    })?;
    let mut out = io::BufWriter::new(io::stdout().lock());
    if json {
        let rows: Vec<_> = entries.iter().map(|entry| {let mut row=serde_json::json!({
            "name": entry.name.display(), "name_bytes": entry.name.as_bytes(), "kind": format!("{:?}",entry.kind), "id":entry.id.0,
        });
            if let Some(fields)=row.as_object_mut().filter(|_|details){
                fields.insert("size".into(),serde_json::json!(entry.size.filter(|_|entry.kind==EntryKind::File)));
                fields.insert("metadata_available".into(),serde_json::json!(entry.local_identity.is_some()));
            }
            row
        }).collect();
        serde_json::to_writer(&mut out, &rows)?;
        writeln!(out)?;
    } else {
        for entry in entries {
            let suffix = if entry.kind == EntryKind::Directory { "/" } else { "" };
            writeln!(out, "{}{}", entry.name.display().escape_debug(), suffix)?;
        }
    }
    out.flush()?;
    Ok(())
}

fn metadata_json(meta: &StatxLike, uri: &Uri) -> serde_json::Value {
    let timestamp =
        |time: Option<Timestamp>| time.map(|t| serde_json::json!({"sec":t.sec,"nsec":t.nsec}));
    serde_json::json!({
        "uri":uri.as_str(), "mask":meta.mask, "kind":format!("{:?}",meta.kind),
        "mode":meta.mode, "nlink":meta.nlink, "uid":meta.uid, "gid":meta.gid, "ino":meta.ino,
        "size":meta.size, "blocks":meta.blocks, "blksize":meta.blksize,
        "atime":timestamp(meta.atime), "mtime":timestamp(meta.mtime), "ctime":timestamp(meta.ctime),
        "btime":timestamp(meta.btime), "dev":meta.dev, "rdev":meta.rdev, "mnt_id":meta.mnt_id,
        "attributes":meta.attributes, "attributes_mask":meta.attributes_mask,
    })
}

fn journal_command(
    mut args: impl Iterator<Item = std::ffi::OsString>,
) -> Result<(), Box<dyn Error>> {
    let path = args.next().ok_or(crate::Usage("missing absolute journal path"))?;
    let mut json = false;
    let mut reviewed = None;
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--json") => json = true,
            Some("--ack-reviewed") if reviewed.is_none() => {
                let id = args.next().ok_or(crate::Usage("missing reviewed operation ID"))?;
                reviewed = Some(
                    hics_fm_ops::OpId::try_from(
                        id.into_string().map_err(|_| "operation ID must be UTF-8")?,
                    )
                    .map_err(|_| "invalid operation ID")?,
                );
            },
            _ => return Err(crate::Usage("unknown or duplicate option").into()),
        }
    }
    let path = std::path::Path::new(&path);
    let report = if let Some(op) = reviewed {
        let mut journal =
            hics_fm_ops::Journal::open_existing(path, hics_fm_ops::Limits::default())?;
        hics_fm_ops::acknowledge_reviewed(&mut journal, op)?;
        hics_fm_ops::RecoveryReport {
            pending: hics_fm_ops::recovery_entries(&journal),
            warnings: hics_fm_ops::warning_entries(&journal),
            torn_tail_offset: journal.tail_offset(),
        }
    } else {
        hics_fm_ops::inspect_recovery_file(path, hics_fm_ops::Limits::default())?
    };
    let report = serde_json::json!({"reviewed": reviewed.map(|op| op.to_string()),
        "pending": report.pending, "warnings": report.warnings, "torn_tail_offset": report.torn_tail_offset});
    let mut output = io::BufWriter::new(io::stdout().lock());
    if json {
        serde_json::to_writer(&mut output, &report)?;
    } else {
        serde_json::to_writer_pretty(&mut output, &report)?;
    }
    writeln!(output)?;
    output.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cancelled_read_returns_before_blocking_worker_finishes() -> Result<(), Box<dyn Error>> {
        use std::{sync::mpsc, time::Duration};

        let runtime = tokio::runtime::Builder::new_current_thread().build()?;
        let (started, ready) = tokio::sync::oneshot::channel();
        let (release, blocked) = mpsc::channel();
        let (done, finished) = mpsc::channel();
        let result = finish_local_read(runtime, async move {
            let worker = tokio::task::spawn_blocking(move || {
                if started.send(()).is_ok() {
                    let _delivered = done.send(blocked.recv_timeout(Duration::from_secs(5)));
                }
            });
            ready.await.map_err(io::Error::other)?;
            worker.abort();
            Err::<(), _>(io::Error::from(io::ErrorKind::Interrupted))
        });
        assert_eq!(result.err().map(|error| error.kind()), Some(io::ErrorKind::Interrupted));
        release.send(())?;
        finished.recv_timeout(Duration::from_secs(5))??;
        Ok(())
    }
}
