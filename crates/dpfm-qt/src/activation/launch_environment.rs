//! Only forward desktop session, locale and user paths to external programs.
use std::ffi::OsString;

pub(super) fn environment() -> Vec<OsString> {
    [
        "HOME",
        "USER",
        "LOGNAME",
        "PATH",
        "LANG",
        "LANGUAGE",
        "LC_ALL",
        "LC_CTYPE",
        "LC_MESSAGES",
        "TZ",
        "DISPLAY",
        "WAYLAND_DISPLAY",
        "XAUTHORITY",
        "DBUS_SESSION_BUS_ADDRESS",
        "XDG_RUNTIME_DIR",
        "XDG_CURRENT_DESKTOP",
        "XDG_SESSION_TYPE",
        "XDG_SESSION_DESKTOP",
        "XDG_ACTIVATION_TOKEN",
        "XDG_CONFIG_HOME",
        "XDG_DATA_HOME",
        "XDG_CACHE_HOME",
        "XDG_STATE_HOME",
        "XDG_CONFIG_DIRS",
        "XDG_DATA_DIRS",
        "SSH_AUTH_SOCK",
        "XMODIFIERS",
        "GTK_IM_MODULE",
        "QT_IM_MODULE",
    ]
    .into_iter()
    .filter_map(|key| {
        let mut var = OsString::from(key);
        var.push("=");
        var.push(std::env::var_os(key)?);
        Some(var)
    })
    .collect()
}
