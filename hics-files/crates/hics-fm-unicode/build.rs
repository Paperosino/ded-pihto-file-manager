//! Build the Qt-independent ICU/CXX Unicode search-key boundary.
fn main() -> Result<(), Box<dyn std::error::Error>> {
    check_workspace_graph()?;
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").ok_or("OUT_DIR missing")?);
    let icu = pkg_config::Config::new().atleast_version("70").probe("icu-uc")?;
    let _i18n = pkg_config::Config::new().atleast_version("70").probe("icu-i18n")?;
    let source = std::fs::read_to_string("src/lib.rs")?;
    let generated = cxx_gen::generate_header_and_cc(source.parse()?, &cxx_gen::Opt::default())?;
    std::fs::create_dir_all(out.join("rust"))?;
    std::fs::write(out.join("rust/cxx.h"), cxx_gen::HEADER)?;
    std::fs::write(out.join("unicode_key.cxx.h"), generated.header)?;
    std::fs::write(out.join("unicode_key.cxx.cc"), generated.implementation)?;
    let mut compiler = cc::Build::new();
    compiler
        .cpp(true)
        .std("c++17")
        .include(&out)
        .include("cpp")
        .file(out.join("unicode_key.cxx.cc"))
        .file("cpp/unicode_key.cpp");
    for path in icu.include_paths {
        compiler.include(path);
    }
    compiler.compile("hics_fm_unicode");
    for path in ["src/lib.rs", "cpp/unicode_key.cpp", "cpp/unicode_key.h"] {
        println!("cargo:rerun-if-changed={path}");
    }
    Ok(())
}

fn check_workspace_graph() -> Result<(), Box<dyn std::error::Error>> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    println!("cargo:rerun-if-changed=../../scripts/dependency_graph.py");
    let status = std::process::Command::new("python3")
        .current_dir(root)
        .args(["-B", "scripts/dependency_graph.py", "--cargo"])
        .status()?;
    if !status.success() {
        return Err("workspace dependency graph violates REQ-ARC-001".into());
    }
    Ok(())
}
