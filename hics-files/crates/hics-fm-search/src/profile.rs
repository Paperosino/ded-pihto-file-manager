//! Paths are chosen once by the host. Constructing a profile performs no I/O.
use super::{Path, PathBuf, Result, env};

/// Absolute configuration and cache roots (parents of the hics-fm directories).
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct SearchPaths {
    pub(super) config: PathBuf,
    pub(super) cache: PathBuf,
}

impl SearchPaths {
    /// # Errors: returns an error when the operation fails.
    /// Select trusted host directories. Never resolve a relative path against cwd.
    pub fn new(
        config: impl AsRef<std::path::Path>,
        cache: impl AsRef<std::path::Path>,
    ) -> Result<Self> {
        let config = config.as_ref().to_path_buf();
        let cache = cache.as_ref().to_path_buf();
        for root in [&config, &cache] {
            if !root.is_absolute()
                || root.components().any(|c| c == std::path::Component::ParentDir)
            {
                return Err("invalid search profile root".into());
            }
        }
        Ok(Self { config, cache })
    }

    /// # Errors: returns an error when the operation fails.
    /// Standalone host opt-in. Snapshot XDG defaults before scheduling any work.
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
                .ok_or("missing search profile root")
        };
        Self::new(root("XDG_CONFIG_HOME", ".config")?, root("XDG_CACHE_HOME", ".cache")?)
    }

    /// Root to forward to an isolated search worker.
    pub fn config_root(&self) -> &Path {
        &self.config
    }
    /// Root to forward to an isolated search worker.
    pub fn cache_root(&self) -> &Path {
        &self.cache
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{clear_index, saved, search};
    use std::{fs, process::Command};

    #[test]
    fn host_paths_isolate_search_writes() -> Result<()> {
        const CHILD: &str = "HICS_TEST_SEARCH_PATHS_CHILD";
        if env::var_os(CHILD).is_none() {
            let home = tempfile::tempdir()?;
            let child = Command::new(env::current_exe()?)
                .args(["--exact", "profile::tests::host_paths_isolate_search_writes"])
                .env(CHILD, "1")
                .env("HOME", home.path())
                .env("XDG_CONFIG_HOME", home.path().join("config"))
                .env("XDG_CACHE_HOME", home.path().join("cache"))
                .output()?;
            assert!(
                child.status.success()
                    && String::from_utf8_lossy(&child.stdout).contains("1 passed"),
                "profile subprocess failed or selected no test: {child:?}"
            );
            assert_eq!(fs::read_dir(home.path())?.count(), 0, "unexpected ambient writes");
            return Ok(());
        }
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        for bad in ["relative", "/tmpdir/../escape"] {
            assert!(SearchPaths::new(root, bad).is_err(), "accepted {bad}");
        }
        let profile = |name: &str| {
            SearchPaths::new(root.join(name).join("config"), root.join(name).join("cache"))
        };
        let a = profile("first")?;
        let b = profile("second")?;
        let docs = root.join("docs");
        fs::create_dir(&docs)?;
        fs::write(docs.join("needle.txt"), "needle")?;
        let row = saved::SavedSearch {
            id: "probe".into(),
            name: "Test".into(),
            query: "needle".into(),
            scope: format!("subtree:{}", docs.display()),
            icon: "folder-search".into(),
            show_in_places: false,
        };
        saved::update(&a, "probe", Some(&row))?;
        assert_eq!(saved::list(&a)?.len(), 1);
        assert!(saved::list(&b)?.is_empty(), "second profile saw first query");
        let uri = row.location()?;
        let run = |p| -> Result<serde_json::Value> {
            Ok(serde_json::from_str(&search(p, uri.as_str(), "needle", false, || false)?)?)
        };
        for profile in [&a, &b] {
            let result = run(profile)?;
            assert_eq!(result["indexed"], true, "{result}");
            assert_eq!(result["rows"].as_array().map(Vec::len), Some(1));
        }
        fs::write(
            a.config.join("hics-fm/config.toml"),
            "version=1\n[search.index]\nenabled=false\n",
        )?;
        assert_eq!(run(&a)?["indexed"], false);
        assert_eq!(
            a.cache.join("hics-fm/index/catalog-v3").symlink_metadata().err().map(|e| e.kind()),
            Some(std::io::ErrorKind::NotFound)
        );
        assert_eq!(run(&b)?["reused"], true);
        clear_index(&b)?;
        assert_eq!(run(&b)?["reused"], false);
        saved::update(&a, "probe", None)?;
        assert!(saved::list(&a)?.is_empty(), "query was not removed");
        Ok(())
    }
}
