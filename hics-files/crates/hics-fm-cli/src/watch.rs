//! Stream observation hints without printing names. A rescan covers the entire root.
use super::*;
use hics_fm_vfs::{WatchEvent, WatchMode};

pub(super) fn run(
    mut args: impl Iterator<Item = std::ffi::OsString>,
) -> Result<(), Box<dyn Error>> {
    let root = args.next().ok_or(crate::Usage("missing absolute directory path"))?;
    let uri = Uri::from_absolute_bytes(root.as_bytes())?;
    let mut depth = None;
    let mut max_dirs = None;
    while let Some(key) = args.next() {
        let arg = args.next().ok_or(crate::Usage("missing numeric value"))?;
        let number = arg.to_str().ok_or(crate::Usage("invalid number"))?;
        match key.to_str() {
            Some("--depth") => depth = Some(number.parse::<u8>()?),
            Some("--max-dirs") => max_dirs = Some(number.parse::<u32>()?),
            _ => return Err(crate::Usage("expected --depth or --max-dirs").into()),
        }
    }
    let mode = match (depth, max_dirs) {
        (None, None) => WatchMode::Shallow,
        (Some(d), None) => WatchMode::recursive(d),
        (Some(depth), Some(max_dirs)) => WatchMode::Recursive { depth, max_dirs },
        _ => return Err(crate::Usage("--max-dirs requires --depth").into()),
    };
    tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
        let mut stream = LocalBackend.observe(&uri, mode, OpContext::new(DirGeneration(1))).await?;
        let mut out = io::stdout().lock();
        let mut event = "ready";
        loop {
            let coverage = stream.tree_coverage();
            writeln!(
                out,
                "{}",
                serde_json::json!({
                    "event":event,"id":stream.watch_id(),
                    "mechanism":format!("{:?}",stream.mechanism()),
                    "native":coverage.map(|(n,_)|n),"polling":coverage.map(|(_,p)|p)
                })
            )?;
            out.flush()?;
            event = match stream.next_event().await? {
                None => return Ok(()),
                Some(WatchEvent::Overflow) => "overflow",
                Some(WatchEvent::Unmounted) => "unmounted",
                Some(WatchEvent::Rescan { .. }) => "rescan",
            };
        }
    })
}
