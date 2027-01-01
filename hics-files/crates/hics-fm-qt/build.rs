//! Build the Hics.Files QML module and its C++ projection cache.
use std::{path::Path, process::Command};

/// Compile the SDF blob shaders into Qt resources with Qt's own `qsb` tool.
///
/// The shaders are authored once (ported from the HICS shell) and must not be
/// re-typed as GLSL strings: a stale copy would silently change the membrane.
fn compile_blob_shaders() -> Result<(), Box<dyn std::error::Error>> {
    // The output lives in the crate directory because ui.qrc must name a fixed path.
    let target = std::path::PathBuf::from("shaders");
    std::fs::create_dir_all(&target)?;
    for (name, _stage) in [("dpfm_blob.vert", "vertex"), ("dpfm_blob.frag", "fragment")] {
        let source = format!("cpp/blobs/shaders/{name}");
        println!("cargo:rerun-if-changed={source}");
        let file_name = format!("{name}.qsb");
        let destination = target.join(&file_name);
        // ui.qrc stops at the first existing candidate, so keep one fixed path in sync.
        let embedded = std::path::PathBuf::from(&file_name);
        if destination.exists()
            && destination.metadata()?.modified()? >= Path::new(&source).metadata()?.modified()?
        {
            continue;
        }
        let qsb = qsb_executable()?;
        let status = Command::new(&qsb)
            // The offscreen Qt platform runs on desktop GLSL 1.20; include it so the
            // shader works on both the RHI OpenGL 110 path and 300 es/330 contexts.
            // Qt 6.12's batch renderer always initialises materials with the batchable
            // vertex variant and rewrites it (adding the z-order attribute); a shader baked
            // without --batchable therefore has no usable pipeline and draws nothing.
            .args(["--batchable", "--glsl", "120,150,300es,330", "-o"])
            .arg(&destination)
            .arg(&source)
            .status()?;
        if !status.success() {
            return Err(format!("qsb failed for {source} ({_stage} stage)").into());
        }
        std::fs::copy(&destination, &embedded)?;
    }
    Ok(())
}

fn qsb_executable() -> Result<std::path::PathBuf, Box<dyn std::error::Error>> {
    if let Ok(explicit) = std::env::var("QSB") {
        return Ok(explicit.into());
    }
    for candidate in ["/usr/lib/qt6/bin/qsb", "/usr/lib64/qt6/bin/qsb", "/usr/bin/qsb6"] {
        if Path::new(candidate).exists() {
            return Ok(candidate.into());
        }
    }
    Err("Qt `qsb` shader tool not found; set QSB to its path".into())
}

/// Cargo only re-runs this script when a tracked input changes; the C++ sources are
/// compiled inside it, so every blob file must be declared explicitly.
fn track_blob_sources() {
    for file in [
        "cpp/format.cpp",
        "cpp/format.h",
        "cpp/relative_time.h",
        "cpp/messages.cpp",
        "cpp/messages.h",
        "cpp/blob_raster.cpp",
        "cpp/blob_raster.h",
        "cpp/blobs/blobgroup.cpp",
        "cpp/blobs/blobgroup.h",
        "cpp/blobs/blobshape.cpp",
        "cpp/blobs/blobshape.h",
        "cpp/blobs/blobinvertedrect.cpp",
        "cpp/blobs/blobinvertedrect.h",
        "cpp/blobs/blobmaterial.cpp",
        "cpp/blobs/blobmaterial.h",
        "cpp/blobs/shaders/dpfm_blob.frag",
        "cpp/blobs/shaders/dpfm_blob.vert",
        "../../qml/ui.qrc",
        "../../native/ownership/protocol.h",
    ] {
        println!("cargo:rerun-if-changed={file}");
    }
}

