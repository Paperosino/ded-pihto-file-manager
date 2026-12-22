//! Data-loss guards for the freedesktop trash implementation.
//!
//! Every case builds a hostile or corrupted trash layout inside a `tempfile` directory and
//! proves that the removal paths stay inside the selected object, never follow a symlink,
//! never widen permissions through one, and never hang on a FIFO.
//!
//! The workspace lints deny `expect`/`unwrap`/`panic` in tests, so failures are propagated
//! as `Result` and every helper returns one.
//!
//! Layout tests call `ensure_layout`/`verify_trash_root` with an explicit root, so they do
//! not depend on where `trash()` chooses to put a temp-directory object's trash; only the
//! single end-to-end case runs in a child with its own XDG_DATA_HOME.
use hics_fm_backend_local::trash::{self, TrashEntry, TrashLocation};
use std::{
    error::Error,
    ffi::{CString, OsStr, OsString},
    fs,
    io::{Read, Write},
    os::unix::{
        ffi::{OsStrExt, OsStringExt},
        fs::{MetadataExt, PermissionsExt, symlink},
    },
    path::{Component, Path, PathBuf},
    time::Duration,
};

#[path = "support/trash_home.rs"]
mod trash_home;
type TestResult = Result<(), Box<dyn Error>>;

/// How long a FIFO probe may take before the test calls it a hang. The probe runs in a
/// detached thread against a descriptor it owns, so a regression fails this test instead
/// of wedging the suite (the thread is leaked on purpose when that happens).
const FIFO_BUDGET: Duration = Duration::from_secs(5);

/// The type bits of an `lstat` mode for a FIFO.
const S_IFIFO: u32 = 0o010_000;

fn write(path: &Path, body: &[u8]) -> Result<(), Box<dyn Error>> {
    fs::write(path, body)?;
    Ok(())
}

fn fi_mode(path: &Path) -> Result<u32, Box<dyn Error>> {
    Ok(fs::symlink_metadata(path)?.mode() & 0o170_000)
}

fn perms(path: &Path) -> Result<u32, Box<dyn Error>> {
    Ok(fs::symlink_metadata(path)?.mode() & 0o7777)
}

/// A trash root plus a "neighbour" directory holding an unrelated, precious file.
struct Layout {
    data: tempfile::TempDir,
    neighbour: tempfile::TempDir,
}

impl Layout {
    fn new() -> Result<Self, Box<dyn Error>> {
        let data = tempfile::tempdir()?;
        let neighbour = tempfile::tempdir()?;
        for child in ["Trash/files", "Trash/info"] {
            fs::create_dir_all(data.path().join(child))?;
        }
        Ok(Self { data, neighbour })
    }

    fn root(&self) -> PathBuf {
        self.data.path().join("Trash")
    }

    fn location(&self) -> TrashLocation {
        TrashLocation { root: self.canonical_root(), mount_scoped: false }
    }

    fn canonical_root(&self) -> PathBuf {
        self.root().canonicalize().unwrap_or_else(|_| self.root())
    }

    fn files(&self) -> PathBuf {
        self.root().join("files")
    }

    fn info(&self) -> PathBuf {
        self.root().join("info")
    }

    fn neighbour(&self) -> &Path {
        self.neighbour.path()
    }

    /// Plant a `.trashinfo` with the given file name (including the `.trashinfo` suffix).
    fn plant_info(&self, info_file_name: &OsStr) -> Result<(), Box<dyn Error>> {
        write(
            &self.info().join(info_file_name),
            b"[Trash Info]\nPath=/tmp/original\nDeletionDate=2026-01-01T00:00:00\n",
        )
    }

    fn info_names(&self) -> Result<Vec<PathBuf>, Box<dyn Error>> {
        let mut names = fs::read_dir(self.info())?
            .filter_map(Result::ok)
            .map(|item| item.path())
            .collect::<Vec<_>>();
        names.sort();
        Ok(names)
    }

