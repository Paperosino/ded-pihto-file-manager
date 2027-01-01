//! Experimental v1 declarative actions. Only trusted, non-recursive system
//! helpers receive the explicitly granted selection, never a backend or handle.
use hics_fm_core::Uri;
use rustix::fs::{Mode, OFlags, openat};
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    ffi::OsString,
    fs::{self, File},
    io::{self, Read},
    os::unix::{ffi::OsStringExt, fs::MetadataExt},
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tokio::{io::AsyncReadExt, process::Command};
use zeroize::Zeroizing;

mod builder;
pub use builder::{ActionFilter, PreparedAction};
mod signed;

const LIMIT: usize = 65536;
const DEADLINE: Duration = Duration::from_secs(2);

const BUILTIN: &str = r#"
[plugin]
id="org.hics.filename"
name="HICS Files"
version="1.0"
author="HICS"
api_version="1.0"
abi=1
permissions=["spawn:basename","read:path"]
[[action]]
id="basename"
title="File name"
mime=["text/*","image/*","application/*","inode/*","audio/*","video/*"]
schemes=["file"]
program="basename"
argv=[{selection="path"}]
"#;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    plugin: Plugin,
    action: Vec<Action>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Plugin {
    id: String,
    name: String,
    api_version: String,
    #[serde(default)]
    author: String,
    #[serde(default)]
    version: String,
    #[serde(skip)]
    source: &'static str,
    abi: u32,
    permissions: Vec<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Action {
    id: String,
    title: String,
    mime: Vec<String>,
    schemes: Vec<String>,
    program: String,
    argv: Vec<Argument>,
    #[serde(skip)]
    consent: Option<Vec<String>>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
enum Argument {
    Literal(String),
    Selection(Field),
}
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Field {
    Path,
    Uri,
}

/// A serializable menu entry. Only the host can grant permissions.
///
/// ```
/// use hics_fm_api::unstable::actions::*;
/// let menu = MenuEntry {
///     plugin: "reports", name: "Reports", action: "count", title: "Count",
///     author: "", version: "1", source: "system", api_version: "1",
///     disabled: false, permissions: &[],
/// };
/// assert_eq!(serde_json::to_value(&menu)?["action"], "count");
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(serde::Serialize)]
pub struct MenuEntry<'a> {
    /// Stable plugin identifier.
    pub plugin: &'a str,
    /// Plugin display name, always render as plain text.
    pub name: &'a str,
    /// Action identifier within the plugin.
    pub action: &'a str,
    /// Plain text menu caption.
    pub title: &'a str,
    /// Author as declared, empty if unknown.
    pub author: &'a str,
    /// Release version as declared, empty if unknown.
    pub version: &'a str,
    /// Origin assigned by the host, never by the manifest.
    pub source: &'static str,
    /// Version of the action protocol.
    pub api_version: &'a str,
    /// Disabled for this session after three failures.
    pub disabled: bool,
    /// Requested capabilities, never implicitly granted.
    pub permissions: &'a [String],
}

/// A catalog is an immutable snapshot. No enablement or consent survives a rescan.
///
/// ```
/// use hics_fm_api::unstable::actions::*;
/// use hics_fm_core::Uri;
/// let catalog = Catalog::default();
/// let uri = Uri::from_absolute_bytes(b"/reports")?;
/// assert!(catalog.matching(&uri, "inode/directory").is_empty());
/// assert!(catalog.rejected().is_empty());
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Default)]
pub struct Catalog {
    plugins: BTreeMap<String, Manifest>,
    host: ActionHost,
    rejected: Vec<String>,
}

/// Session-owned failure counters. Rescanning does not unblock a crashed extension.
#[derive(Clone, Default)]
// LOCK: Host clones share failure counts. Concurrent increments must not lose failures.
///
/// ```
/// use hics_fm_api::unstable::actions::*;
/// let host = ActionHost::default();
/// let pending_scan = host.discover();
/// // Discard the request before polling to avoid reading the host's XDG data.
/// drop(pending_scan);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
// LOCK: Host clones share failure counts. Concurrent increments must not lose failures.
pub struct ActionHost(std::sync::Arc<std::sync::Mutex<BTreeMap<String, u8>>>);

