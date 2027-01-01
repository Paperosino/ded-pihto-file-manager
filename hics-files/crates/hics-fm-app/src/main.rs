//! Standalone Rust/Qt Quick file manager application.
mod crash;
mod shutdown;
use cxx_qt_lib::{QGuiApplication, QQmlApplicationEngine, QString};
use std::{
    error::Error,
    io::{self, Write},
    process::ExitCode,
};
fn main() -> ExitCode {
    // Refuse privileged GUI and worker entry points before any runtime or user files.
    let uid = rustix::process::getuid();
    if uid.is_root() || uid != rustix::process::geteuid() {
        // Last-resort stderr diagnostic. Do not recurse if the sink is closed.
        writeln!(io::stderr().lock(), "HICS Files requires an unprivileged user session").ok();
        return ExitCode::FAILURE;
    }
    if let Err(release) = hics_fm_vfs::check_linux_release() {
        // Last-resort stderr diagnostic. Do not recurse if the sink is closed.
        writeln!(
            io::stderr().lock(),
            "HICS Files requires Linux 6.18 or newer (uname -r: {release})"
        )
        .ok();
        return ExitCode::FAILURE;
    }
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--portal-worker")) {
        let flags = std::env::args_os().nth(2).and_then(|v| v.to_str()?.parse::<u8>().ok());
        let Some(bits @ 0..=4) = flags else { return ExitCode::FAILURE };
        return match hics_fm_qt::portal_worker(bits & 1 != 0, bits & 2 != 0, bits == 4) {
            0 => ExitCode::SUCCESS,
            1 => ExitCode::FAILURE,
            _ => ExitCode::from(2),
        };
    }
    if let Some(status) = hics_fm_qt::mounted_read_process() {
        return status;
    }
    if let Some(status) = hics_fm_qt::mounted_probe_process() {
        return status;
    }
    // Never install a subscriber for dependency targets or noisy debug events.
    use tracing_subscriber::{filter::Targets, layer::SubscriberExt};
    let targets = Targets::new().with_target("hics_files", tracing::Level::WARN);
    let diagnostics = tracing_subscriber::fmt::layer().without_time().with_writer(io::stderr);
    if tracing::subscriber::set_global_default(
        tracing_subscriber::registry().with(diagnostics).with(targets),
    )
    .is_err()
    {
        return ExitCode::FAILURE;
    }
    if let Some(ok) = hics_fm_qt::archive_process()
        .or_else(hics_fm_qt::document_process)
        .or_else(hics_fm_qt::index_process_from_environment)
    {
        return if ok { ExitCode::SUCCESS } else { ExitCode::FAILURE };
    }
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            tracing::error!(target: "hics_files", component = "startup", %error, "hics-fm-app");
            ExitCode::FAILURE
        },
    }
}
fn run() -> Result<(), Box<dyn Error>> {
    hics_fm_qt::install_mount_reader();
    // Qt input buffers and third-party libraries may retain transient credentials.
    rustix::process::set_dumpable_behavior(rustix::process::DumpableBehavior::NotDumpable)?;
    if rustix::process::dumpable_behavior()? != rustix::process::DumpableBehavior::NotDumpable {
        return Err("cannot protect credential memory".into());
    }
    let mut args = std::env::args_os().skip(1);
    let argument = args.next();
    if argument.as_deref() == Some(std::ffi::OsStr::new("--show-crash-report")) {
        let mode = args.next();
        let native = mode.as_deref() == Some(std::ffi::OsStr::new("--native"));
        if (mode.is_some() && !native) || args.next().is_some() {
            return Err("usage: hics-fm-app --show-crash-report [--native]".into());
        }
        return Ok(crash::show(io::stdout().lock(), native)?);
    }
    crash::install();
    hics_fm_qt::install_report_reader(|native| {
        let mut bytes = Vec::new();
        crash::show(&mut bytes, native)?;
        String::from_utf8(bytes).map_err(|_| io::ErrorKind::InvalidData.into())
    })?;
    if argument.as_deref() == Some(std::ffi::OsStr::new("--places")) {
        if args.next().as_deref() != Some(std::ffi::OsStr::new("--json")) || args.next().is_some() {
            return Err("usage: hics-fm-app --places --json".into());
        }
        writeln!(
            io::stdout().lock(),
            "{}",
            hics_fm_qt::QtProfile::from_environment()?.places_json()?
        )?;
        return Ok(());
    }
    if argument.as_deref() == Some(std::ffi::OsStr::new("--diagnose")) {
        if args.next().is_some() {
            return Err("usage: hics-fm-app --diagnose".into());
        }
        // REQ-SEC-084: fixed allowlist only. Kernel release and filesystem
        // type names are system metadata; mount entries are reduced to counts
        // and the home location to ~. No environment secrets, no paths outside
        // $HOME and no user file contents enter the report.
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
        let mount_count =
            std::fs::read_to_string("/proc/self/mountinfo").map(|v| v.lines().count()).unwrap_or(0);
        let rss_pages = std::fs::read_to_string("/proc/self/statm")
            .ok()
            .and_then(|v| v.split_whitespace().nth(1).map(str::to_owned))
            .unwrap_or_else(|| "unavailable".to_owned());
        let backends = if cfg!(feature = "gvfs") {
            "local, archive, storage, gvfs"
        } else {
            "local, archive, storage"
        };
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
        writeln!(
            io::stdout().lock(),
            "HICS Files diagnostic\nversion: {}\nkernel: {}\nhome: ~\nfilesystems: {}\nmounts: {}\nqt: {}\ngpu: {}\nbackends: {}\npreview isolation: {}\nperformance counters: rss pages {}\nsecrets: excluded\npaths: home-relative only\nfile contents: excluded",
            env!("CARGO_PKG_VERSION"),
            kernel,
            if filesystems.is_empty() { "unavailable".to_owned() } else { filesystems.join(", ") },
            mount_count,
            env!("HICS_QT_VERSION"),
            if gpus.is_empty() { "none".to_owned() } else { gpus.join(", ") },
            backends,
            hics_fm_qt::preview_isolation(),
            rss_pages
        )?;
        return Ok(());
    }
    // The chooser must neither own FileManager1 nor forward activation.
    let provider =
        std::env::var_os("HICS_FM_PORTAL_PROVIDER").as_deref() == Some(std::ffi::OsStr::new("1"));
    if provider && argument.is_some() {
        return Err("FileChooser service takes no arguments".into());
    }
    let smoke = argument.into_iter().chain(args).any(|arg| arg == "--smoke-test");
    let cpus = if provider {
        2
    } else {
        let available = std::thread::available_parallelism()?;
        hics_fm_qt::initialize_pools(available);
        available.get()
    };
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(cpus)
        .max_blocking_threads(hics_fm_qt::blocking_limit())
        .enable_all()
        .build()?;
    let storage = hics_fm_qt::StoragePaths::from_environment()?;
    hics_fm_qt::install_trash_data_home(storage.data_root())?;
    storage.install()?;
    let _desktop = if !provider && (!smoke || std::env::var_os("HICS_FM_TEST_MANAGER").is_some()) {
        let owner = runtime.block_on(hics_fm_qt::desktop_owner());
        if matches!(owner, hics_fm_qt::DesktopOwner::Forwarded) {
            return Ok(());
        }
        if matches!(owner, hics_fm_qt::DesktopOwner::Rejected) {
            return Err("Existing file manager could not accept activation".into());
        }
        Some(owner)
    } else {
        None
    };
    let profile = hics_fm_qt::QtProfile::from_environment()?;
    let network = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .thread_name("hics-network")
        .max_blocking_threads(hics_fm_qt::blocking_limit())
        .enable_all()
        .build()?;
    let binding = hics_fm_qt::bind_network(&network)?;
    #[cfg(debug_assertions)]
    let pressure = (smoke && std::env::var("HICS_FM_TEST_NETWORK_PRESSURE").as_deref() == Ok("1"))
        .then(|| hics_fm_qt::NetworkPressure::start(&runtime))
        .transpose()?;
    let mut remaining = shutdown::BUDGET;
    let result =
        hics_fm_qt::with_profile(&runtime, &profile, |rt| run_session(rt, &mut remaining, smoke));
    // The Qt binding is already gone, including on an early GUI error.
    #[cfg(debug_assertions)]
    let outcome = pressure.map(|guard| guard.finish(&runtime)).transpose();
    drop(binding);
    let teardown = std::time::Instant::now();
    shutdown::finish(network, remaining);
    shutdown::finish(runtime, remaining.saturating_sub(teardown.elapsed()));
    #[cfg(debug_assertions)]
    outcome?;
    result.ok_or("Qt session active, different profile or wrong thread")?
}