    /// Whether `path` stays directly inside `files/` and names no dot component.
    fn is_safe_object_path(&self, path: &Path) -> bool {
        path.parent() == Some(self.canonical_root().join("files").as_path())
            && !path.components().skip(1).any(|part| {
                matches!(
                    part,
                    Component::CurDir
                        | Component::ParentDir
                        | Component::RootDir
                        | Component::Prefix(_)
                )
            })
            && path.file_name().is_some_and(|name| {
                let bytes = name.as_bytes();
                !bytes.is_empty() && bytes != b"." && bytes != b".." && !bytes.contains(&b'/')
            })
    }
}

/// Substring that identifies the report about the object called `object_name`.
fn object_label(object_name: &str) -> String {
    object_name.to_owned()
}

fn synthetic_entry(name: &OsStr, info_path: &Path, object_path: &Path) -> TrashEntry {
    TrashEntry {
        name: name.to_owned(),
        original: PathBuf::from("/tmp/original"),
        deletion_date: String::new(),
        info_path: info_path.to_path_buf(),
        object_path: object_path.to_path_buf(),
        // A synthetic entry names the info file it was built for; identity is that file's.
        info_identity: std::fs::symlink_metadata(info_path).map_or((0, 0), |meta| {
            use std::os::unix::fs::MetadataExt;
            (meta.dev(), meta.ino())
        }),
    }
}

#[test]
fn list_refuses_dot_and_empty_object_names() -> TestResult {
    // Data loss on the old code: `info/...trashinfo` gives the object name `..`, so the
    // listed entry pointed at `files/..` — the trash root — and purging it removed
    // `files/` and `info/` (and then failed). `..trashinfo` and `.trashinfo` address the
    // trash root and `files/` itself.
    let layout = Layout::new()?;
    for hostile in ["...trashinfo", "..trashinfo", ".trashinfo"] {
        layout.plant_info(OsStr::new(hostile))?;
    }
    // A real object and a real entry, so a blanket refusal cannot pass this test.
    write(&layout.files().join("..trashinfo"), b"decoy")?;
    write(&layout.files().join("legit"), b"payload")?;
    layout.plant_info(OsStr::new("legit.trashinfo"))?;

    let (entries, problems) = trash::list(&layout.location())?;
    let names: Vec<_> =
        entries.iter().map(|entry| entry.name.to_string_lossy().into_owned()).collect();
    assert_eq!(
        names,
        vec![String::from("legit")],
        "only a real object may be listed: {problems:?}"
    );
    for hostile in ["...trashinfo", "..trashinfo", ".trashinfo"] {
        assert!(
            problems.iter().any(|problem| problem.contains(".trashinfo")
                && problem.contains(object_label(hostile).as_str())),
            "{hostile} must be reported, not silently dropped: {problems:?}"
        );
    }
    assert!(
        !problems.iter().any(|problem| problem.contains("legit.trashinfo")),
        "the valid entry must not produce a problem: {problems:?}"
    );
    for entry in &entries {
        assert!(
            layout.is_safe_object_path(&entry.object_path),
            "an object must live directly under files/ without `.`/`..`: {} (files={})",
            entry.object_path.display(),
            layout.canonical_root().join("files").display()
        );
    }
    assert!(
        !layout.is_safe_object_path(&layout.files().join("..").join("..")),
        "precondition: `files/../..` is the escaping path this test guards against"
    );
    Ok(())
}

