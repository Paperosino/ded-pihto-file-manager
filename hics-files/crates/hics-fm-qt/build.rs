//! Build the Hics.Files QML module and its C++ projection cache.
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let icu = pkg_config::Config::new().atleast_version("70").probe("icu-uc")?;
    let wayland = pkg_config::Config::new().atleast_version("1.20").probe("wayland-client")?;
    cxx_qt_build::CxxQtBuilder::library(cxx_qt_build::Interface::default())
        .qt_module("Quick")
        .qt_module("Concurrent")
        .qt_module("DBus")
        .file("src/search_text.rs")
        .file("src/clipboard.rs")
        .qml_module(cxx_qt_build::QmlModule {
            uri: "Hics.Files",
            rust_files: &[
                "src/model.rs",
                "src/properties.rs",
                "src/activation.rs",
                "src/recovery.rs",
                "src/copy_job.rs",
            ],
            qml_files: &[] as &[&str],
            ..Default::default()
        })
        .qrc("ui.qrc")
        .qobject_header("cpp/folder_model_shim.h")
        .qobject_header("cpp/application.h")
        .qobject_header("cpp/palette.h")
        .qobject_header("cpp/portal_client.h")
        .qobject_header("cpp/clipboard_reader.h")
        .qobject_header("cpp/clipboard_intent.h")
        .cc_builder(|cc| {
            for path in &icu.include_paths {
                cc.include(path);
            }
            for path in &wayland.include_paths {
                cc.include(path);
            }
            cc.std("c++23")
                .include("cpp")
                .file("cpp/folder_model_shim.cpp")
                .file("cpp/application.cpp")
                .file("cpp/palette.cpp")
                .file("cpp/portal_client.cpp")
                .file("cpp/clipboard_reader.cpp")
                .file("cpp/clipboard_intent.cpp")
                .file("cpp/search_text.cpp");
        })
        .build();
    Ok(())
}