fn run_session(
    runtime: &tokio::runtime::Runtime,
    remaining: &mut std::time::Duration,
    smoke: bool,
) -> Result<(), Box<dyn Error>> {
    if runtime.block_on(hics_fm_qt::initialize_view_state()).is_err() {
        tracing::warn!(target: "hics_files", component = "main", diagnostic = %hics_fm_qt::view_state_startup_diagnostic(), "hics-fm: using in-memory view defaults; preference persistence disabled; original file preserved");
    }
    let mut frame = hics_fm_qt::presentation_signal().ok_or("missing presentation signal")?;
    let (stop, mut shutdown) = tokio::sync::oneshot::channel::<()>();
    let cleanup = hics_fm_qt::cleanup_abandoned_extractions();
    let mut observers = runtime.spawn(async move {
        // The binding outlives run_gui, so early exit must also wake this wait.
        tokio::select! {
            biased;
            _ = &mut shutdown => return Ok(()),
            ready = frame.wait_for(|shown| *shown) => if ready.is_err() { return Ok(()) },
        }
        let places = async {
            match hics_fm_qt::start_important_places_watch().await {
                Ok(watch) => Some(watch),
                Err(error) => {
                    tracing::warn!(target: "hics_files", component = "main", detail = %error, "hics-fm: XDG directory observation unavailable; existing preferences kept");
                    None
                }
            }
        };
        // Finish a started configuration read even if the GUI exits during setup.
        let (watch, (), ()) = tokio::join!(places, cleanup, async {
            tokio::select! {
                _ = &mut shutdown => {},
                () = hics_fm_qt::monitor_mounts() => { // Sender drop also ends observation during unwinding.
                shutdown.await.ok(); },
            }
        });
        if let Some(watch) = watch {
            watch.shutdown_checked().await?;
        }
        Ok::<(),tokio::task::JoinError>(())
    });
    let signal_time = std::sync::Arc::new(std::sync::OnceLock::new());
    let gui = run_gui(runtime, signal_time.clone(), smoke);
    // Early GUI exit may already have closed the presentation channel.
    // The JoinHandle below is authoritative for the observer outcome.
    stop.send(()).ok();
    // Include Qt event-loop exit and QObject teardown in the signal budget.
    let started = signal_time.get().copied().unwrap_or_else(std::time::Instant::now);
    let budget = *remaining;
    let watch_stopped = runtime.block_on(async {
        match tokio::time::timeout(budget.saturating_sub(started.elapsed()), &mut observers).await {
            Ok(Ok(Ok(()))) => true,
            Ok(Err(error) | Ok(Err(error))) => {
                tracing::warn!(target:"hics_files",component="main",detail=%error,"observer task failed");
                false
            },
            Err(_) => {
                observers.abort();
                false
            },
        }
    });
    let drained =
        runtime.block_on(hics_fm_qt::drain_operations(budget.saturating_sub(started.elapsed())));
    // Namespace jobs retain priority over preference persistence within the exit budget.
    let views_saved =
        runtime.block_on(hics_fm_qt::flush_view_state(budget.saturating_sub(started.elapsed())));
    *remaining = budget.saturating_sub(started.elapsed());
    let status = gui?;
    if status != 0 {
        return Err(format!("GUI exited with status {status}").into());
    }
    if !watch_stopped {
        return Err("session observer shutdown failed".into());
    }
    if !drained {
        return Err("operation shutdown deadline exceeded; journal reconciliation required".into());
    }
    views_saved.map_err(|error| format!("view-state shutdown failed: {error}"))?;
    Ok(())
}