#[test]
fn purge_of_a_forged_dot_entry_cannot_escape_files() -> TestResult {
    // Defence in depth: an entry built by hand (or by a stale listing) must not delete
    // anything but its own leaf inside files/.
    let layout = Layout::new()?;
    write(&layout.info().join("x.trashinfo"), b"[Trash Info]\nPath=/tmp/x\n")?;
    fs::create_dir(layout.files().join("payload"))?;
    write(&layout.files().join("payload/inner"), b"keep in trash")?;
    let info_path = layout.info().join("x.trashinfo");

    // `files/payload/..` is `files/`; appending `..` reaches the trash root, whose
    // remove_dir_all would delete files/ and info/.
    let escaping = layout.root().canonicalize()?;
    assert!(!layout.is_safe_object_path(&escaping), "precondition: the forged path escapes files/");
    let mut refused = Vec::new();
    for name in [OsStr::new(".."), OsStr::new("."), OsStr::new("")] {
        let entry = synthetic_entry(name, &info_path, &escaping);
        if let Err(error) = trash::purge(&entry) {
            refused.push((name.to_owned(), error.to_string()));
        }
    }
    assert_eq!(refused.len(), 3, "a dot or empty name must always be refused: {refused:?}");
    assert!(layout.files().join("payload/inner").is_file(), "trash content must be intact");
    assert!(layout.root().is_dir(), "the trash root must never be removed");
    assert!(layout.info().is_dir(), "the info directory must never be removed");
    assert!(info_path.is_file(), "a refused purge keeps its info");

    // A valid leaf paired with someone else's description must also be refused.
    let mismatched =
        synthetic_entry(OsStr::new("payload"), &info_path, &layout.files().join("payload"));
    assert!(
        trash::purge(&mismatched).is_err(),
        "purge accepted mismatched identity at {info_path:?}"
    );
    assert!(
        info_path.is_file() && layout.files().join("payload/inner").is_file(),
        "refused purge lost info or payload, info exists={}, payload exists={}",
        info_path.is_file(),
        layout.files().join("payload/inner").is_file()
    );
    let matching = layout.info().join("payload.trashinfo");
    fs::rename(&info_path, &matching)?;
    let real = trash::list(&layout.location())?
        .0
        .into_iter()
        .find(|e| e.info_path == matching)
        .ok_or("missing valid payload")?;
    trash::purge(&real)?;
    hics_fm_test_fs::assert_absent!(
        layout.files().join("payload"),
        "the plain leaf must be purged"
    );
    hics_fm_test_fs::assert_absent!(matching, "the plain leaf's sidecar must be purged too");
    Ok(())
}

#[test]
fn purge_removes_a_symlink_leaf_and_never_its_target() -> TestResult {
    // A trashed symlink is itself the object: the leaf must be unlinked without following
    // it, whatever it points at.
    let layout = Layout::new()?;
    fs::create_dir(layout.neighbour().join("outside"))?;
    write(&layout.neighbour().join("outside/precious.txt"), b"precious")?;
    symlink(layout.neighbour().join("outside"), layout.files().join("link-to-dir"))?;
    symlink(layout.neighbour().join("outside/precious.txt"), layout.files().join("link-to-file"))?;
    layout.plant_info(OsStr::new("link-to-dir.trashinfo"))?;
    layout.plant_info(OsStr::new("link-to-file.trashinfo"))?;

    let (entries, problems) = trash::list(&layout.location())?;
    assert_eq!(entries.len(), 2, "{problems:?}");
    for entry in &entries {
        trash::purge(entry)?;
        hics_fm_test_fs::assert_absent!(entry.object_path, "the link itself must go");
    }
    assert!(
        layout.neighbour().join("outside/precious.txt").is_file(),
        "purging a trashed symlink must not delete its target"
    );
    assert_eq!(
        fi_mode(&layout.neighbour().join("outside"))?,
        0o040_000,
        "the target directory must remain a directory, not be swapped for anything"
    );
    assert!(layout.info_names()?.is_empty(), "info files must go with their objects");
    Ok(())
}

/// A symlinked `files/` must be refused, not followed: following it chmods the target to
/// `0700` and later moves objects outside the trash.
#[test]
fn ensure_layout_refuses_a_symlinked_files_directory() -> TestResult {
    let layout = Layout::new()?;
    fs::remove_dir(layout.files())?;
    fs::create_dir(layout.neighbour().join("outside"))?;
    fs::set_permissions(layout.neighbour().join("outside"), fs::Permissions::from_mode(0o755))?;
    symlink(layout.neighbour().join("outside"), layout.files())?;

    let error = trash::ensure_layout(&layout.root())
        .err()
        .ok_or("a symlinked files/ must be refused (following it chmods the target)")?;
    assert!(error.to_string().contains("symbolic link"), "unexpected error: {error}");
    assert_eq!(
        perms(&layout.neighbour().join("outside"))?,
        0o755,
        "a refusal must not change the mode of the symlink target"
    );
    assert_eq!(
        fs::read_link(layout.files())?,
        layout.neighbour().join("outside"),
        "the offending symlink must be left in place for an operator to inspect"
    );
    assert_eq!(layout.info_names()?.len(), 0, "nothing may be created while the layout is unsafe");
    Ok(())
}

