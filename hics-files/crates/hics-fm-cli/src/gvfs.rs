//! JSON lines for already mounted GVfs locations. Never log mount specs or secret fields.
use hics_fm_backend_gvfs::{Client, Info, StatPolicy, mounts};
use hics_fm_core::DirGeneration;
use hics_fm_vfs::OpContext;
use hics_fm_vfs::VfsError;
use std::{
    error::Error,
    io::{self, Write},
    os::unix::ffi::OsStrExt,
};

fn entry(info: Info) -> serde_json::Value {
    let m = info.metadata;
    serde_json::json!({
        "name":info.name.as_deref().and_then(|s|std::str::from_utf8(s).ok()),
        "name_bytes":info.name,
        "can_read":info.can_read,"can_write":info.can_write,"can_delete":info.can_delete,
        "kind":format!("{:?}",m.kind),
        "volume":info.volume.map(|v|v.0),
        "size":m.size,"mode":m.mode,"uid":m.uid,"gid":m.gid,"nlink":m.nlink,
        "ino":m.ino,"blocks":m.blocks,
        "modified":m.mtime.map(|t|(t.sec,t.nsec)),
        "created":m.btime.map(|t|(t.sec,t.nsec)),
    })
}

pub(super) fn run(
    factory: crate::RuntimeFactory,
    mut args: impl Iterator<Item = std::ffi::OsString>,
) -> Result<(), Box<dyn Error>> {
    let command = args.next().ok_or(crate::Usage("expected gvfs mounts, monitor, list or stat"))?;
    let cx = OpContext::new(DirGeneration(1));
    let runtime = factory(crate::RuntimeMode::Local)?;
    let mut out = io::BufWriter::new(io::stdout().lock());
    if command == "monitor" && args.next().is_none() {
        runtime.block_on(hics_fm_backend_gvfs::monitor(&cx,|result|{
            let event=match result {
                Ok(rows)=>serde_json::json!({"event":"snapshot","mounts":rows.into_iter().map(|m|m.key()).collect::<Vec<_>>()}),
                Err(_)=>serde_json::json!({"event":"BackendUnavailable"}),
            };
            if writeln!(out,"{event}").and_then(|()|out.flush()).is_err(){cx.cancellation.cancel();}
        }))?;
        return Ok(());
    }
    if command == "mounts" && args.next().is_none() {
        for mount in runtime.block_on(mounts(&cx))? {
            writeln!(out, "{}", serde_json::json!({"id":mount.key(),"type":mount.kind()}))?;
        }
        out.flush()?;
        return Ok(());
    }
    if command != "list" && command != "stat" {
        return Err(crate::Usage("expected gvfs mounts, monitor, list or stat").into());
    }
    let key = args.next().ok_or(crate::Usage("missing mount ID from gvfs mounts"))?;
    let path = args.next().ok_or(crate::Usage("missing absolute path within the mount"))?;
    let policy = match args.next() {
        None => StatPolicy::CheapOnly,
        Some(arg) if arg == "--full" && command == "list" && args.next().is_none() => {
            StatPolicy::Full
        },
        _ => return Err(crate::Usage("only gvfs list accepts --full").into()),
    };
    let mount = runtime
        .block_on(mounts(&cx))?
        .into_iter()
        .find(|m| Some(m.key().as_str()) == key.to_str())
        .ok_or("mount unavailable")?;
    let mut client = Client::default();
    if command == "stat" {
        let info = runtime.block_on(client.stat(&mount, path.as_bytes(), &cx))?;
        writeln!(out, "{}", entry(info))?;
    } else {
        runtime.block_on(client.list(&mount, path.as_bytes(), policy, &cx, |rows| {
            let batch: Vec<_> = rows.into_iter().map(entry).collect();
            writeln!(out, "{}", serde_json::json!({"entries":batch}))
                .map_err(|source| VfsError::Io { source, uri: None })
        }))?;
    }
    out.flush()?;
    Ok(())
}
