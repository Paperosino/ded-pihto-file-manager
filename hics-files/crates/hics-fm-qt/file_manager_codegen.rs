//! Closed schema: fail the build on any unknown ABI rather than ignoring arguments.
use std::{error::Error, fs, path::PathBuf};

pub(crate) fn generate() -> Result<(), Box<dyn Error>> {
    let source = "../../data/dbus/org.freedesktop.FileManager1.xml";
    println!("cargo:rerun-if-changed={source}");
    let xml = fs::read_to_string(source)?;
    let mut lines = xml.lines().map(str::trim);
    if lines.next() != Some(r#"<node name="/org/freedesktop/FileManager1">"#)
        || lines.next() != Some(r#"<interface name="org.freedesktop.FileManager1">"#)
    {
        return Err("FileManager1 path or interface changed".into());
    }
    let mut methods = String::new();
    for _ in 0..3 {
        let name = lines
            .next()
            .and_then(|s| s.strip_prefix("<method name=\""))
            .and_then(|s| s.strip_suffix("\">"))
            .ok_or("missing method")?;
        let rust = match name {
            "ShowItems" => "show_items",
            "ShowFolders" => "show_folders",
            "ShowItemProperties" => "show_item_properties",
            _ => return Err("unknown FileManager1 method".into()),
        };
        if lines.next() != Some(r#"<arg type="as" name="URIs" direction="in"/>"#)
            || lines.next() != Some(r#"<arg type="s" name="StartupId" direction="in"/>"#)
            || lines.next() != Some("</method>")
        {
            return Err("unexpected FileManager1 arguments".into());
        }
        methods.push_str(&format!(
            r#"
            #[zbus(name="{name}")]
            fn {rust}(&self, uris: Vec<String>, startup_id: String) -> zbus::fdo::Result<()> {{
                self.dispatch("{name}",uris,startup_id)
            }}
        "#
        ));
    }
    if !lines.eq(["</interface>", "</node>"]) {
        return Err("unexpected FileManager1 content".into());
    }
    let out = PathBuf::from(std::env::var_os("OUT_DIR").ok_or("no output directory")?);
    fs::write(
        out.join("file_manager.rs"),
        format!(
            r#"
        #[zbus::interface(name="org.freedesktop.FileManager1")]
        impl Endpoint {{ {methods} }}
        #[zbus::interface(name="org.hics.Files.Manager1")]
        impl Manager {{ {methods} }}
    "#
        ),
    )?;
    Ok(())
}