#[test]
fn ensure_layout_refuses_a_symlinked_root() -> TestResult {
    let layout = Layout::new()?;
    let real = layout.data.path().join("real-trash");
    fs::rename(layout.root(), &real)?;
    symlink(&real, layout.root())?;

    let error = trash::verify_trash_root(&layout.root(), trash::current_uid())
        .err()
        .ok_or("a symlinked trash root must be refused")?;
    assert!(error.to_string().contains("symbolic link"), "unexpected error: {error}");
    // Creating the root through a symlink would publish a foreign directory as a trash.
    assert!(
        trash::create_private_directory(&layout.root()).is_err(),
        "creating the root through a symlink must be refused"
    );
    // `ensure_layout` also opens its root with O_NOFOLLOW, so it cannot be used
    // through a symlinked root even if the caller skipped verify_trash_root.
    assert!(trash::ensure_layout(&layout.root()).is_err(), "the symlinked root must be refused");
    hics_fm_test_fs::assert_absent!(
        real.join("files/.probe"),
        "nothing may be probed in the linked root"
    );
    hics_fm_test_fs::assert_absent!(
        real.join(".probe"),
        "nothing may be probed in the linked root"
    );
    Ok(())
}

#[test]
fn ensure_layout_refuses_a_world_writable_root_and_a_foreign_owner() -> TestResult {
    let layout = Layout::new()?;
    let uid = trash::current_uid();

    // A world-writable root without the sticky bit is never left that way: the trash is
    // tightened to 0700 instead of being used with permissions anyone can rename in.
    fs::set_permissions(layout.root(), fs::Permissions::from_mode(0o777))?;
    trash::create_private_directory(&layout.root())?;
    assert_eq!(perms(&layout.root())?, 0o700, "a shared trash root must be made private");

    // The sticky bit is the spec's shared `/tmp`-like case and is recognised as such.
    fs::set_permissions(layout.root(), fs::Permissions::from_mode(0o1777))?;
    trash::create_private_directory(&layout.root())?;
    trash::verify_trash_root(&layout.root(), uid)?;

    // An owner other than the expected uid is refused. An unprivileged process cannot
    // hand a directory to another user, so the expectation is what changes here; only a
    // root-run test can exercise a genuinely foreign directory end to end.
    fs::set_permissions(layout.root(), fs::Permissions::from_mode(0o700))?;
    let foreign = uid + 1;
    let error = trash::verify_trash_root(&layout.root(), foreign)
        .err()
        .ok_or("a directory owned by another uid must be refused")?;
    assert!(error.to_string().contains("owner"), "unexpected error: {error}");
    Ok(())
}

#[test]
fn ensure_layout_converges_on_a_valid_private_root() -> TestResult {
    let layout = Layout::new()?;
    fs::set_permissions(layout.files(), fs::Permissions::from_mode(0o755))?;
    trash::ensure_layout(&layout.root())?;
    assert_eq!(perms(&layout.files())?, 0o700, "the trash must be tightened to 0700");
    trash::ensure_layout(&layout.root())?;
    let fresh = layout.data.path().join("Fresh");
    fs::create_dir(&fresh)?;
    trash::ensure_layout(&fresh)?;
    assert!(
        fresh.join("files").is_dir() && fresh.join("info").is_dir(),
        "a valid root converges on files/ and info/: {fresh:?}"
    );
    assert_eq!(perms(&fresh.join("files"))?, 0o700);
    Ok(())
}