/// Compile the preview decoder with the same native C++ toolchain, outside the UI process.
fn compile_preview_helper(mut compiler: Command) -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo:rerun-if-changed=cpp/smoke_result.h");
    println!("cargo:rerun-if-changed=cpp/smoke_ownership.inc");
    println!("cargo:rerun-if-changed=cpp/smoke_panic_boundary.inc");
    println!("cargo:rerun-if-changed=cpp/smoke_preferences.inc");
    println!("cargo:rerun-if-changed=cpp/smoke_places.inc");
    println!("cargo:rerun-if-changed=cpp/smoke_batch_rename.inc");
    println!("cargo:rerun-if-changed=cpp/smoke_extensions.inc");
    println!("cargo:rerun-if-changed=cpp/smoke_handlers.inc");
    println!("cargo:rerun-if-changed=cpp/smoke_manager.inc");
    println!("cargo:rerun-if-changed=cpp/smoke_archive_folder.inc");
    println!("cargo:rerun-if-changed=cpp/smoke_listing_cancel.inc");
    println!("cargo:rerun-if-changed=cpp/smoke_purge_cancel.inc");
    println!("cargo:rerun-if-changed=cpp/smoke_hover.inc");
    println!("cargo:rerun-if-changed=cpp/smoke_context.inc");
    println!("cargo:rerun-if-changed=cpp/smoke_drop.inc");
    println!("cargo:rerun-if-changed=cpp/smoke_navigation.inc");
    println!("cargo:rerun-if-changed=cpp/smoke_display.inc");
    println!("cargo:rerun-if-changed=../hics-fm-hics/cpp/shell_palette.cpp");
    println!("cargo:rerun-if-changed=cpp/palette_display.h");
    println!("cargo:rerun-if-changed=cpp/preview_texture.h");
    println!("cargo:rerun-if-changed=cpp/preview_decode.cpp");
    println!("cargo:rerun-if-changed=cpp/image_actions.h");
    println!("cargo:rerun-if-changed=cpp/font_preview.h");
    println!("cargo:rerun-if-changed=cpp/png_rows.h");
    let qt =
        pkg_config::Config::new().cargo_metadata(false).atleast_version("6.9").probe("Qt6Gui")?;
    let fonts = pkg_config::Config::new().cargo_metadata(false).probe("freetype2")?;
    let gio = pkg_config::Config::new().cargo_metadata(false).probe("gio-2.0")?;
    let security = pkg_config::Config::new()
        .cargo_metadata(false)
        .atleast_version("2.5")
        .probe("libseccomp")?;
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").ok_or("missing OUT_DIR")?);
    let helper = out.join("hics-fm-preview");
    compiler.arg("-O2").arg("cpp/preview_decode.cpp").arg("-lpng");
    for path in qt
        .include_paths
        .into_iter()
        .chain(security.include_paths)
        .chain(gio.include_paths)
        .chain(fonts.include_paths)
    {
        compiler.arg("-I").arg(path);
    }
    for path in qt
        .link_paths
        .into_iter()
        .chain(security.link_paths)
        .chain(gio.link_paths)
        .chain(fonts.link_paths)
    {
        compiler.arg("-L").arg(path);
    }
    for lib in qt.libs.into_iter().chain(security.libs).chain(gio.libs).chain(fonts.libs) {
        compiler.arg(format!("-l{lib}"));
    }
    println!("cargo:rerun-if-changed=../hics-fm-meta/src/ffi/image_facts.rs");
    let facts = out.join("libimage_facts.a");
    if !Command::new(std::env::var_os("RUSTC").ok_or("missing rustc")?)
        .args(["--edition=2024", "--crate-type=staticlib", "-Cpanic=abort", "-O", "--target"])
        .arg(std::env::var_os("TARGET").ok_or("missing target")?)
        .args(["../hics-fm-meta/src/ffi/image_facts.rs", "-o"])
        .arg(&facts)
        .status()?
        .success()
    {
        return Err("image metadata helper compilation failed".into());
    }
    compiler.arg(facts);
    #[cfg(feature = "media-preview")]
    let media = {
        println!("cargo:rerun-if-changed=cpp/media_preview.h");
        let media = out.join("hics-fm-media");
        if !Command::new(compiler.get_program())
            .args(compiler.get_args())
            .args([
                "-DHICS_MEDIA",
                "-lavformat",
                "-lavcodec",
                "-lavutil",
                "-lswscale",
                "-lpoppler-cpp",
                "-lraw",
                "-lgomp",
                "-o",
            ])
            .arg(&media)
            .status()?
            .success()
        {
            return Err("media helper compilation failed".into());
        }
        media
    };
    let status = compiler.arg("-o").arg(&helper).status()?;
    if !status.success() {
        return Err("preview helper compilation failed".into());
    }
    println!("cargo:rustc-env=HICS_FM_PREVIEW_HELPER_DEV={}", helper.display());
    // Cargo/CMake put all installed executables beside the application. Publish atomically
    // so rebuilding does not truncate an executable a currently running preview holds.
    let profile = out.ancestors().nth(3).ok_or("unexpected Cargo output layout")?;
    let temporary = profile.join(format!(".hics-fm-preview-{}", std::process::id()));
    std::fs::copy(&helper, &temporary)?;
    std::fs::rename(&temporary, profile.join("hics-fm-preview"))?;
    #[cfg(feature = "media-preview")]
    {
        std::fs::copy(media, &temporary)?;
        std::fs::rename(&temporary, profile.join("hics-fm-media"))?;
    }
    Ok(())
}