/// Immutable view used to build arguments after checking the corresponding grants.
/// The child receives only owned copies of the permitted fields.
///
/// ```
/// use hics_fm_api::unstable::actions::*;
/// use hics_fm_core::Uri;
/// let uri = Uri::from_absolute_bytes(b"/notes")?;
/// let selection: &dyn ActionSelection = &uri;
/// assert_eq!(selection.local_path(), Some(&b"/notes"[..]));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub trait ActionSelection: Send + Sync {
    /// Local POSIX path, if applicable.
    fn local_path(&self) -> Option<&[u8]>;
    /// Encoded resource identifier.
    fn encoded_uri(&self) -> &str;
}

struct CommandSpec {
    program: &'static str,
    args: Vec<OsString>,
}

impl Manifest {
    fn parse(text: &str) -> Result<Self, &'static str> {
        Self::validate(toml::from_str(text).map_err(|_| "invalid plugin.toml")?)
    }

    fn validate(mut value: Self) -> Result<Self, &'static str> {
        let p = &value.plugin;
        if p.api_version != "1.0" {
            return Err("unsupported api_version (expected 1.0)");
        }
        if p.abi != 1 {
            return Err("unsupported ABI (expected 1)");
        }
        if !identifier(&p.id)
            || p.name.trim().is_empty()
            || value.action.is_empty()
            || value.action.len() > 64
        {
            return Err("invalid plugin identity or action count");
        }
        if p.permissions.iter().any(|v| {
            !matches!(
                v.as_str(),
                "read:path" | "read:uri" | "spawn:basename" | "spawn:dirname" | "spawn:printf"
            )
        }) {
            return Err("unknown permission");
        }
        for (i, a) in value.action.iter().enumerate() {
            if !identifier(&a.id)
                || a.title.trim().is_empty()
                || value.action.iter().take(i).any(|other| other.id == a.id)
                || a.mime.is_empty()
                || !a.mime.iter().all(|m| valid_mime(m, true))
                || a.schemes.is_empty()
                || !a.schemes.iter().all(|s| matches!(s.as_str(), "file" | "archive"))
                || a.argv.is_empty()
                || a.argv.len() > 64
                || !matches!(a.program.as_str(), "basename" | "dirname" | "printf")
                || a.argv.iter().any(|arg| match arg {
                    Argument::Literal(s) => s.contains('\0'),
                    Argument::Selection(Field::Path) => a.schemes.iter().any(|s| s != "file"),
                    _ => false,
                })
            {
                return Err("invalid action or filters");
            }
        }
        for action in &mut value.action {
            action.consent = action.scope(&p.permissions);
        }
        Ok(value)
    }
}

impl ActionHost {
    fn disabled(&self, id: &str) -> bool {
        let counts = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        counts.get(id).copied().unwrap_or(0) >= 3
    }

    async fn guarded(
        &self,
        id: &str,
        work: impl Future<Output = io::Result<Vec<u8>>>,
    ) -> io::Result<Vec<u8>> {
        if self.disabled(id) {
            return Err(io::Error::other("action disabled"));
        }
        let mut work = std::pin::pin!(work);
        let result = std::future::poll_fn(|cx| {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work.as_mut().poll(cx)))
                .unwrap_or_else(|_| {
                    std::task::Poll::Ready(Err(io::Error::other("action panicked")))
                })
        })
        .await;
        if result.is_err() {
            let mut counts = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let n = counts.entry(id.to_owned()).or_default();
            *n = n.saturating_add(1);
        }
        result
    }

    /// Reload the catalog while retaining this host's failure counters.
    ///
    /// # Errors
    /// Reports scan errors or an unavailable host.
    pub async fn discover(&self) -> io::Result<Catalog> {
        let host = self.clone();
        tokio::task::spawn_blocking(move || {
            let mut catalog = Catalog { host, ..Catalog::default() };
            catalog.register("builtin", "org.hics.filename", Manifest::parse(BUILTIN));
            catalog.load_roots()?;
            Ok(catalog)
        })
        .await?
    }
}

impl Catalog {
    /// Scan installed manifests off the caller's event loop. System IDs take precedence.
    ///
    /// # Errors
    /// Reports scan or worker failures.
    pub async fn discover() -> io::Result<Self> {
        ActionHost::default().discover().await
    }

    fn register(
        &mut self,
        source: &'static str,
        name: &str,
        result: Result<Manifest, &'static str>,
    ) {
        match result {
            Ok(mut m) if !self.plugins.contains_key(&m.plugin.id) => {
                m.plugin.source = source;
                self.plugins.insert(m.plugin.id.clone(), m);
            },
            Ok(_) => self.rejected.push(format!("{name}: duplicate ID")),
            Err(reason) => self.rejected.push(format!("{name}: {reason}")),
        }
    }