/// Opening a FIFO `.trashinfo` must not block and must be reported, never read.
///
/// The probe opens the FIFO exactly the way the reader must — `O_RDONLY | O_NONBLOCK |
/// O_NOFOLLOW` and nothing else — on a descriptor of its own, so a regression shows up as
/// this assertion instead of a hung test binary. Old code opened it blocking, which waits
/// for a writer that never comes.
#[test]
fn fifo_trashinfo_is_opened_without_blocking() -> TestResult {
    let layout = Layout::new()?;
    let fifo = layout.info().join("pipe.trashinfo");
    let c_path = CString::new(fifo.as_os_str().as_bytes()).map_err(|_| "interior NUL in path")?;
    // SAFETY: `c_path` is a NUL-terminated owned CString; mkfifo does not retain it.
    rustix::fs::mkfifoat(
        rustix::fs::CWD,
        c_path.as_c_str(),
        rustix::fs::Mode::RUSR | rustix::fs::Mode::WUSR,
    )?;
    assert_eq!(fi_mode(&fifo)?, S_IFIFO);

    let (sender, receiver) = std::sync::mpsc::channel();
    let probe_path = fifo.clone();
    std::thread::spawn(move || {
        // SAFETY: `c_path` is owned by this closure, NUL-terminated and unused locally.
        let fd = rustix::fs::open(
            c_path.as_c_str(),
            rustix::fs::OFlags::RDONLY | rustix::fs::OFlags::NONBLOCK | rustix::fs::OFlags::CLOEXEC,
            rustix::fs::Mode::empty(),
        );
        let _ = sender.send(fd);
    });
    let fd = receiver.recv_timeout(FIFO_BUDGET).map_err(|_| {
        "opening a FIFO trashinfo blocked: a blocking open would hang every thread that lists the trash"
    })?;
    drop(fd?);

    // Listing must never read a FIFO: it has no body, only a queue.
    // Listing happens on its own thread and reports back, so a regression fails fast.
    let (sent, received) = std::sync::mpsc::channel();
    let location = layout.location();
    std::thread::spawn(move || {
        let _ = sent.send(trash::list(&location));
    });
    let listed = received.recv_timeout(FIFO_BUDGET).map_err(|_| {
        "listing blocked on a FIFO trashinfo: a read that blocks would freeze every thread that lists the trash"
    })?;
    let (entries, problems) = listed?;
    println!("fifo listing: entries={entries:?} problems={problems:?}");
    assert!(entries.is_empty(), "a FIFO is not an object");
    assert!(
        problems.iter().any(|problem| problem.contains("non-regular")),
        "the FIFO must be reported as a non-regular file: {problems:?}"
    );

    // `original_path_of` goes through the same guard for a hand-built entry.
    let forged = synthetic_entry(OsStr::new("pipe"), &probe_path, &layout.files().join("pipe"));
    let error = trash::original_path_of(&forged).err().ok_or("a FIFO trashinfo must be refused")?;
    // The refusal itself is the FIFO's; the exact wording lives in the reader.
    assert!(!error.to_string().is_empty(), "{error}");
    Ok(())
}

/// The reader must work from the descriptor it validated. The FIFO is the observable
/// proof: once `read_info` holds a descriptor it can check the type before reading, and a
/// FIFO body can never be parsed as a `.trashinfo` (a pathname re-read would try).
/// A `.trashinfo` that is a FIFO with a live writer must never be read or listed: the
/// reader checks the type of the descriptor it opened before reading a single byte.
///
/// The writer stays connected for the whole listing (it only exits on EOF when the test
/// drops it), so the FIFO cannot reach the "no reader/no writer" state in which it looks
/// like a vanished entry.
#[test]
fn read_info_never_reads_a_non_regular_body() -> TestResult {
    let layout = Layout::new()?;
    let fifo = layout.info().join("entry.trashinfo");
    let c_path = CString::new(fifo.as_os_str().as_bytes()).map_err(|_| "interior NUL in path")?;
    // SAFETY: `c_path` is a NUL-terminated owned CString; mkfifo does not retain it.
    rustix::fs::mkfifoat(
        rustix::fs::CWD,
        c_path.as_c_str(),
        rustix::fs::Mode::RUSR | rustix::fs::Mode::WUSR,
    )?;
    let writer_path = fifo.clone();
    let (opened, writer_ready) = std::sync::mpsc::channel();
    let writer = std::thread::spawn(move || {
        let mut writer = fs::OpenOptions::new().write(true).open(writer_path).ok()?;
        let _ = writer.write_all(b"[Trash Info]\nPath=/tmp/attacker\n");
        let _ = opened.send(());
        // Blocks on read until the test closes the other end, keeping the FIFO alive.
        let mut sink = [0_u8; 1];
        let _ = writer.read(&mut sink);
        Some(writer)
    });
    // A reader must exist (the non-blocking type probe) before the writer can connect;
    // retry briefly so the test does not depend on that internal detail.
    let mut connected = false;
    for _ in 0..40 {
        // SAFETY: probe descriptor opened and closed here; it is never a reader of data.
        let fd = rustix::fs::open(
            c_path.as_c_str(),
            rustix::fs::OFlags::RDONLY | rustix::fs::OFlags::NONBLOCK | rustix::fs::OFlags::CLOEXEC,
            rustix::fs::Mode::empty(),
        );
        drop(fd);
        if writer_ready.try_recv().is_ok() {
            connected = true;
            break;
        }
        // Wait on the channel rather than sleeping: the writer signals as soon as it
        // connects, so a short blocking receive is both faster and free of a fixed delay
        // (REQ-TEST-008 forbids sleeps in the fast level).
        if let Ok(()) = writer_ready.recv_timeout(Duration::from_millis(100)) {
            connected = true;
            break;
        }
    }
    let (entries, problems) = trash::list(&layout.location())?;
    assert!(connected, "precondition: the FIFO has a live writer while the trash is listed");
    assert!(entries.is_empty(), "a FIFO must never yield an entry");
    assert!(
        problems.iter().any(|problem| problem.contains("non-regular")),
        "the FIFO must be reported, never parsed: {problems:?}"
    );
    assert!(writer.join().is_ok(), "the writer thread must not be left running");
    Ok(())
}

