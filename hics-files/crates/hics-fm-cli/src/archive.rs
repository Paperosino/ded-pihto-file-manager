//! Read-only archive commands. Member data is emitted only after integrity checks.
use hics_fm_backend_archive::{Address, Archive, Legacy};
use std::{
    ffi::OsString,
    io::{self, IsTerminal, Write},
};
pub(super) fn run(
    command: &str,
    path: OsString,
    args: impl Iterator<Item = OsString>,
) -> Result<(), Box<dyn std::error::Error>> {
    let read = command == "read";
    let mut depth = 2;
    let mut encoding = Legacy::Auto;
    let mut chunk = hics_fm_backend_archive::DEFAULT_CHUNK;
    let mut hidden = false;
    let mut json = false;
    for arg in args {
        let arg = arg.to_str().ok_or(crate::Usage("invalid archive option"))?;
        match arg {
            "--hidden" if command == "list" => hidden = true,
            "--json" if !read => json = true,
            "--encoding=cp866" if !read => encoding = Legacy::Dos,
            "--encoding=cp1251" if !read => encoding = Legacy::Windows,
            _ if arg.starts_with("--archive.io_chunk_bytes=") => {
                chunk = arg.trim_start_matches("--archive.io_chunk_bytes=").parse()?
            },
            _ if arg.starts_with("--archive.max_chain_depth=") => {
                depth = arg.trim_start_matches("--archive.max_chain_depth=").parse()?;
                if !(1..=8).contains(&depth) {
                    return Err(crate::Usage("archive depth must be 1..8").into());
                }
            },
            _ => return Err(crate::Usage("unknown archive option").into()),
        }
    }
    let mut address =
        Address::parse(path.to_str().ok_or(crate::Usage("archive URI must be text"))?, depth)?;
    let selected = if command == "stat" { address.select_parent() } else { None };
    let mut archive = Archive::open_with_chunk(address, chunk)?;
    if archive.truncated() {
        writeln!(
            io::stderr().lock(),
            "Damaged archive: recovered entries only, integrity is not guaranteed"
        )?;
    }
    let mut out = io::BufWriter::new(io::stdout().lock());
    if read {
        if io::stdout().is_terminal() {
            return Err(crate::Usage("redirect binary archive output to a file or pipe").into());
        }
        io::copy(&mut archive.open_entry()?, &mut out)?;
    } else {
        let entries = archive.list_with_encoding(encoding)?;
        if command == "stat" {
            let value = if let Some(name) = selected {
                let entry = entries
                    .iter()
                    .find(|row| row.name.as_bytes() == name)
                    .ok_or("archive entry not found")?;
                metadata(entry)
            } else {
                serde_json::json!({"directory":true,"children":entries.len()})
            };
            serde_json::to_writer(&mut out, &value)?;
            writeln!(out)?;
        } else {
            let mut first = true;
            if json {
                out.write_all(b"[")?;
            }
            for entry in entries {
                if !hidden && entry.name.is_hidden() {
                    continue;
                }
                if json {
                    if !first {
                        out.write_all(b",")?;
                    }
                    first = false;
                    serde_json::to_writer(&mut out, &metadata(&entry))?;
                } else {
                    writeln!(out, "{}", entry.uri)?;
                }
            }
            if json {
                out.write_all(b"]\n")?;
            }
        }
    }
    out.flush()?;
    Ok(())
}

fn metadata(entry: &hics_fm_backend_archive::Entry) -> serde_json::Value {
    serde_json::json!({
        "name":entry.label,"encoding_uncertain":entry.uncertain,"truncated":entry.truncated,
        "original_bytes":entry.original,"encoding":entry.encoding,"uri":entry.uri,
        "directory":entry.directory,"size":entry.size,"method":entry.method,
        "encrypted":entry.encrypted,"mtime":entry.modified,
        "mtime_display":entry.modified.and_then(|t|chrono::DateTime::from_timestamp(t,0)).map_or_else(||"—".to_string(),|d|d.to_rfc3339())
    })
}