/// MenuControl uses Qt Quick Templates classes, whose private headers must match
/// the installed SDK. Pass the same include roots to C++ and moc.
fn menu_private_includes() -> Result<Vec<std::path::PathBuf>, Box<dyn std::error::Error>> {
    let mut includes = Vec::new();
    for module in ["Core", "Gui", "Qml", "QmlModels", "Quick", "QuickTemplates2", "WaylandClient"] {
        let package = format!("Qt6{module}");
        let qt = pkg_config::Config::new()
            .cargo_metadata(false)
            .atleast_version("6.9")
            .probe(&package)?;
        let name = format!("Qt{module}");
        let root = std::path::PathBuf::from(pkg_config::get_variable(&package, "includedir")?)
            .join(&name)
            .join(&qt.version);
        let private_root = root.join(&name);
        if !private_root.join("private").is_dir() {
            return Err(format!(
                "MenuControl requires matching {package} {} private development headers at {}",
                qt.version,
                private_root.display()
            )
            .into());
        }
        // Private TextInput headers include qplatformdefs.h from the SDK's
        // platform spec, supplied transitively by Qt6Platform in pkg-config.
        if module == "WaylandClient" {
            includes.push(
                std::path::PathBuf::from(pkg_config::get_variable(&package, "includedir")?)
                    .join("QtWaylandGlobal")
                    .join(&qt.version),
            );
        }
        includes.extend(qt.include_paths);
        includes.push(root);
        includes.push(private_root);
    }
    Ok(includes)
}