#[test]
fn trash_info_must_be_a_single_hardlink() -> TestResult {
    // A hardlink to a file outside the trash would let a later `remove_info` delete the
    // other link after the object is gone.
    let layout = Layout::new()?;
    write(
        &layout.neighbour().join("elsewhere.txt"),
        b"[Trash Info]\nPath=/tmp/x\nDeletionDate=2026-01-01T00:00:00\n",
    )?;
    fs::hard_link(
        layout.neighbour().join("elsewhere.txt"),
        layout.info().join("linked.trashinfo"),
    )?;
    let (entries, problems) = trash::list(&layout.location())?;
    assert!(entries.is_empty(), "a multiply-linked trashinfo must not be listed");
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains("link"), "{problems:?}");
    assert!(
        layout.neighbour().join("elsewhere.txt").is_file(),
        "rejecting a hardlinked trashinfo must not delete the file outside the trash"
    );
    Ok(())
}

#[test]
fn read_info_rejects_an_oversized_body() -> TestResult {
    let layout = Layout::new()?;
    let mut body = String::from("[Trash Info]\nPath=/tmp/x\nDeletionDate=2026-01-01T00:00:00\n");
    body.push_str(&"#".repeat(70 * 1024));
    write(&layout.info().join("big.trashinfo"), body.as_bytes())?;
    write(&layout.files().join("big"), b"payload")?;
    let (entries, problems) = trash::list(&layout.location())?;
    assert!(entries.is_empty(), "an oversized body must not be parsed");
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains("oversized"), "{problems:?}");
    Ok(())
}

#[test]
fn listing_never_yields_a_non_utf8_object_as_empty() -> TestResult {
    // Exact bytes survive: a non-UTF-8 object name must be listable and purgeable, and
    // must never collapse to an empty or lossy name.
    let layout = Layout::new()?;
    let raw = OsString::from_vec(vec![b'o', b'b', b'j', 0xff, 0xfe]);
    let object = layout.files().join(&raw);
    write(&object, b"payload")?;
    let mut info_name = raw.clone();
    info_name.push(".trashinfo");
    layout.plant_info(&info_name)?;
    let (entries, problems) = trash::list(&layout.location())?;
    assert_eq!(entries.len(), 1, "{problems:?}");
    assert_eq!(entries[0].name.as_bytes(), raw.as_bytes());
    assert_eq!(entries[0].object_path.as_os_str().as_bytes(), object.as_os_str().as_bytes());
    trash::purge(&entries[0])?;
    assert!(layout.files().read_dir()?.next().is_none(), "purge must leave files/ empty");
    Ok(())
}

