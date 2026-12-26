//! Immutable host paths shared by network workers and their child processes.
use crate::{Result, StorageError};
use std::{
    env,
    path::{Component, PathBuf},
    sync::OnceLock,
};

static PROFILE: OnceLock<StoragePaths> = OnceLock::new();

/// Absolute, trusted base directories selected before starting storage workers.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct StoragePaths {
    pub(crate) config: PathBuf,
    pub(crate) cache: PathBuf,
    pub(crate) data: PathBuf,
    pub(crate) state: PathBuf,
    pub(crate) runtime: Option<PathBuf>,
}

impl StoragePaths {
    /// # Errors: returns an error when the operation fails.
    /// Runtime may be absent. Temporary exports then remain disabled.
    pub fn new(
        config: impl AsRef<std::path::Path>,
        cache: impl AsRef<std::path::Path>,
        data: impl AsRef<std::path::Path>,
        state: impl AsRef<std::path::Path>,
        runtime: Option<PathBuf>,
    ) -> Result<Self> {
        let config = config.as_ref().to_path_buf();
        let cache = cache.as_ref().to_path_buf();
        let data = data.as_ref().to_path_buf();
        let state = state.as_ref().to_path_buf();
        for root in [&config, &cache, &data, &state].into_iter().chain(runtime.iter()) {
            if !root.is_absolute() || root.components().any(|c| c == Component::ParentDir) {
                return Err(StorageError::Profile);
            }
        }
        Ok(Self { config, cache, data, state, runtime })
    }

    /// # Errors: returns an error when the operation fails.
    /// Standalone opt-in. Resolving the environment creates no files.
    pub fn from_environment() -> Result<Self> {
        let root = |key, fallback: &str| {
            env::var_os(key)
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .or_else(|| {
                    env::var_os("HOME")
                        .map(PathBuf::from)
                        .filter(|p| p.is_absolute())
                        .map(|p| p.join(fallback))
                })
                .ok_or(StorageError::Profile)
        };
        Self::new(
            root("XDG_CONFIG_HOME", ".config")?,
            root("XDG_CACHE_HOME", ".cache")?,
            root("XDG_DATA_HOME", ".local/share")?,
            root("XDG_STATE_HOME", ".local/state")?,
            env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|p| p.is_absolute()),
        )
    }

    /// Reuse the host data root for other services such as local trash.
    #[must_use]
    pub fn data_root(&self) -> &std::path::Path {
        &self.data
    }

    /// # Errors: returns an error when the operation fails.
    /// Select once per process. Never redirect a pending transfer or trust database.
    pub fn install(self) -> Result<()> {
        if let Err(other) = PROFILE.set(self) {
            if PROFILE.get() != Some(&other) {
                return Err(StorageError::Profile);
            }
        }
        Ok(())
    }
}

/// # Errors: returns an error when the operation fails.
pub(crate) fn paths() -> Result<&'static StoragePaths> {
    PROFILE.get().ok_or(StorageError::Profile)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{error::Error, fs, process::Command};

    #[test]
    fn network_writes_require_explicit_paths() -> std::result::Result<(), Box<dyn Error>> {
        const CHILD: &str = "HICS_STORAGE_PATHS_CHILD";
        if env::var_os(CHILD).is_none() {
            let decoy = tempfile::tempdir()?;
            let mut probe = Command::new(env::current_exe()?);
            probe.env(CHILD, "1").env("HOME", decoy.path()).env("XDG_RUNTIME_DIR", decoy.path());
            for key in ["XDG_CONFIG_HOME", "XDG_CACHE_HOME", "XDG_DATA_HOME", "XDG_STATE_HOME"] {
                probe.env(key, decoy.path().join(key));
            }
            let child = probe
                .args(["--exact", "profile::tests::network_writes_require_explicit_paths"])
                .output()?;
            assert!(
                child.status.success()
                    && String::from_utf8_lossy(&child.stdout).contains("1 passed"),
                "child failed or no test executed: {child:?}"
            );
            assert_eq!(fs::read_dir(decoy.path())?.count(), 0, "unexpected ambient XDG writes");
            return Ok(());
        }
        let cancel = crate::Cancellable::new();
        let request = r#"{"address":"davs://server/docs/","user":"viewer","auth":"password","password":"NOT-STORED"}"#;
        let list = || crate::execute("places", "", &cancel);
        let save = || crate::execute("savePlace", request, &cancel);
        assert!(matches!(save(), Err(StorageError::Profile)), "ambient save was allowed");
        crate::native::bridge::cleanup();
        assert_eq!(list()?["places"], serde_json::json!([]));
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(root, fs::Permissions::from_mode(0o700))?;
        let make = |state| {
            StoragePaths::new(
                root.join("config"),
                root.join("cache"),
                root.join("data"),
                state,
                Some(root.to_owned()),
            )
        };
        assert!(make("../state".into()).is_err(), "accepted relative path");
        make(root.join("state"))?.install()?;
        make(root.join("state"))?.install()?;
        assert!(make(root.join("other"))?.install().is_err(), "rebound state during session");
        assert_eq!(list()?["places"], serde_json::json!([]));
        assert_eq!(fs::read_dir(root)?.count(), 0, "read created profile directories");
        save()?;
        let book = root.join("config/hics-files/connections.toml");
        assert!(!fs::read_to_string(&book)?.contains("NOT-STORED"), "saved credential");
        fs::remove_dir(root.join("cache/hics-files/offline"))?;
        let rows = list()?;
        assert_eq!(rows["places"][0]["user"], "viewer");
        assert_eq!(
            fs::read_dir(root.join("cache/hics-files"))?.count(),
            0,
            "list recreated offline cache"
        );
        crate::native::bridge::cleanup();
        assert!(root.join("hics-fm").is_dir(), "missing explicit runtime directory");
        crate::execute(
            "removePlace",
            rows["places"][0]["id"].as_str().ok_or("missing id")?,
            &cancel,
        )?;
        assert_eq!(list()?["places"], serde_json::json!([]));
        Ok(())
    }
}
