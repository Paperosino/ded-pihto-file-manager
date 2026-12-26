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

const LIMIT: usize = 65536;
const DEADLINE: Duration = Duration::from_secs(2);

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

impl Manifest {
    fn parse(text: &str) -> Result<Self, &'static str> {
        let mut value: Self = toml::from_str(text).map_err(|_| "invalid plugin.toml")?;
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

fn read_manifest(
    root: &File,
    name: &std::ffi::OsStr,
    system: bool,
) -> io::Result<Zeroizing<Vec<u8>>> {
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
    Ok(text)
}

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

impl ActionHost {
    fn disabled(&self, id: &str) -> bool {
        self.0.lock().map_or(true, |counts| counts.get(id).copied().unwrap_or(0) >= 3)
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
            let mut counts = self.0.lock().map_err(|_| io::Error::other("host unavailable"))?;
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
        for (index, entry) in entries.into_iter().enumerate() {
            let name = entry.file_name();
            let result = read_manifest(&root, &name, system)
                .map_err(|_| "unreadable manifest")
                .and_then(|text| {
                    Manifest::parse(
                        std::str::from_utf8(&text).map_err(|_| "invalid manifest encoding")?,
                    )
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
pub trait ActionSelection {
    /// Local POSIX path, if applicable.
    fn local_path(&self) -> Option<&[u8]>;
    /// Encoded resource identifier.
    fn encoded_uri(&self) -> &str;
}

impl ActionSelection for Uri {
    fn local_path(&self) -> Option<&[u8]> {
        self.try_local_bytes()
    }
    fn encoded_uri(&self) -> &str {
        self.as_str()
    }
}

struct CommandSpec {
    program: &'static str,
    args: Vec<OsString>,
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

#[cfg(test)]
mod tests;
