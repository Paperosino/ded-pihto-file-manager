//! Evaluate bounded upstream MIME fixtures without opening any supplied filename.
use hics_fm_backend_local::{MimeCache, ObjectKind, SNIFF_LIMIT, resolve_mime};
use std::io::{self, BufRead, Read};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cache = MimeCache::shared().ok_or("missing shared MIME cache")?;
    let mut stream = io::stdin().lock();
    let mut header = String::new();
    let mut bytes = [0; SNIFF_LIMIT];
    while stream.read_line(&mut header)? != 0 {
        let (size, name) = header.trim_end().split_once('\t').ok_or("missing name")?;
        let data = bytes.get_mut(..size.parse::<usize>()?).ok_or("oversized sample")?;
        stream.read_exact(data)?;
        println!("{}", resolve_mime(Some(cache), ObjectKind::File, name, Some(data)));
        header.clear();
    }
    Ok(())
}
