//! Desktop discovery and argument preparation. Run only on the blocking pool.
use gio::{AppInfo, DesktopAppInfo, glib, prelude::*};
use hics_fm_backend_local::PreparedFile;
use std::{
    ffi::{OsStr, OsString},
    io,
    os::unix::{ffi::OsStrExt, fs::MetadataExt},
    path::{Path, PathBuf},
};

#[derive(Debug, PartialEq)]
struct Application {
    id: String,
    name: String,
    entry: PathBuf,
    icon: Option<String>,
    exec: String,
    terminal: bool,
    cwd: Option<PathBuf>,
    actions: Vec<(String, String)>,
}

fn invalid(reason: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, reason.to_owned())
}

fn executable(word: &OsStr) -> Option<PathBuf> {
    let path = Path::new(word);
    if word.is_empty() || (!path.is_absolute() && word.as_bytes().contains(&b'/')) {
        return None;
    }
    glib::find_program_in_path(path).filter(|p| p.is_absolute() && p.is_file())
}

fn trusted(path: &Path) -> bool {
    let Ok(meta) = path.symlink_metadata() else { return false };
    let user_entry = path.starts_with(glib::user_data_dir()) || path.starts_with(glib::home_dir());
    meta.is_file()
        && meta.len() <= 1024 * 1024
        && meta.mode() & 0o022 == 0
        && (meta.uid() == rustix::process::geteuid().as_raw() || (!user_entry && meta.uid() == 0))
}

#[path = "launch_environment.rs"]
mod launch_environment;
use launch_environment::environment;

async fn reap(pid: rustix::process::Pid) {
    use rustix::process::{PidfdFlags, WaitOptions, pidfd_open, waitpid};
    if let Ok(fd) = pidfd_open(pid, PidfdFlags::empty()) {
        if let Ok(signal) = hics_fm_backend_local::ReactorFd::new(fd) {
            let _ready = signal.readable().await;
        }
    }
    loop {
        match waitpid(Some(pid), WaitOptions::NOHANG) {
            Ok(None) => tokio::time::sleep(std::time::Duration::from_secs(1)).await,
            Err(rustix::io::Errno::INTR) => continue,
            _ => return,
        }
    }
}

impl Application {
    fn read(app: &DesktopAppInfo, mime: &str) -> Option<Self> {
        if !app.should_show()
            || app.is_hidden()
            || !app.supported_types().iter().any(|t| gio::content_type_is_a(mime, t.as_str()))
        {
            return None;
        }
        if let Some(check) = app.string("TryExec") {
            executable(OsStr::new(check.as_str()))?;
        }
        let entry = app.filename()?;
        if !trusted(&entry) {
            return None;
        }
        let key = glib::KeyFile::new();
        key.load_from_file(&entry, glib::KeyFileFlags::NONE).ok()?;
        let actions = app
            .list_actions()
            .iter()
            .take(32)
            .filter_map(|action| {
                let group = format!("Desktop Action {action}");
                let exec = key.string(&group, "Exec").ok()?;
                let label = app.action_name(action);
                (!label.is_empty() && !exec.is_empty())
                    .then(|| (label.to_string(), exec.to_string()))
            })
            .collect();
        Some(Self {
            actions,
            id: app.id()?.to_string(),
            name: app.name().to_string(),
            entry,
            icon: app.string("Icon").map(|s| s.to_string()).filter(|s| !s.is_empty()),
            exec: app.string("Exec")?.to_string(),
            terminal: app.boolean("Terminal"),
            cwd: app.string("Path").map(|p| PathBuf::from(p.as_str())).filter(|p| p.is_absolute()),
        })
    }

    fn expand(&self, files: &[PathBuf]) -> io::Result<Vec<OsString>> {
        self.expand_impl(files, true)
    }