mod file_manager_codegen;
mod motion_build;
mod qml_cache;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    file_manager_codegen::generate()?;
    for input in ["../../i18n", "../../qml/Hics/Files", "../../scripts/check-translations.py"] {
        println!("cargo:rerun-if-changed={input}");
    }
    for input in [
        "scripts/delegate_budget.py",
        "scripts/style_contracts.py",
        "scripts/presentation_contracts.py",
        "tooling/delegate-debt.json",
        "scripts/check-interaction-map.py",
        "docs/spec/13-interaction.md",
        "qa/interaction/actions.json",
    ] {
        println!("cargo:rerun-if-changed=../../{input}");
    }
    let delegates = Command::new("python3")
        .current_dir("../..")
        .args(["-B", "scripts/delegate_budget.py", "--strict"])
        .output()?;
    if !delegates.status.success() {
        return Err(
            format!("delegate budget: {}", String::from_utf8_lossy(&delegates.stderr)).into()
        );
    }
    let interaction = Command::new("python3")
        .current_dir("../..")
        .args(["-B", "scripts/check-interaction-map.py"])
        .output()?;
    if !interaction.status.success() {
        return Err(format!(
            "interaction registry: {}",
            String::from_utf8_lossy(&interaction.stderr)
        )
        .into());
    }
    let translations = Command::new("python3")
        .current_dir("../..")
        .args(["-B", "scripts/check-translations.py"])
        .output()?;
    if !translations.status.success() {
        return Err(format!(
            "translation gate failed: {}{}",
            String::from_utf8_lossy(&translations.stdout),
            String::from_utf8_lossy(&translations.stderr)
        )
        .into());
    }
    track_blob_sources();
    let menu_includes = menu_private_includes()?;
    let filename_icu = pkg_config::Config::new().atleast_version("70").probe("icu-i18n")?;
    println!("cargo:rerun-if-changed=cpp/filename_paste_policy.h");
    println!("cargo:rerun-if-changed=cpp/filename_paste_policy.cpp");
    println!("cargo:rerun-if-changed=cpp/menu_control.h");
    println!("cargo:rerun-if-changed=cpp/menu_control.cpp");
    println!("cargo:rerun-if-changed=cpp/passive_tap_observer.h");
    println!("cargo:rerun-if-changed=cpp/passive_tap_observer.cpp");
    // Changes to the main translation unit and included smoke probes both require relinking.
    println!("cargo:rerun-if-changed=cpp");
    // Every `.inc` the translation unit includes must be a tracked input. A missing one made
    // `cargo build` report success while the binary was stale, and an agent then spent forty
    // minutes debugging a previous build. Track them by discovery so a new include cannot be
    // forgotten again.
    if let Ok(entries) = std::fs::read_dir("cpp") {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|extension| extension == "inc")
                && let Some(name) = path.file_name().and_then(|name| name.to_str())
            {
                println!("cargo:rerun-if-changed=cpp/{name}");
            }
        }
    }
    println!("cargo:rerun-if-changed=cpp/smoke_paste.inc");
    println!("cargo:rerun-if-changed=cpp/smoke_foreign_paste.inc");
    println!("cargo:rerun-if-changed=cpp/smoke_cut_contract.inc");
    println!("cargo:rerun-if-changed=cpp/smoke_cut_visuals.inc");
    println!("cargo:rerun-if-changed=cpp/smoke_retained_history.inc");
    println!("cargo:rerun-if-changed=cpp/smoke_recovery_navigation.inc");
    println!("cargo:rerun-if-changed=cpp/smoke_file_types.inc");
    println!("cargo:rerun-if-changed=cpp/window_index.inc");
    println!("cargo:rerun-if-changed=cpp/smoke_format.inc");
    println!("cargo:rerun-if-changed=cpp/smoke_live_times.inc");
    println!("cargo:rerun-if-changed=cpp/smoke_crossfs_move.inc");
    println!("cargo:rerun-if-changed=cpp/smoke_native_peer.inc");
    println!("cargo:rerun-if-changed=cpp/smoke_clipboard_snapshot.inc");
    println!("cargo:rerun-if-changed=cpp/smoke_gallery.inc");
    println!("cargo:rerun-if-changed=cpp/smoke_columns_stress.inc");
    println!("cargo:rerun-if-changed=cpp/smoke_tree_copy.inc");
    println!("cargo:rerun-if-changed=cpp/smoke_a11y.inc");
    let wayland = pkg_config::Config::new().atleast_version("1.20").probe("wayland-client")?;
    compile_blob_shaders()?;
    motion_build::embed()?;
    let ui_cache = qml_cache::generate()?;
    let builder =
        cxx_qt_build::CxxQtBuilder::new_qml_module(cxx_qt_build::QmlModule::new("Hics.Files"))
            .qt_module("Quick")
            .qt_module("WaylandClient")
            .qt_module("QuickTemplates2")
            .qt_module("Concurrent")
            .qt_module("DBus");
    let test_models = std::env::var("PROFILE").as_deref() == Ok("debug");
    let builder = if test_models { builder.qt_module("Test") } else { builder };
    let builder = builder
        .file("src/clipboard.rs")
        .files([
            "src/model.rs",
            "src/preferences.rs",
            "src/batch_rename.rs",
            "src/index_search.rs",
            "src/storage.rs",
            "src/places.rs",
            "src/comparison.rs",
            "src/properties.rs",
            "src/preview.rs",
            "src/activation.rs",
            "src/recovery.rs",
            "src/trash_model.rs",
            "src/copy_job.rs",
            "src/paste_job.rs",
            // Format.relativeTime: the bridge lives beside the tested thresholds.
            "src/relative_time.rs",
        ])
        .qrc("../../qml/ui.qrc")
        .cpp_file("cpp/folder_model_shim.h")
        .cpp_file("cpp/application.h")
        .cpp_file("cpp/palette.h")
        .cpp_file("cpp/desktop_progress.h")
        .cpp_file("cpp/portal_client.h")
        .cpp_file("cpp/portal_provider.h")
        .cpp_file("cpp/clipboard_reader.h")
        .cpp_file("cpp/clipboard_barrier.h")
        .cpp_file("cpp/clipboard_intent.h")
        .cpp_file("cpp/blob_raster.h")
        .cpp_file("cpp/format.h");
    // Hics.Native and Hics.Blobs are registered by application.cpp. CXX-Qt
    // 0.10 also exports every cpp_file with QML_ELEMENT under Hics.Files 1.0,
    // shadowing the versioned native MenuControl and its inherited palette.
    let mut native_qt =
        qt_build_utils::QtBuild::new(vec!["Quick".into(), "QuickTemplates2".into()])?;
    let mut native_moc = Vec::new();
    for header in [
        "cpp/thumbnail_item.h",
        "cpp/menu_control.h",
        "cpp/passive_tap_observer.h",
        "cpp/filename_paste_policy.h",
        "cpp/ownership_client.h",
        "cpp/blobs/blobgroup.h",
        "cpp/blobs/blobshape.h",
        "cpp/blobs/blobinvertedrect.h",
    ] {
        println!("cargo:rerun-if-changed={header}");
        let args = cxx_qt_build::MocArguments::default().include_paths(menu_includes.clone());
        native_moc.push(native_qt.moc().compile(Path::new(header), args).cpp);
    }
    // CXX-Qt owns its generated bridge. Compile our handwritten sources
    // separately so their flags cannot mutate the bridge compiler.
    builder.include_dir("cpp").build();
    let mut modules = vec![
        "Core",
        "Gui",
        "Qml",
        "Quick",
        "WaylandClient",
        "QuickTemplates2",
        "Concurrent",
        "DBus",
    ];
    if test_models {
        modules.push("Test");
    }
    let sdk = qt_build_utils::QtBuild::new(modules.into_iter().map(String::from).collect())?;
    let mut cc = Default::default();
    sdk.cargo_link_libraries(&mut cc);
    let name = std::env::var("CARGO_PKG_NAME")?;
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR")?);
    // CXX-Qt 0.10 names the exported header root by crate for CMake only.
    let generated = match (
        std::env::var_os(format!("CXX_QT_EXPORT_CRATE_{name}")),
        std::env::var_os("CXX_QT_EXPORT_DIR"),
    ) {
        (Some(_), Some(dir)) => std::path::PathBuf::from(dir).join("crates").join(&name),
        _ => out.join("cxxqtbuild"),
    }
    .join("include");
    let protocols = pkg_config::get_variable("wayland-protocols", "pkgdatadir")?;
    let xml = Path::new(&protocols).join("unstable/xdg-foreign/xdg-foreign-unstable-v2.xml");
    println!("cargo:rerun-if-changed={}", xml.display());
    println!("cargo:rerun-if-changed=cpp/portal_parent.inc");
    for (mode, file) in [("client-header", "foreign.h"), ("public-code", "foreign.inc")] {
        if !Command::new("wayland-scanner")
            .arg(mode)
            .arg(&xml)
            .arg(out.join(file))
            .status()?
            .success()
        {
            return Err("wayland-scanner failed for xdg-foreign v2".into());
        }
    }
    cc.include(&out);
    cc.include("cpp")
        .includes(sdk.include_paths())
        .include(&generated)
        .include(generated.join(name));
    cc.files(&native_moc);
    if let Some(unit) = &ui_cache {
        cc.define("HICS_UI_CACHE", None).file(unit);
    }
    if test_models {
        cc.define("HICS_MODEL_TESTER", None);
    }
    for path in &menu_includes {
        cc.include(path);
    }
    for path in &filename_icu.include_paths {
        cc.include(path);
    }
    for path in &wayland.include_paths {
        cc.include(path);
    }
    cc.cpp(true)
        .std("c++23")
        .file("cpp/folder_model_shim.cpp")
        .file("cpp/application.cpp")
        .file("cpp/terminal_link.cpp")
        .file("cpp/preview_texture.cpp")
        .file("cpp/thumbnail_item.cpp")
        .file("cpp/virtual_rows.cpp")
        .file("cpp/menu_control.cpp")
        .file("cpp/passive_tap_observer.cpp")
        .file("cpp/filename_paste_policy.cpp")
        .file("cpp/palette.cpp")
        .file("cpp/ownership_client.cpp")
        .file("../hics-fm-hics/cpp/shell_palette.cpp")
        .file("cpp/desktop_progress.cpp")
        .file("cpp/portal_client.cpp")
        .file("cpp/portal_provider.cpp")
        .file("cpp/clipboard_reader.cpp")
        .file("cpp/clipboard_document.cpp")
        .file("cpp/clipboard_barrier.cpp")
        .file("cpp/filename_clipboard_reader.cpp")
        .file("cpp/filename_clipboard_stream.cpp")
        .file("cpp/clipboard_intent.cpp")
        .file("cpp/messages.cpp")
        .file("cpp/format.cpp")
        .include("cpp/blobs")
        .file("cpp/blobs/blobgroup.cpp")
        .file("cpp/blobs/blobshape.cpp")
        .file("cpp/blobs/blobmaterial.cpp")
        .file("cpp/blobs/blobinvertedrect.cpp")
        .file("cpp/blob_raster.cpp");
    compile_preview_helper(cc.get_compiler().to_command())?;
    cc.try_compile("hics_fm_native")?;
    println!("cargo:rerun-if-env-changed=HICS_FM_QML_TOOLING");
    if let Some(destination) = std::env::var_os("HICS_FM_QML_TOOLING") {
        for script in ["check-qml-type-inventory.py", "qml_tooling.py"] {
            println!("cargo:rerun-if-changed=../../scripts/{script}");
        }
        let status = Command::new("python3")
            .args(["-B", "../../scripts/check-qml-type-inventory.py", "--strict", "--out-dir"])
            .arg(std::env::var("OUT_DIR")?)
            .arg("--destination")
            .arg(destination)
            .status()?;
        if !status.success() {
            return Err("QML tooling export failed".into());
        }
    }
    Ok(())
}
