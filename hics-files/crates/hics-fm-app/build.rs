//! Link Qt resource and plugin object files exported by the bridge dependency.
fn main() {
    cxx_qt_build::CxxQtBuilder::new().build();
}