    fn expand_impl(&self, files: &[PathBuf], append: bool) -> io::Result<Vec<OsString>> {
        // Tokenize before substitution. No expansion of variables or shell evaluation.
        let words = glib::shell_parse_argv(&self.exec)
            .map_err(|_| invalid("Invalid Desktop Entry Exec"))?;
        let (program, rest) = words.split_first().ok_or_else(|| invalid("Missing program"))?;
        if program.as_bytes().contains(&b'%') {
            return Err(invalid("Invalid executable"));
        }
        if Path::new(program).file_name().is_some_and(|p| {
            matches!(p.as_bytes(), b"sh" | b"bash" | b"dash" | b"zsh" | b"fish" | b"ksh")
        }) {
            return Err(invalid("Shell launch is not supported"));
        }
        let mut args = vec![
            executable(program).ok_or_else(|| invalid("Application unavailable"))?.into_os_string(),
        ];
        let mut selected = false;
        for word in rest {
            match word.to_str() {
                Some(code @ ("%f" | "%F" | "%u" | "%U")) => {
                    if files.is_empty() {
                        return Err(invalid("Select a file first"));
                    }
                    if selected {
                        return Err(invalid("Duplicate file arguments"));
                    }
                    selected = true;
                    let count = if matches!(code, "%f" | "%u") { 1 } else { files.len() };
                    for file in files.iter().take(count) {
                        if !file.is_absolute() {
                            return Err(invalid("Absolute file required"));
                        }
                        if matches!(code, "%u" | "%U") {
                            args.push(
                                glib::filename_to_uri(file, None)
                                    .map_err(|_| invalid("Invalid URI"))?
                                    .as_str()
                                    .into(),
                            );
                        } else {
                            args.push(file.as_os_str().to_owned());
                        }
                    }
                },
                Some("%c") => args.push(self.name.as_str().into()),
                Some("%k") => args.push(self.entry.as_os_str().to_owned()),
                Some("%i") => {
                    if let Some(icon) = &self.icon {
                        args.extend(["--icon".into(), icon.into()]);
                    }
                },
                Some("%d" | "%D" | "%n" | "%N" | "%v" | "%m") => {},
                Some(value) if !value.replace("%%", "").contains('%') => {
                    args.push(value.replace("%%", "%").into())
                },
                _ => return Err(invalid("Unknown Exec field")),
            }
        }
        if append && !selected && !files.is_empty() {
            args.extend(files.iter().map(|p| p.as_os_str().to_owned()));
        }
        if self.terminal {
            let (term, flag) = [
                ("xdg-terminal-exec", ""),
                ("foot", ""),
                ("konsole", "-e"),
                ("gnome-terminal", "--"),
                ("xterm", "-e"),
            ]
            .into_iter()
            .find_map(|(name, flag)| executable(OsStr::new(name)).map(|p| (p, flag)))
            .ok_or_else(|| invalid("No terminal available"))?;
            if !flag.is_empty() {
                args.insert(0, flag.into());
            }
            args.insert(0, term.into_os_string());
        }
        if let Some(launcher) = executable(OsStr::new("hics-launch")) {
            args.splice(..0, [launcher.into_os_string(), "--".into()]);
        }
        Ok(args)
    }
}

/// Launch the pinned executable itself, never an application entry or shell.
/// The path is re-checked against the prepared descriptor before spawn.
pub(super) fn launch_executable(file: &PreparedFile, path: &Path) -> io::Result<()> {
    let program = executable(path.as_os_str()).ok_or_else(|| invalid("Application unavailable"))?;
    let original = file.file.metadata()?;
    let now = std::fs::metadata(&program)?;
    if (original.dev(), original.ino()) != (now.dev(), now.ino()) {
        return Err(invalid("File changed"));
    }
    let mut args = vec![program.into_os_string()];
    if let Some(launcher) = executable(OsStr::new("hics-launch")) {
        args.splice(..0, [launcher.into_os_string(), "--".into()]);
    }
    let pid = hics_fm_backend_local::spawn_desktop(&args, &environment(), path.parent())?;
    if let Some(id) = rustix::process::Pid::from_raw(pid) {
        tokio::runtime::Handle::current().spawn(reap(id));
    }
    Ok(())
}

pub(super) struct Choices {
    path: PathBuf,
    mime: String,
    apps: Vec<Application>,
    default: Option<String>,
    explicit: Option<String>,
}

// GIO computes associations (including inherited types and removals). Only
// use the product's alphabetical fallback when no explicit handler applies.
fn preferred(mime: &str, apps: &[Application]) -> Option<String> {
    let desktops = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    let roots = std::iter::once(glib::user_config_dir()).chain(glib::system_config_dirs()).chain(
        std::iter::once(glib::user_data_dir())
            .chain(glib::system_data_dirs())
            .map(|dir| dir.join("applications")),
    );
    for root in roots {
        let names = desktops
            .split(':')
            .filter(|d| !d.is_empty() && !d.contains('/'))
            .map(|d| format!("{}-mimeapps.list", d.to_ascii_lowercase()))
            .chain(std::iter::once("mimeapps.list".into()));
        for name in names {
            let path = root.join(name);
            if !path.metadata().is_ok_and(|m| m.is_file() && m.len() <= 4 * 1024 * 1024) {
                continue;
            }
            let key = glib::KeyFile::new();
            if key.load_from_file(path, glib::KeyFileFlags::NONE).is_err() {
                continue;
            }
            if let Ok(ids) = key.string_list("Default Applications", mime) {
                for id in ids.iter() {
                    if let Some(app) = apps.iter().find(|app| app.id == id.as_str()) {
                        return Some(app.id.clone());
                    }
                }
            }
        }
    }
    None
}

impl Choices {
    pub(super) fn discover(path: PathBuf) -> Option<Self> {
        if Path::new("/.flatpak-info").exists()
            || ["FLATPAK_ID", "SNAP", "SNAP_NAME"].iter().any(|k| std::env::var_os(k).is_some())
        {
            return None;
        }
        let mime = gio::content_type_guess(Some(&path), &[]).0.to_string();
        let mut apps = AppInfo::all_for_type(&mime)
            .into_iter()
            .filter_map(|a| Application::read(a.downcast_ref::<DesktopAppInfo>()?, &mime))
            .take(256)
            .collect::<Vec<_>>();
        let explicit = preferred(&mime, &apps);
        let default = explicit
            .clone()
            .or_else(|| apps.iter().min_by_key(|app| &app.entry).map(|app| app.id.clone()));
        apps.sort_by_key(|a| Some(&a.id) != default.as_ref());
        Some(Self { path, mime, apps, default, explicit })
    }