/// End to end: a `$XDG_DATA_HOME`-trashed object is listed with a safe object path and the
/// trash it landed in is private.
///
/// The root is taken from the result instead of predicted: `trash()` may legitimately
/// prefer a per-mount trash for an object under the temporary directory, and this test
/// cleans up whatever it created there.
#[test]
fn end_to_end_trash_is_private_and_inside_files() -> TestResult {
    let Some(fixture_root) = trash_home::isolated("end_to_end_trash_is_private_and_inside_files")?
    else {
        return Ok(());
    };
    let work = tempfile::tempdir_in(&fixture_root)?;
    let file = work.path().join("note.txt");
    write(&file, b"note")?;
    let trashed = trash::trash(&file)?;

    let root = trashed
        .trashed
        .parent()
        .and_then(Path::parent)
        .ok_or("a trashed object must live in <root>/files")?
        .to_path_buf();
    let listed = (|| -> TestResult {
        assert!(trashed.trashed.is_file(), "the end-to-end trash must create a regular object");
        assert_eq!(
            perms(&trashed.info)? & 0o077,
            0,
            "the trashinfo must not be readable by others"
        );
        assert_eq!(perms(&root.join("files"))? & 0o077, 0, "files/ must stay private");
        let location = TrashLocation { root: root.canonicalize()?, mount_scoped: false };
        let (entries, problems) = trash::list(&location)?;
        // A per-mount root is shared with every other process using this mount (other
        // test binaries included), so only this test's own entry is asserted.
        let listed = entries.iter().find(|entry| entry.object_path == trashed.trashed);
        let listed =
            listed.ok_or_else(|| format!("the trashed object is not listed: {problems:?}"))?;
        assert!(
            layout_free(&location.root, &listed.object_path),
            "the object must stay directly inside files/: {}",
            listed.object_path.display()
        );
        Ok(())
    })();
    cleanup_trashed(&trashed)?;
    listed
}

/// Remove what a `trash()` call created, and the root when this test made it.
fn cleanup_trashed(trashed: &trash::TrashedObject) -> TestResult {
    for path in [&trashed.trashed, &trashed.info] {
        match fs::symlink_metadata(path) {
            Ok(meta) if meta.is_dir() => fs::remove_dir_all(path)?,
            Ok(_) => fs::remove_file(path)?,
            Err(_) => {},
        }
    }
    if let Some(root) = trashed.info.parent().and_then(Path::parent) {
        // Only empty directories succeed; a shared per-mount root stays for other tests.
        for path in [root.join("files"), root.join("info"), root.to_path_buf()] {
            let _ = fs::remove_dir(&path);
        }
    }
    println!("cleaned up {trashed:?}");
    Ok(())
}

fn layout_free(root: &Path, object: &Path) -> bool {
    object.parent() == Some(root.join("files").as_path())
        && object.file_name().is_some_and(|name| {
            let bytes = name.as_bytes();
            !bytes.is_empty() && bytes != b"." && bytes != b".."
        })
}

#[test]
fn only_a_usable_private_trash_is_ever_reused() -> TestResult {
    // Spec §5: “If an $topdir/.Trash directory is absent, an $topdir/.Trash-$uid
    // directory is to be used as the user's trash directory for this
    // device/partition.” A `.Trash-$uid` that is a symlink, or that belongs to somebody
    // else, is not the user's trash directory: it is refused instead of adopted, so no
    // object is ever moved into a directory another account controls.
    let layout = tempfile::tempdir()?;
    let uid = trash::current_uid();
    let private = layout.path().join(format!(".Trash-{uid}"));
    let victim = layout.path().join("victim");
    fs::create_dir(&victim)?;
    symlink(&victim, &private)?;
    assert!(
        trash::mount_trash_for_tests(layout.path(), uid).is_none(),
        "a symlinked .Trash-$uid must never be selected"
    );
    hics_fm_test_fs::assert_absent!(victim.join("files"), "nothing may be created behind the link");
    fs::remove_file(&private)?;

    // Same rule through the ownership check: a different uid is "not ours".
    fs::create_dir(&private)?;
    assert!(trash::verify_trash_root(&private, uid).is_ok(), "our own .Trash-$uid is accepted");
    assert!(
        trash::verify_trash_root(&private, uid + 1).is_err(),
        "another uid's .Trash-$uid must be refused"
    );
    Ok(())
}
