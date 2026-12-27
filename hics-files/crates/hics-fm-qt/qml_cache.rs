//! Precompile the UI registered outside the CXX-Qt native type module.
//! Keep the original .qrc intact for tools and Qt's source fallback.
use std::{error::Error, path::PathBuf, process::Command};

/// Return the release-only C++ registry and QML data unit for the native builder.
pub fn generate() -> Result<Option<PathBuf>, Box<dyn Error>> {
    if std::env::var("PROFILE")? != "release" {
        return Ok(None);
    }
    // A bare qmlcachegen on PATH can belong to Qt 5 on the same host.
    let tools = PathBuf::from(pkg_config::get_variable("Qt6Core", "libexecdir")?);
    let compiler = tools.join("qmlcachegen");
    let rcc = tools.join("rcc");
    for tool in [&rcc, &compiler] {
        println!("cargo:rerun-if-changed={}", tool.display());
    }
    let out = PathBuf::from(std::env::var_os("OUT_DIR").ok_or("missing OUT_DIR")?).join("ui_cache");
    std::fs::create_dir_all(&out)?;
    let qrc = "../../qml/ui.qrc";
    let mapping = Command::new(rcc).args(["--list-mapping", qrc]).output()?;
    if !mapping.status.success() {
        return Err(format!("rcc: {}", String::from_utf8_lossy(&mapping.stderr)).into());
    }
    let files = String::from_utf8(mapping.stdout)?;
    let mut paths = std::collections::BTreeMap::new();
    for line in files.lines() {
        let (alias, source) = line.split_once('\t').ok_or("invalid rcc mapping")?;
        let path = alias.strip_prefix(':').ok_or("expected an absolute Qt resource")?;
        if (path.ends_with(".qml") || path.ends_with(".js")) && paths.insert(path, source).is_some()
        {
            return Err(format!("duplicate QML resource {path}").into());
        }
    }
    if !paths.contains_key("/hics/files/HicsFileManager.qml") {
        return Err("missing UI entry point in rcc mapping".into());
    }

    // Only bytecode: runtime-registered native types and context properties
    // are resolved by the real engine. Group data in one translation unit
    // to avoid compiling Qt headers again for every dialog.
    let mut includes = String::new();
    for (index, (path, source)) in paths.iter().enumerate() {
        let name = format!("unit{index}.cpp");
        let status = Command::new(&compiler)
            .args(["--only-bytecode", "--resource-path", path, "--resource", qrc, "-o"])
            .arg(out.join(&name))
            .arg(source)
            .status()?;
        if !status.success() {
            return Err(format!("qmlcachegen failed for {path}").into());
        }
        includes.push_str(&format!("#include \"{name}\"\n"));
    }
    let status = Command::new(compiler)
        .args(["--resource-name", "hics_ui_cache", "-o"])
        .arg(out.join("qmlcache_loader.cpp"))
        .args(paths.keys())
        .status()?;
    if !status.success() {
        return Err("qmlcachegen loader failed".into());
    }
    includes.push_str("#include \"qmlcache_loader.cpp\"\n");
    let unit = out.join("hics_ui_cache.cpp");
    std::fs::write(&unit, includes)?;
    Ok(Some(unit))
}