    pub(super) fn default_index(&self) -> Option<i32> {
        let id = self.explicit.as_ref()?;
        self.apps.iter().position(|a| &a.id == id).and_then(|i| i32::try_from(i).ok())
    }

    pub(super) fn json(&self) -> String {
        let rows:Vec<_>=self.apps.iter().map(|a|serde_json::json!({
            "name":a.name,"id":a.id,"defaultApp":Some(&a.id)==self.default.as_ref(),"terminal":a.terminal, "actions":a.actions.iter().map(|(name,_)|name).collect::<Vec<_>>()
        })).collect();
        serde_json::json!({"mime":self.mime,"rows":rows}).to_string()
    }

    pub(super) fn launch(
        self,
        file: PreparedFile,
        index: usize,
        remember: bool,
        action: Option<usize>,
        token: &tokio_util::sync::CancellationToken,
    ) -> io::Result<bool> {
        let app = self.apps.get(index).ok_or_else(|| invalid("Choose an application"))?;
        let live =
            DesktopAppInfo::new(&app.id).ok_or_else(|| invalid("Application unavailable"))?;
        if Application::read(&live, &self.mime).as_ref() != Some(app) {
            return Err(invalid("Application changed"));
        }
        let files = std::slice::from_ref(&self.path);
        let args = if let Some(i) = action {
            let mut selected = Application::read(&live, &self.mime)
                .ok_or_else(|| invalid("Application changed"))?;
            selected.exec =
                app.actions.get(i).ok_or_else(|| invalid("Action unavailable"))?.1.clone();
            selected.expand_impl(files, false)?
        } else {
            app.expand(files)?
        };
        let original = file.file.metadata()?;
        let now = std::fs::metadata(&self.path)?;
        if (original.dev(), original.ino()) != (now.dev(), now.ino()) {
            return Err(invalid("File changed"));
        }
        if token.is_cancelled() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let pid = hics_fm_backend_local::spawn_desktop(&args, &environment(), app.cwd.as_deref())?;
        if let Some(id) = rustix::process::Pid::from_raw(pid) {
            tokio::runtime::Handle::current().spawn(reap(id));
        }
        Ok(!remember || live.set_as_default_for_type(&self.mime).is_ok())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::ffi::OsStringExt;

    fn editor(exec: &str) -> Application {
        Application {
            id: "viewer.desktop".into(),
            name: "Viewer %f".into(),
            entry: "/test/example viewer.desktop".into(),
            icon: Some("viewer icon".into()),
            exec: format!("/usr/bin/true {exec}"),
            terminal: false,
            cwd: None,
            actions: Vec::new(),
        }
    }

    #[test]
    fn exec_preserves_hostile_paths_as_opaque_arguments() -> io::Result<()> {
        let first = PathBuf::from("/test/a b;$(echo bad) ' \" $HOME\n");
        let second = PathBuf::from(OsString::from_vec(b"/test/\xff".to_vec()));
        let files = [first.clone(), second.clone()];
        let args = editor(r#""two words" %% %i %c %k %F"#).expand(&files)?;
        let expected: Vec<OsString> = vec![
            "two words".into(),
            "%".into(),
            "--icon".into(),
            "viewer icon".into(),
            "Viewer %f".into(),
            "/test/example viewer.desktop".into(),
            first.clone().into_os_string(),
            second.into_os_string(),
        ];
        assert!(args.ends_with(&expected), "Exec lost an argument boundary: {args:?}");
        let single = editor("%f").expand(&files)?;
        assert_eq!(single.last(), Some(&first.into_os_string()), "single selection expanded twice");
        Ok(())
    }

    #[test]
    fn exec_uri_codes_encode_each_selection_once() -> io::Result<()> {
        let files = [PathBuf::from("/test/a %"), PathBuf::from("/test/b#c")];
        let first = OsString::from("file:///test/a%20%25");
        assert_eq!(editor("%u").expand(&files)?.last(), Some(&first), "unexpected single URI");
        let mut no_icon = editor("%i %U");
        no_icon.icon = None;
        let argv = no_icon.expand(&files)?;
        assert!(argv.ends_with(&[first, OsString::from("file:///test/b%23c")]), "wrong URI order");
        assert!(!argv.iter().any(|a| a == "--icon"), "empty icon was passed");
        Ok(())
    }

    #[test]
    fn exec_requires_nonempty_selection_and_valid_fields() {
        for code in ["%f", "%F", "%u", "%U"] {
            let error = editor(code).expand(&[]).err().map(|e| e.to_string());
            assert_eq!(
                error.as_deref(),
                Some("Select a file first"),
                "missing selection for {code}"
            );
        }
        for field in ["%X", "%f %u", "--file=%F", "\"unterminated"] {
            assert!(editor(field).expand(&["/file".into()]).is_err(), "unexpected launch: {field}");
        }
    }
}