    fn load_roots(&mut self) -> io::Result<()> {
        self.scan(Path::new("/usr/lib/hics-fm/plugins"), true)?;
        let absolute = |key| std::env::var_os(key).map(PathBuf::from).filter(|p| p.is_absolute());
        if let Some(data) =
            absolute("XDG_DATA_HOME").or_else(|| absolute("HOME").map(|h| h.join(".local/share")))
        {
            self.scan(&data.join("hics-fm/plugins"), false)?;
        }
        Ok(())
    }

    fn scan(&mut self, path: &Path, system: bool) -> io::Result<()> {
        use std::os::unix::fs::OpenOptionsExt;
        let flags = OFlags::DIRECTORY | OFlags::NOFOLLOW;
        let root = match File::options()
            .read(true)
            .custom_flags(i32::try_from(flags.bits()).map_err(|_| io::ErrorKind::InvalidInput)?)
            .open(path)
        {
            Ok(f) => f,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e),
        };
        let mut entries = fs::read_dir(path)?.take(257).collect::<io::Result<Vec<_>>>()?;
        if entries.len() > 256 {
            return Err(io::Error::other("too many plugin entries"));
        }
        entries.sort_by_key(|e| e.file_name());
        let mut budget = signed::Budget::default();
        for (index, entry) in entries.into_iter().enumerate() {
            let name = entry.file_name();
            let result = read_manifest(&root, &name, system)
                .map_err(|_| "unreadable manifest")
                .and_then(|(folder, text)| {
                    let source =
                        std::str::from_utf8(&text).map_err(|_| "invalid manifest encoding")?;
                    if signed::has_artifacts(&folder) {
                        budget.load(&folder, system, source)
                    } else {
                        Manifest::parse(source)
                    }
                });
            self.register(
                if system { "system" } else { "user" },
                &format!("entry #{}", index + 1),
                result,
            );
        }
        Ok(())
    }

    /// Rejected entries contain no manifest text or selected paths.
    pub fn rejected(&self) -> &[String] {
        &self.rejected
    }

    /// List matching (plugin ID, name, action ID, title, requested permissions).
    pub fn matching<'a>(&'a self, uri: &Uri, mime: &str) -> Vec<MenuEntry<'a>> {
        let mut rows = Vec::new();
        for m in self.plugins.values() {
            let p = &m.plugin;
            for a in &m.action {
                let Some(permissions) = a.consent.as_deref() else { continue };
                if a.applies(uri, mime) {
                    rows.push(MenuEntry {
                        plugin: &p.id,
                        name: &p.name,
                        action: &a.id,
                        title: &a.title,
                        permissions,
                        source: p.source,
                        version: &p.version,
                        author: &p.author,
                        api_version: &p.api_version,
                        disabled: self.host.disabled(&p.id),
                    });
                }
            }
        }
        rows
    }

    /// Enable exactly one action for this invocation. Grants are checked against
    /// the manifest again when materializing the command. No ambient permissions.
    ///
    /// # Errors
    /// Rejects unknown or inapplicable actions, insufficient grants and helper failures.
    pub async fn invoke_once(
        &self,
        plugin: &str,
        action: &str,
        uri: &Uri,
        mime: &str,
        grants: &[String],
    ) -> io::Result<Vec<u8>> {
        let m = self.plugins.get(plugin).ok_or(io::ErrorKind::NotFound)?;
        let a = m.action.iter().find(|a| a.id == action).ok_or(io::ErrorKind::NotFound)?;
        if !a.applies(uri, mime) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let required = a.consent.as_ref().ok_or(io::ErrorKind::PermissionDenied)?;
        if grants.len() != required.len() || !required.iter().all(|key| grants.contains(key)) {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let spec = a.command(uri, &m.plugin.permissions, grants)?;
        self.host.guarded(plugin, spec.run(DEADLINE)).await
    }
}

impl ActionSelection for Uri {
    fn local_path(&self) -> Option<&[u8]> {
        self.try_local_bytes()
    }
    fn encoded_uri(&self) -> &str {
        self.as_str()
    }
}

