//! Keep Motion's CMake module as the sole source of native and QML registrations.
use std::{error::Error, path::PathBuf, process::Command};

pub fn embed() -> Result<(), Box<dyn Error>> {
    let source = "../../../motion";
    for input in ["CMakeLists.txt", "src", "include", "cmake", "tokens-v1.json"] {
        println!("cargo:rerun-if-changed={source}/{input}");
    }
    let out = PathBuf::from(std::env::var_os("OUT_DIR").ok_or("missing OUT_DIR")?).join("motion");
    let prefix = pkg_config::get_variable("Qt6Core", "prefix")?;
    let configured = Command::new("cmake")
        .args(["-S", source, "-B"])
        .arg(&out)
        .arg(format!("-DQt6_ROOT={prefix}"))
        .args([
            "-DCMAKE_BUILD_TYPE=Release",
            "-DCMAKE_POSITION_INDEPENDENT_CODE=ON",
            "-DHICS_MOTION_EMBEDDED=ON",
            "-DHICS_MOTION_TESTS=OFF",
            "-DHICS_MOTION_LAB=OFF",
        ])
        .status()?;
    if !configured.success() {
        return Err("HICS Motion configuration failed".into());
    }
    let built = Command::new("cmake")
        .arg("--build")
        .arg(&out)
        .args(["--target", "MotionEmbedded", "--parallel", "1"])
        .status()?;
    if !built.success() {
        return Err("HICS Motion build failed".into());
    }
    // Static constructors register QML types and resources even without C++ callers.
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static:+whole-archive=MotionEmbedded");
    Ok(())
}
