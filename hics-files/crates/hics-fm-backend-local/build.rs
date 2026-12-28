//! Locate libacl and the unprivileged copy mode of hics-fm-helper.
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use std::{env, path::PathBuf, process::Command};

    pkg_config::Config::new().atleast_version("2.3").probe("libacl")?;
    println!("cargo:rerun-if-env-changed=HICS_COPY_INSTALL");
    println!("cargo:rerun-if-env-changed=CXX");
    println!("cargo:rerun-if-changed=../../native/ownership/helper.cpp");
    println!("cargo:rerun-if-changed=../../native/ownership/copy_owner.cpp");
    let helper = if let Some(path) = env::var_os("HICS_COPY_INSTALL") {
        PathBuf::from(path)
    } else {
        // Direct Cargo builds have no installation prefix. Never search PATH
        // or a directory supplied to the running application.
        let path =
            PathBuf::from(env::var_os("OUT_DIR").ok_or("missing OUT_DIR")?).join("hics-fm-helper");
        let status = Command::new(env::var_os("CXX").unwrap_or_else(|| "c++".into()))
            .args([
                "-std=c++20",
                "-DHICS_COPY_ONLY",
                "../../native/ownership/helper.cpp",
                "../../native/ownership/copy_owner.cpp",
                "-o",
            ])
            .arg(&path)
            .status()?;
        if !status.success() {
            return Err("failed to build copy ownership helper".into());
        }
        path
    };
    let path = helper.to_str().ok_or("invalid helper path")?;
    if !helper.is_absolute() || path.contains(['\n', '\r']) || !path.ends_with("/hics-fm-helper") {
        return Err("invalid absolute helper path".into());
    }
    println!("cargo:rustc-env=HICS_COPY_HELPER={path}");
    Ok(())
}