impl Action {
    // Retain declaration order for display. Never union sibling permissions.
    fn scope(&self, declared: &[String]) -> Option<Vec<String>> {
        let spawn = format!("spawn:{}", self.program);
        let path = self.argv.iter().any(|a| matches!(a, Argument::Selection(Field::Path)));
        let uri = self.argv.iter().any(|a| matches!(a, Argument::Selection(Field::Uri)));
        let mut keys = Vec::new();
        for key in declared {
            if (key == &spawn || (path && key == "read:path") || (uri && key == "read:uri"))
                && !keys.contains(key)
            {
                keys.push(key.clone());
            }
        }
        (keys.len() == 1 + usize::from(path) + usize::from(uri)).then_some(keys)
    }

    fn applies(&self, uri: &Uri, mime: &str) -> bool {
        valid_mime(mime, false)
            && self.schemes.iter().any(|s| s == uri.scheme().as_str())
            && self.mime.iter().any(|m| {
                m == mime || m.strip_suffix('*').is_some_and(|prefix| mime.starts_with(prefix))
            })
    }

    fn command(
        &self,
        uri: &dyn ActionSelection,
        declared: &[String],
        grants: &[String],
    ) -> io::Result<CommandSpec> {
        self.selection_command(&[uri], declared, grants)
    }

    fn selection_command(
        &self,
        selection: &[&dyn ActionSelection],
        declared: &[String],
        grants: &[String],
    ) -> io::Result<CommandSpec> {
        let check = |key: &str| {
            if declared.iter().any(|v| v == key) && grants.iter().any(|v| v == key) {
                Ok(())
            } else {
                Err(io::ErrorKind::PermissionDenied)
            }
        };
        check(&format!("spawn:{}", self.program))?;
        // Never allow a manifest to select a format string, an option or an interpreter.
        let (program, prefix): (_, &[&str]) = match self.program.as_str() {
            "basename" => ("/usr/bin/basename", &["-a", "--"]),
            "dirname" => ("/usr/bin/dirname", &["--"]),
            "printf" => ("/usr/bin/printf", &["%s\\n"]),
            _ => return Err(io::ErrorKind::PermissionDenied.into()),
        };
        let mut args: Vec<OsString> = prefix.iter().map(OsString::from).collect();
        let mut total = 0;
        for uri in selection {
            for arg in &self.argv {
                let value = match arg {
                    Argument::Literal(value) => OsString::from(value),
                    Argument::Selection(Field::Path) => {
                        check("read:path")?;
                        OsString::from_vec(
                            uri.local_path().ok_or(io::ErrorKind::InvalidInput)?.to_vec(),
                        )
                    },
                    Argument::Selection(Field::Uri) => {
                        check("read:uri")?;
                        OsString::from(uri.encoded_uri())
                    },
                };
                total += value.len();
                if total > LIMIT {
                    return Err(io::ErrorKind::InvalidInput.into());
                }
                args.push(value);
            }
        }
        Ok(CommandSpec { program, args })
    }
}

impl CommandSpec {
    async fn run(self, limit: Duration) -> io::Result<Vec<u8>> {
        let mut child = Command::new(self.program)
            .args(self.args)
            .env_clear()
            .current_dir("/")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()?;
        Self::collect(&mut child, limit).await
    }

    async fn collect(child: &mut tokio::process::Child, limit: Duration) -> io::Result<Vec<u8>> {
        let mut output = child.stdout.take().ok_or(io::ErrorKind::BrokenPipe)?.take(65537);
        let mut bytes = Zeroizing::new(Vec::with_capacity(LIMIT + 1));
        let result = tokio::time::timeout(limit, async {
            output.read_to_end(&mut bytes).await?;
            if bytes.len() > LIMIT {
                return Err(io::ErrorKind::InvalidData.into());
            }
            if !child.wait().await?.success() {
                return Err(io::Error::other("action failed"));
            }
            Ok(std::mem::take(&mut *bytes))
        })
        .await
        .unwrap_or_else(|_| Err(io::ErrorKind::TimedOut.into()));
        if result.is_err() {
            let _kill = child.start_kill();
            child.wait().await?;
        }
        result
    }
}

fn identifier(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.bytes().all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
}

fn valid_mime(value: &str, pattern: bool) -> bool {
    value.split_once('/').is_some_and(|(a, b)| {
        let token = |s: &str| {
            !s.is_empty() && s.bytes().all(|c| c.is_ascii_alphanumeric() || b".+-_".contains(&c))
        };
        token(a) && (token(b) || (pattern && b == "*"))
    })
}

