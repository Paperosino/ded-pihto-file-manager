//! Shared Qt services outlive individual event loops. Their disk namespace
//! must never change underneath a pending write or an open operation journal.
use crate::SearchPaths;
use std::{
    io,
    path::{Path, PathBuf},
    sync::OnceLock,
};

/// Host-selected persistent directories for one Qt process.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct QtProfile {
    pub(crate) search: SearchPaths,
    state: PathBuf,
}

impl QtProfile {
    /// Use trusted, absolute base directories, before adding hics-fm.
    pub fn new(search: SearchPaths, state: impl AsRef<std::path::Path>) -> io::Result<Self> {
        let state = state.as_ref().to_path_buf();
        if !state.is_absolute() || state.components().any(|c| c == std::path::Component::ParentDir)
        {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "invalid state directory"));
        }
        Ok(Self { search, state })
    }

    /// Explicit standalone opt-in to XDG defaults. Does not create directories.
    pub fn from_environment() -> io::Result<Self> {
        let state = std::env::var_os("XDG_STATE_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| {
                std::env::var_os("HOME")
                    .map(PathBuf::from)
                    .filter(|p| p.is_absolute())
                    .map(|p| p.join(".local/state"))
            })
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "missing state directory"))?;
        Self::new(SearchPaths::from_environment().map_err(io::Error::other)?, state)
    }
    pub(crate) fn state_root(&self) -> &Path {
        &self.state
    }
}

static PROFILE: OnceLock<Option<QtProfile>> = OnceLock::new();

pub(crate) fn bind(profile: Option<&QtProfile>) -> bool {
    PROFILE.get_or_init(|| profile.cloned()).as_ref() == profile
}

pub(crate) fn current() -> Option<&'static QtProfile> {
    PROFILE.get()?.as_ref()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{error::Error, fs, process::Command, time::Duration};

    #[test]
    fn host_profile_pins_delayed_writes() -> Result<(), Box<dyn Error>> {
        const CHILD: &str = "HICS_PROFILE_PROBE_CHILD";
        if std::env::var_os(CHILD).is_none() {
            let decoy = tempfile::tempdir()?;
            let child = Command::new(std::env::current_exe()?)
                .args(["--exact", "qt_profile::tests::host_profile_pins_delayed_writes"])
                .env(CHILD, "1")
                .env("HOME", decoy.path())
                .env("XDG_CONFIG_HOME", decoy.path().join("config"))
                .env("XDG_STATE_HOME", decoy.path().join("state"))
                .env("XDG_CACHE_HOME", decoy.path().join("cache"))
                .output()?;
            assert!(
                child.status.success()
                    && String::from_utf8_lossy(&child.stdout).contains("1 passed"),
                "child failed or no test executed: {child:?}"
            );
            assert_eq!(fs::read_dir(decoy.path())?.count(), 0, "unexpected ambient XDG writes");
            return Ok(());
        }
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let paths = SearchPaths::new(root.join("config"), root.join("cache"))?;
        assert!(QtProfile::new(paths.clone(), "relative").is_err(), "accepted relative state");
        let profile = QtProfile::new(paths.clone(), root.join("state"))?;
        let other = QtProfile::new(paths, root.join("other"))?;
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
        assert_eq!(crate::view_store::views_path(), None);
        assert!(
            rt.block_on(crate::initialize_view_state()).is_err(),
            "unbound startup must not initialize process state"
        );
        fs::create_dir_all(root.join("config/hics-fm"))?;
        let views = root.join("config/hics-fm/views.json");
        fs::write(&views, br#"{"views":{},"foreign":17}"#)?;
        crate::with_profile(&rt, &profile, |host| -> Result<(), Box<dyn Error>> {
            host.block_on(crate::initialize_view_state())?;
            assert_eq!(
                crate::preferences::config_path(),
                Some(root.join("config/hics-fm/config.toml"))
            );
            assert_eq!(crate::operations::journal_path()?, root.join("state/hics-fm/undo.jsonl"));
            let watch = host.block_on(crate::start_important_places_watch())?;
            crate::view_store::request_save();
            assert_eq!(crate::with_profile(host, &other, |_| ()), None);
            host.block_on(watch.shutdown());
            Ok(())
        })
        .ok_or("missing first session")??;
        assert_eq!(crate::with_profile(&rt, &other, |_| ()), None);
        assert_eq!(crate::with_runtime(&rt, |_| ()), None);
        crate::with_profile(&rt, &profile, |host| {
            host.block_on(crate::flush_view_state(Duration::from_secs(5)))
        })
        .ok_or("rebind failed")??;
        let doc: serde_json::Value = serde_json::from_slice(&fs::read(views)?)?;
        assert_eq!(doc["foreign"], 17);
        assert!(doc["global"].is_object(), "pending snapshot was not written: {doc}");
        Ok(())
    }
}
