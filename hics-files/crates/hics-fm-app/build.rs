//! Link Qt resource and plugin object files exported by the bridge dependency.
fn main() {
    let qt = std::process::Command::new("qmake6")
        .args(["-query", "QT_VERSION"])
        .output()
        .ok()
        .filter(|out| out.status.success())
        .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_owned())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "unknown".to_owned());
    println!("cargo:rustc-env=HICS_QT_VERSION={qt}");
    cxx_qt_build::CxxQtBuilder::new().build();
}