fn read_manifest(
    root: &File,
    name: &std::ffi::OsStr,
    system: bool,
) -> io::Result<(File, Zeroizing<Vec<u8>>)> {
    let flags = OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::RDONLY | OFlags::NONBLOCK;
    let folder = File::from(openat(root, name, flags | OFlags::DIRECTORY, Mode::empty())?);
    let file = File::from(openat(&folder, "plugin.toml", flags, Mode::empty())?);
    for f in [root, &folder, &file] {
        let meta = f.metadata()?;
        if system && (meta.uid() != 0 || meta.mode() & 0o022 != 0) {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
    }
    if !file.metadata()?.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut text = Zeroizing::new(Vec::with_capacity(LIMIT + 1));
    file.take(65537).read_to_end(&mut text)?;
    if text.len() > LIMIT {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok((folder, text))
}

#[cfg(test)]
mod tests {
    //! tests module for actions.
    use super::*;
    use std::os::unix::{fs::symlink, process::ExitStatusExt};

    const GOOD: &str = r#"
[plugin]
id="paths"
name="Paths"
api_version="1.0"
abi=1
permissions=["read:path","spawn:basename"]
[[action]]
id="name"
title="Name"
mime=["text/*"]
schemes=["file"]
program="basename"
argv=[{selection="path"}]
"#;

    type Test = Result<(), Box<dyn std::error::Error>>;

    fn catalog(text: &str) -> Catalog {
        let mut catalog = Catalog::default();
        if let Ok(m) = Manifest::parse(text) {
            catalog.plugins.insert(m.plugin.id.clone(), m);
        }
        catalog
    }

    #[test]
    fn required_manifest_and_version_fields() {
        assert!(Manifest::parse(GOOD).is_ok(), "reference manifest rejected");
        for key in ["name", "api_version", "permissions", "abi", "mime", "schemes", "argv"] {
            let text = GOOD.lines().filter(|l| !l.starts_with(key)).collect::<Vec<_>>().join("\n");
            assert!(Manifest::parse(&text).is_err(), "accepted missing {key}");
        }
    }

    #[test]
    fn incompatible_abi_is_diagnostic() {
        for (old, new, message) in
            [("abi=1", "abi=99", "unsupported ABI"), ("1.0", "9.0", "unsupported api_version")]
        {
            assert!(
                Manifest::parse(&GOOD.replace(old, new)).is_err_and(|e| e.contains(message)),
                "missing reason for {new}"
            );
        }
    }

    #[tokio::test]
    async fn filters_apply_to_discovery_and_dispatch() -> Test {
        let c = catalog(GOOD);
        let uri = Uri::parse("file:///note")?;
        assert_eq!(c.matching(&uri, "text/plain").len(), 1);
        assert!(c.matching(&uri, "image/png").is_empty(), "wrong MIME exposed");
        let other = catalog(
            &GOOD
                .replace("selection=\"path\"", "selection=\"uri\"")
                .replace("[\"file\"]", "[\"archive\"]"),
        );
        assert!(other.matching(&uri, "text/plain").is_empty(), "wrong scheme exposed");
        let grants = ["read:path".into(), "spawn:basename".into()];
        for (host, mime) in [(&c, "image/png"), (&other, "text/plain")] {
            assert!(
                host.invoke_once("paths", "name", &uri, mime, &grants)
                    .await
                    .is_err_and(|e| e.kind() == io::ErrorKind::InvalidInput),
                "filter bypass"
            );
        }
        Ok(())
    }

    #[tokio::test]
    async fn grants_do_not_persist() -> Test {
        let c = catalog(GOOD);
        let uri = Uri::parse("file:///a/b")?;
        for allow in [false, true, false] {
            let grants: Vec<String> =
                if allow { vec!["read:path".into(), "spawn:basename".into()] } else { vec![] };
            let result = c.invoke_once("paths", "name", &uri, "text/plain", &grants).await;
            if allow {
                assert_eq!(result?, b"b\n");
            } else {
                assert!(
                    result.is_err_and(|e| e.kind() == io::ErrorKind::PermissionDenied),
                    "action implicitly enabled"
                );
            }
        }
        Ok(())
    }

    #[tokio::test]
    async fn declared_and_granted_permissions_are_both_required() -> Test {
        let uri = Uri::parse("file:///private")?;
        for (declaration, grants) in [
            (GOOD.to_string(), vec!["read:path".into()]),
            (GOOD.to_string(), vec!["spawn:basename".into()]),
            (GOOD.replace("\"read:path\",", ""), vec!["spawn:basename".into(), "read:path".into()]),
            (
                GOOD.replace(",\"spawn:basename\"", ""),
                vec!["spawn:basename".into(), "read:path".into()],
            ),
        ] {
            assert!(
                catalog(&declaration)
                    .invoke_once("paths", "name", &uri, "text/plain", &grants)
                    .await
                    .is_err_and(|e| e.kind() == io::ErrorKind::PermissionDenied),
                "capability bypass"
            );
        }
        Ok(())
    }

    #[test]
    fn no_backend_or_arbitrary_executable() {
        for (old, new) in [
            ("read:path", "read:files"),
            ("read:path", "vfs"),
            ("program=\"basename\"", "program=\"/bin/sh\""),
            ("selection=\"path\"", "selection=\"backend\""),
            ("selection=\"path\"", "selection=\"path\",literal=\"x\""),
        ] {
            assert!(Manifest::parse(&GOOD.replace(old, new)).is_err(), "accepted {new}");
        }
    }

    #[test]
    fn scan_is_bounded_and_rejects_links_and_duplicates() -> Test {
        let root = tempfile::tempdir()?;
        for name in ["a", "b", "c", "d"] {
            fs::create_dir(root.path().join(name))?;
        }
        let file = root.path().join("a/plugin.toml");
        fs::write(&file, GOOD)?;
        fs::write(root.path().join("b/plugin.toml"), GOOD)?;
        fs::write(root.path().join("c/plugin.toml"), vec![b'a'; LIMIT + 1])?;
        symlink(file, root.path().join("d/plugin.toml"))?;
        symlink(root.path().join("a"), root.path().join("e"))?;
        let mut c = Catalog::default();
        c.scan(root.path(), false)?;
        assert_eq!(c.plugins.len(), 1);
        assert_eq!(c.rejected().len(), 4);
        let mut system = Catalog::default();
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(root.path(), fs::Permissions::from_mode(0o770))?;
        system.scan(root.path(), true)?;
        assert!(system.plugins.is_empty(), "writable system root accepted");
        Ok(())
    }

    #[tokio::test]
    async fn argv_preserves_raw_selection_and_literals() -> Test {
        let c = catalog(
            &GOOD
                .replace("basename", "printf")
                .replace("[{selection=\"path\"}]", "[{literal=\"--%s\"},{selection=\"path\"}]"),
        );
        let raw = b"/a b/\xff;$(false)\n--help";
        let uri = Uri::from_absolute_bytes(raw)?;
        let bytes = c
            .invoke_once(
                "paths",
                "name",
                &uri,
                "text/plain",
                &["read:path".into(), "spawn:printf".into()],
            )
            .await?;
        assert_eq!(bytes, [b"--%s\n".as_slice(), raw, b"\n"].concat());
        Ok(())
    }

    #[tokio::test]
    async fn typed_uri_does_not_grant_path() -> Test {
        let c = catalog(&GOOD.replace("basename", "printf").replace("path\"", "uri\""));
        let uri = Uri::from_absolute_bytes(b"/two words")?;
        let bytes = c
            .invoke_once(
                "paths",
                "name",
                &uri,
                "text/plain",
                &["read:uri".into(), "spawn:printf".into()],
            )
            .await?;
        assert_eq!(bytes, b"file:///two%20words\n");
        Ok(())
    }

    #[tokio::test]
    async fn deadline_kills_and_reaps_real_process() -> Test {
        let mut child = Command::new("/usr/bin/sleep")
            .arg("60")
            .kill_on_drop(true)
            .stdout(Stdio::piped())
            .spawn()?;
        let started = std::time::Instant::now();
        let response = tokio::spawn(async { tokio::task::yield_now().await });
        let result = CommandSpec::collect(&mut child, Duration::from_millis(100)).await;
        assert!(response.is_finished(), "host executor stopped responding");
        response.await?;
        assert!(result.is_err_and(|e| e.kind() == io::ErrorKind::TimedOut), "missing timeout");
        assert_eq!(child.try_wait()?.and_then(|s| s.signal()), Some(9));
        assert!(started.elapsed() < Duration::from_secs(5), "termination stalled");
        Ok(())
    }

    #[tokio::test]
    async fn child_environment_and_output_limit() -> Test {
        let empty = CommandSpec { program: "/usr/bin/env", args: vec![] }.run(DEADLINE).await?;
        assert!(empty.is_empty(), "inherited environment");
        let large = CommandSpec { program: "/usr/bin/yes", args: vec![] }.run(DEADLINE).await;
        assert!(large.is_err_and(|e| e.kind() == io::ErrorKind::InvalidData), "unbounded output");
        Ok(())
    }

    #[tokio::test]
    async fn builtin_and_user_actions_share_registry_and_permissions() -> Test {
        let mut c = Catalog::default();
        c.register("builtin", "builtin", Manifest::parse(BUILTIN));
        c.register("user", "paths", Manifest::parse(GOOD));
        c.register("user", "shadow", Manifest::parse(BUILTIN));
        assert_eq!(c.rejected().len(), 1);
        let uri = Uri::parse("file:///dir/file.txt")?;
        let rows = c.matching(&uri, "text/plain");
        assert_eq!(rows.len(), 2);
        for entry in rows {
            assert!(
                c.invoke_once(entry.plugin, entry.action, &uri, "text/plain", &[])
                    .await
                    .is_err_and(|e| e.kind() == io::ErrorKind::PermissionDenied),
                "implicit privilege for {}",
                entry.plugin
            );
            assert_eq!(
                c.invoke_once(entry.plugin, entry.action, &uri, "text/plain", entry.permissions)
                    .await?,
                b"file.txt\n"
            );
        }
        Ok(())
    }

    #[tokio::test]
    async fn poisoned_action_counts_keep_limits_and_allow_other_actions() -> Test {
        let host = ActionHost::default();
        let other = host.clone();
        let fault = tokio::spawn(async move {
            let mut counts = other.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            counts.insert("failed".into(), 2);
            std::panic::resume_unwind(Box::new("action counter fault"));
        })
        .await;
        assert!(
            matches!(fault, Err(ref e) if e.is_panic()),
            "expected counter panic, got {fault:?}"
        );
        assert!(host.0.is_poisoned(), "counter fault did not poison the shared map");
        assert!(!host.disabled("failed"), "two failures disabled the action");
        let third = host.guarded("failed", async { Err(io::Error::other("third")) }).await;
        assert!(third.is_err(), "third failure returned {third:?}");
        assert!(host.disabled("failed"), "third failure did not disable the action");
        assert_eq!(
            host.guarded("other", async { Ok(vec![7]) }).await?,
            [7],
            "unrelated action after poison"
        );
        Ok(())
    }

    #[tokio::test]
    async fn panic_isolation_disables_only_offender_on_third_failure() -> Test {
        let c = catalog(GOOD);
        let uri = Uri::parse("file:///a")?;
        for n in 1..=3 {
            let error = c
                .host
                .guarded("paths", async {
                    tokio::task::yield_now().await;
                    std::panic::resume_unwind(Box::new("isolated test fault"))
                })
                .await;
            assert!(error.is_err(), "panic escaped containment");
            assert_eq!(c.matching(&uri, "text/plain")[0].disabled, n == 3);
        }
        let ran = std::cell::Cell::new(false);
        let result = c
            .host
            .guarded("paths", async {
                ran.set(true);
                Ok(vec![])
            })
            .await;
        assert!(result.is_err() && !ran.get(), "disabled extension executed");
        let other = c.host.guarded("other", async { Ok(vec![7]) }).await?;
        assert_eq!(other, [7]);
        let reloaded = c.host.clone();
        assert!(reloaded.disabled("paths"), "session lost strike count");
        Ok(())
    }

    #[test]
    fn management_rows_expose_host_origin_and_compatibility_errors() -> Test {
        let mut c = Catalog::default();
        let text = GOOD.replace("api_version=", "author=\"Writer\"\nversion=\"2.5\"\napi_version=");
        c.register("user", "known", Manifest::parse(&text));
        c.register("user", "obsolete", Manifest::parse(&text.replace("1.0", "9.0")));
        c.register(
            "user",
            "fake",
            Manifest::parse(&text.replace("abi=1", "source=\"system\"\nabi=1")),
        );
        let uri = Uri::parse("file:///a")?;
        let rows = c.matching(&uri, "text/plain");
        assert_eq!(rows.len(), 1);
        assert_eq!(
            (rows[0].source, rows[0].author, rows[0].version, rows[0].api_version),
            ("user", "Writer", "2.5", "1.0")
        );
        assert_eq!(rows[0].permissions, ["read:path", "spawn:basename"]);
        assert_eq!(c.rejected().len(), 2);
        assert!(
            c.rejected()[0].contains("obsolete: unsupported api_version"),
            "missing rejection reason"
        );
        Ok(())
    }

    #[test]
    fn preview_is_explicit_in_changelog_and_rust_surface() {
        let changes = include_str!("../../../CHANGELOG.md");
        assert!(
            changes.contains(
                "Experimental extension contracts live in `hics_fm_api::unstable::actions`"
            ),
            "missing experimental release note"
        );
        let host = crate::unstable::actions::ActionHost::default();
        assert!(!host.disabled("new"), "new host unexpectedly disabled");
    }

    #[test]
    fn projection_checks_grants_before_reading_selection() -> Test {
        struct PathOnly;
        impl crate::unstable::actions::ActionSelection for PathOnly {
            fn local_path(&self) -> Option<&[u8]> {
                Some(b"/isolated/name")
            }
            fn encoded_uri(&self) -> &str {
                unreachable!("unexpected URI disclosure")
            }
        }
        let m = Manifest::parse(GOOD)?;
        let spec = m.action[0].command(&PathOnly, &m.plugin.permissions, &m.plugin.permissions)?;
        assert_eq!(
            spec.args.last(),
            Some(&OsString::from("/isolated/name")),
            "wrong path projection"
        );
        let denied =
            m.action[0].command(&PathOnly, &m.plugin.permissions, &["spawn:basename".into()]);
        assert!(
            matches!(denied, Err(e) if e.kind()==io::ErrorKind::PermissionDenied),
            "missing path grant"
        );
        Ok(())
    }

    #[tokio::test]
    async fn consent_belongs_to_one_action() -> Test {
        let source = GOOD.replace("permissions=[", "permissions=[\"spawn:printf\",\"read:uri\",");
        let catalog = catalog(&format!(
            "{source}{}",
            r#"
[[action]]
id="show"
title="Show"
mime=["text/*"]
schemes=["file"]
program="printf"
argv=[{selection="uri"}]
"#
        ));
        let uri = Uri::parse("file:///name")?;
        let rows = catalog.matching(&uri, "text/plain");
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].permissions, ["read:path", "spawn:basename"]);
        assert_eq!(rows[1].permissions, ["spawn:printf", "read:uri"]);
        for (index, row) in rows.iter().enumerate() {
            let own = row.permissions.to_vec();
            let other = rows[1 - index].permissions.to_vec();
            for wrong in [other.clone(), [own.clone(), other].concat(), [own.clone(), own].concat()]
            {
                let result =
                    catalog.invoke_once("paths", row.action, &uri, "text/plain", &wrong).await;
                assert!(
                    result.is_err_and(|e| e.kind() == io::ErrorKind::PermissionDenied),
                    "incorrect grants accepted for {}",
                    row.action
                );
            }
            let bytes = catalog
                .invoke_once("paths", row.action, &uri, "text/plain", row.permissions)
                .await?;
            assert_eq!(bytes, if index == 0 { b"name\n".as_slice() } else { b"file:///name\n" });
        }
        Ok(())
    }

    #[test]
    fn rejected_manifest_does_not_log_directory_name() -> Test {
        let root = tempfile::tempdir()?;
        let entry = root.path().join("fixture-secret-check");
        fs::create_dir(&entry)?;
        fs::write(entry.join("plugin.toml"), "invalid syntax")?;
        let mut c = Catalog::default();
        c.scan(root.path(), false)?;
        assert_eq!(c.rejected().len(), 1);
        assert!(!c.rejected()[0].contains("fixture-secret-check"), "private name in diagnostic");
        Ok(())
    }

    #[test]
    fn manifest_input_has_wiping_owner() -> Test {
        fn requires_wipe<T: zeroize::ZeroizeOnDrop>(_: &T) {}
        let root = tempfile::tempdir()?;
        fs::create_dir(root.path().join("entry"))?;
        fs::write(root.path().join("entry/plugin.toml"), GOOD)?;
        let dir = File::open(root.path())?;
        let (_, data) = read_manifest(&dir, std::ffi::OsStr::new("entry"), false)?;
        requires_wipe(&data);
        assert_eq!(data.as_slice(), GOOD.as_bytes());
        Ok(())
    }
}
