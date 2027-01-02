//! Choose the provider before asking for credentials. Authentication failures must
//! never switch protocols or forward an entered password to a different provider.
use crate::{Value, json};
use gio::prelude::*;
use serde::Deserialize;

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
struct Network {
    sftp: Windows,
    backends: Overrides,
}
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
struct Overrides {
    sftp: Option<Provider>,
    smb: Option<Provider>,
    davs: Option<Provider>,
    nfs: Option<NfsProvider>,
}
#[derive(Deserialize, Copy, Clone, PartialEq)]
#[serde(rename_all = "lowercase")]
enum NfsProvider {
    Kernel,
    Gvfs,
}
#[derive(Deserialize, Copy, Clone, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Provider {
    Native,
    Gvfs,
}
#[derive(Deserialize, Clone, Copy, Debug)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Windows {
    #[serde(deserialize_with = "window_size")]
    interactive: usize,
    #[serde(deserialize_with = "window_size")]
    transfer: usize,
    #[serde(deserialize_with = "window_size")]
    bulk: usize,
    bulk_enabled: bool,
}
impl Default for Windows {
    fn default() -> Self {
        Self { interactive: 8, transfer: 32, bulk: 64, bulk_enabled: false }
    }
}
#[cfg(feature = "native-sftp")]
impl Windows {
    pub(crate) fn preview(self) -> usize {
        self.interactive
    }
    pub(crate) fn transfer(self) -> usize {
        if self.bulk_enabled { self.bulk } else { self.transfer }
    }
}

fn choose(text: &str, smb_gvfs: bool, sftp: bool) -> Value {
    let parsed = toml::from_str::<Network>(text);
    let invalid = parsed.is_err();
    let routes = parsed.unwrap_or_default().backends;
    let system = Some(Provider::Gvfs);
    json!({
        "invalid":invalid,
        "nfs":routes.nfs==Some(NfsProvider::Gvfs),
        "sftp":!sftp || routes.sftp==system,
        "sftpRequired":!sftp,
        "smb":routes.smb.map_or(smb_gvfs,|v|v==Provider::Gvfs),
        "davs":routes.davs==system
    })
}
/// A suspended GVfs broker must not prevent device enumeration. Only one
/// blocking discovery may be outstanding, even after caller cancellation.
pub(super) async fn smb_available() -> bool {
    static PROBE: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
    let Ok(permit) = PROBE.try_acquire() else {
        return false;
    };
    let probe = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        gio::Vfs::default().supported_uri_schemes().iter().any(|s| s.as_str() == "smb")
    });
    matches!(tokio::time::timeout(std::time::Duration::from_millis(750), probe).await, Ok(Ok(true)))
}
pub(super) fn load(smb: bool) -> Value {
    let base =
        crate::profile::paths().map_or_else(|_| gio::glib::user_config_dir(), |p| p.config.clone());
    if !base.is_absolute() {
        return choose("[", smb, cfg!(feature = "native-sftp"));
    }
    let path = base.join("dpfm-storage/network.toml");
    let bytes = crate::places::bytes(&path, 16384);
    let text = match &bytes {
        Ok(None) => "",
        Ok(Some(data)) => std::str::from_utf8(data).unwrap_or("["),
        Err(_) => "[",
    };
    choose(text, smb, cfg!(feature = "native-sftp"))
}

fn window_size<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<usize, D::Error> {
    let n = usize::deserialize(deserializer)?;
    if (1..=64).contains(&n) {
        Ok(n)
    } else {
        Err(serde::de::Error::custom("SFTP window outside 1..64"))
    }
}

#[cfg(feature = "native-sftp")]
pub(crate) fn windows() -> Windows {
    let base =
        crate::profile::paths().map_or_else(|_| gio::glib::user_config_dir(), |p| p.config.clone());
    if !base.is_absolute() {
        return Windows::default();
    }
    let path = base.join("dpfm-storage/network.toml");
    crate::places::bytes(&path, 16384)
        .ok()
        .flatten()
        .and_then(|bytes| toml::from_str::<Network>(std::str::from_utf8(&bytes).ok()?).ok())
        .unwrap_or_default()
        .sftp
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn route_matrix() {
        assert_eq!(choose("[backends]\nnfs='gvfs'", true, true)["nfs"], true);
        assert_eq!(choose("[backends]\nnfs='kernel'", true, true)["nfs"], false);
        for available in [true, false] {
            let routes = choose("", available, true);
            assert_eq!(routes["smb"], available);
            assert_eq!(routes["sftp"], false);
            assert_eq!(routes["davs"], false);
            let routes =
                choose("[backends]\nsftp='gvfs'\nsmb='native'\ndavs='gvfs'", available, true);
            assert_eq!(routes["sftp"], true);
            assert_eq!(routes["smb"], false);
            assert_eq!(routes["davs"], true);
            assert_eq!(choose("[backends]\nsftp='native'", available, false)["sftpRequired"], true);
        }
        assert_eq!(choose("[backends]\nsftp='other'", false, true)["invalid"], true);
        assert_eq!(
            choose("", false, cfg!(feature = "native-sftp"))["sftp"],
            !cfg!(feature = "native-sftp")
        );
    }

    #[cfg(feature = "native-sftp")]
    #[test]
    fn windows_are_bounded_and_bulk_is_explicit() -> Result<(), toml::de::Error> {
        let defaults = Windows::default();
        assert_eq!((defaults.preview(), defaults.transfer()), (8, 32));
        let bulk = toml::from_str::<Network>("[sftp]\nbulk_enabled=true")?.sftp;
        assert_eq!(bulk.transfer(), 64);
        let custom = toml::from_str::<Network>("[sftp]\ninteractive=2\ntransfer=7\nbulk=15")?.sftp;
        assert_eq!((custom.preview(), custom.transfer()), (2, 7));
        for invalid in ["interactive=0", "transfer=65", "bulk=-1", "bulk_enabled=123"] {
            assert!(
                toml::from_str::<Network>(&format!("[sftp]\n{invalid}")).is_err(),
                "SFTP accepted invalid configuration {invalid:?}"
            );
        }
        Ok(())
    }
}
