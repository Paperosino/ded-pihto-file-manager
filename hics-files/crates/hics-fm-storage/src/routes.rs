//! Choose the provider before asking for credentials. Authentication failures must
//! never switch protocols or forward an entered password to a different provider.
use crate::{Value, json};
use gio::prelude::*;
use serde::Deserialize;

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
struct Network {
    backends: Overrides,
}
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
struct Overrides {
    sftp: Option<Provider>,
    smb: Option<Provider>,
    davs: Option<Provider>,
}
#[derive(Deserialize, Copy, Clone, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Provider {
    Native,
    Gvfs,
}

fn choose(text: &str, smb_gvfs: bool, sftp: bool) -> Value {
    let parsed = toml::from_str::<Network>(text);
    let invalid = parsed.is_err();
    let routes = parsed.unwrap_or_default().backends;
    let system = Some(Provider::Gvfs);
    json!({
        "invalid":invalid,
        "sftp":!sftp || routes.sftp==system,
        "sftpRequired":!sftp,
        "smb":routes.smb.map_or(smb_gvfs,|v|v==Provider::Gvfs),
        "davs":routes.davs==system
    })
}
pub(super) fn load() -> Value {
    let path = gio::glib::user_config_dir().join("hics-files/network.toml");
    let bytes = crate::places::bytes(&path, 16384);
    let text = match &bytes {
        Ok(None) => "",
        Ok(Some(data)) => std::str::from_utf8(data).unwrap_or("["),
        Err(_) => "[",
    };
    let smb = gio::Vfs::default().supported_uri_schemes().iter().any(|s| s.as_str() == "smb");
    choose(text, smb, cfg!(feature = "native-sftp"))
}

#[test]
fn route_matrix() {
    for available in [true, false] {
        let routes = choose("", available, true);
        assert_eq!(routes["smb"], available);
        assert_eq!(routes["sftp"], false);
        assert_eq!(routes["davs"], false);
        let routes = choose("[backends]\nsftp='gvfs'\nsmb='native'\ndavs='gvfs'", available, true);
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