// Qt objects live only inside this scope. No synchronous runtime waits
// may be introduced here or in the UI callbacks it installs.
fn run_gui(
    runtime: &tokio::runtime::Runtime,
    signal_time: std::sync::Arc<std::sync::OnceLock<std::time::Instant>>,
    smoke: bool,
) -> Result<i32, Box<dyn Error>> {
    use std::os::unix::net::UnixStream;
    use tokio::signal::unix::{SignalKind, signal};

    // Register before loading QML. Peer EOF persists even if a signal arrives before exec().
    let (reader, writer) = UnixStream::pair()?;
    let (mut terminate, mut interrupt) = {
        let _entered = runtime.enter();
        (signal(SignalKind::terminate())?, signal(SignalKind::interrupt())?)
    };
    let listener = runtime.spawn(async move {
        tokio::select! {
            _ = terminate.recv() => {},
            _ = interrupt.recv() => {},
        }
        signal_time.get_or_init(std::time::Instant::now);
        drop(writer);
    });
    // The SDF blob membrane is a custom scene-graph shader; its smoke probe needs the
    // desktop OpenGL profile before the first window creates a context.
    hics_fm_qt::prepare_blob_probe_graphics();
    let _ = hics_fm_qt::byte_order();
    // REQ-UX-023: the supported GUI platform is Wayland. A headless/offscreen QPA is
    // allowed for controlled probes, but an X11 QPA and an X11-only session are refused.
    if let Ok(platform) = std::env::var("QT_QPA_PLATFORM") {
        if platform.split(':').any(|part| part == "xcb" || part.starts_with("xcb-")) {
            tracing::warn!(target: "hics_files", component = "main", "HICS Files requires Wayland; the X11 QPA is not supported");
            return Err("X11 platform is not supported".into());
        }
    } else if std::env::var_os("WAYLAND_DISPLAY").is_none() {
        tracing::warn!(target: "hics_files", component = "main", "HICS Files requires a Wayland session");
        return Err("Wayland session required".into());
    }
    let mut app = QGuiApplication::new();
    let mut engine = QQmlApplicationEngine::new();
    let status;
    {
        let mut pinned = engine.as_mut().ok_or("cannot construct QML engine")?;
        hics_fm_qt::load_ui(pinned.as_mut());
        hics_fm_qt::watch_shutdown(pinned.as_mut(), &reader);

        status = if smoke {
            let output = std::env::var("HICS_FM_SMOKE_OUTPUT")?;
            if !std::path::Path::new(&output).is_absolute() {
                return Err("smoke output must be absolute".into());
            }
            let expected = std::env::var("HICS_FM_EXPECTED_ROWS")?.parse::<i32>()?;
            hics_fm_qt::smoke(pinned, &QString::from(&output), expected)
        } else {
            app.as_mut().ok_or("cannot construct GUI application")?.exec()
        };
    }
    drop(engine);
    listener.abort();
    drop(app);
    Ok(status)
}
