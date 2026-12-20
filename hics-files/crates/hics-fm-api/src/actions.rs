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
        let value: Self = toml::from_str(text).map_err(|_| "invalid plugin.toml")?;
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
                || value.action[..i].iter().any(|other| other.id == a.id)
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
        Ok(value)
    }
}

/// A serializable menu entry. Only the host can grant permissions.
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
    /// Requested capabilities, never implicitly granted.
    pub permissions: &'a [String],
}

/// A catalog is an immutable snapshot. No enablement or consent survives a rescan.
#[derive(Default)]
pub struct Catalog {
    plugins: BTreeMap<String, Manifest>,
    rejected: Vec<String>,
}

fn read_manifest(root: &File, name: &std::ffi::OsStr, system: bool) -> io::Result<String> {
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
    let mut text = String::new();
    file.take(65537).read_to_string(&mut text)?;
    if text.len() > LIMIT {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(text)
}

impl Catalog {
    /// Scan installed manifests off the caller's event loop. System IDs take precedence.
    pub async fn discover() -> io::Result<Self> {
        tokio::task::spawn_blocking(|| {
            let mut catalog = Self::default();
            catalog.scan(Path::new("/usr/lib/hics-fm/plugins"), true)?;
            let absolute =
                |key| std::env::var_os(key).map(PathBuf::from).filter(|p| p.is_absolute());
            if let Some(data) = absolute("XDG_DATA_HOME")
                .or_else(|| absolute("HOME").map(|h| h.join(".local/share")))
            {
                catalog.scan(&data.join("hics-fm/plugins"), false)?;
            }
            Ok(catalog)
        })
        .await?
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
        for entry in entries {
            let name = entry.file_name();
            let result = read_manifest(&root, &name, system)
                .map_err(|_| "unreadable manifest")
                .and_then(|text| Manifest::parse(&text));
            match result {
                Ok(m) if !self.plugins.contains_key(&m.plugin.id) => {
                    self.plugins.insert(m.plugin.id.clone(), m);
                },
                Ok(_) => self.rejected.push(format!("{name:?}: duplicate ID")),
                Err(reason) => self.rejected.push(format!("{name:?}: {reason}")),
            }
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
                if a.applies(uri, mime) {
                    rows.push(MenuEntry {
                        plugin: &p.id,
                        name: &p.name,
                        action: &a.id,
                        title: &a.title,
                        permissions: &p.permissions,
                    });
                }
            }
        }
        rows
    }

    /// Enable exactly one action for this invocation. Grants are checked against
    /// the manifest again when materializing the command. No ambient permissions.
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
        let spec = a.command(uri, &m.plugin.permissions, grants)?;
        spec.run(DEADLINE).await
    }
}

struct CommandSpec {
    program: &'static str,
    args: Vec<OsString>,
}

impl Action {
    fn applies(&self, uri: &Uri, mime: &str) -> bool {
        valid_mime(mime, false)
            && self.schemes.iter().any(|s| s == uri.scheme().as_str())
            && self.mime.iter().any(|m| {
                m == mime || m.strip_suffix('*').is_some_and(|prefix| mime.starts_with(prefix))
            })
    }

    fn command(
        &self,
        uri: &Uri,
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
                        uri.try_local_bytes().ok_or(io::ErrorKind::InvalidInput)?.to_vec(),
                    )
                },
                Argument::Selection(Field::Uri) => {
                    check("read:uri")?;
                    OsString::from(uri.as_str())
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
        let mut bytes = Vec::new();
        let result = tokio::time::timeout(limit, async {
            output.read_to_end(&mut bytes).await?;
            if bytes.len() > LIMIT {
                return Err(io::ErrorKind::InvalidData.into());
            }
            if !child.wait().await?.success() {
                return Err(io::Error::other("action failed"));
            }
            Ok(bytes)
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
