//! A child receives only a writable duplicate. Seal before trusting length or data.
use rustix::fs::{MemfdFlags, SealFlags, fcntl_add_seals, memfd_create};
use std::{
    fs::File,
    io::{Read, Seek},
    sync::{LazyLock, Mutex},
};
const CHUNK: usize = 65536;
type Pool = Mutex<Vec<Vec<u8>>>;
fn pool() -> Pool {
    Mutex::new((0..32).map(|_| vec![0; CHUNK]).collect())
}
static BUFFERS: LazyLock<Pool> = LazyLock::new(pool);
pub(super) fn create() -> Result<File, &'static str> {
    memfd_create(c"hics-preview", MemfdFlags::CLOEXEC | MemfdFlags::ALLOW_SEALING)
        .map(File::from)
        .map_err(|_| "helper_failed")
}
pub(super) fn collect(file: File, limit: usize) -> Result<Vec<u8>, &'static str> {
    collect_into(file, limit, &BUFFERS)
}
fn collect_into(mut file: File, limit: usize, pool: &Pool) -> Result<Vec<u8>, &'static str> {
    fcntl_add_seals(
        &file,
        SealFlags::WRITE | SealFlags::GROW | SealFlags::SHRINK | SealFlags::SEAL,
    )
    .map_err(|_| "helper_failed")?;
    let len = usize::try_from(file.metadata().map_err(|_| "helper_failed")?.len())
        .map_err(|_| "output_too_large")?;
    if len > limit {
        return Err("output_too_large");
    }
    file.rewind().map_err(|_| "helper_failed")?;
    let mut output = Vec::with_capacity(len);
    let mut scratch = pool.lock().map_err(|_| "helper_failed")?.pop().ok_or("helper_failed")?;
    let result = read_chunks(&mut file, &mut scratch, &mut output, len);
    pool.lock().map_err(|_| "helper_failed")?.push(scratch);
    result.map(|()| output).map_err(|_| "helper_failed")
}
fn read_chunks(
    file: &mut File,
    buf: &mut [u8],
    out: &mut Vec<u8>,
    len: usize,
) -> std::io::Result<()> {
    while out.len() < len {
        let count = (len - out.len()).min(buf.len());
        let chunk = buf
            .get_mut(..count)
            .filter(|v| !v.is_empty())
            .ok_or_else(|| std::io::Error::other("empty preview buffer"))?;
        file.read_exact(chunk)?;
        out.extend_from_slice(chunk);
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    #[test]
    fn sealed_reply() -> Result<(), Box<dyn std::error::Error>> {
        for data in [b"P\nshort".as_slice(), b"P\nnot a png at all................"] {
            let mut file = create()?;
            let mut writer = file.try_clone()?;
            file.write_all(data)?;
            assert!(
                super::super::parse_reply(collect(file, 100)?).is_err(),
                "accepted malformed image reply"
            );
            assert!(writer.write_all(b"changed").is_err(), "sealed output remained writable");
        }
        let file = create()?;
        file.set_len(101)?;
        assert_eq!(collect(file, 100), Err("output_too_large"));
        Ok(())
    }
    #[test]
    fn repeated_requests_reuse_the_same_buffer_pool() -> Result<(), Box<dyn std::error::Error>> {
        let buffers = pool();
        let pointers = || -> Result<std::collections::HashSet<_>, &'static str> {
            Ok(buffers.lock().map_err(|_| "lock")?.iter().map(Vec::as_ptr).collect())
        };
        let original = pointers()?;
        assert_eq!(original.len(), 32);
        for _ in 0..1000 {
            let mut file = create()?;
            file.write_all(&[1; 32])?;
            file.set_len(65537)?;
            let bytes = collect_into(file, 65537, &buffers)?;
            assert_eq!(bytes.len(), 65537);
            assert_eq!(&bytes[..32], &[1; 32]);
            assert_eq!(bytes[65536], 0);
            buffers.lock().map_err(|_| "lock")?.rotate_left(1);
        }
        assert_eq!(original, pointers()?);
        Ok(())
    }
}

#[cfg(test)]
mod boundary_tests {
    use super::*;
    #[test]
    fn empty_buffer_fails_instead_of_spinning() -> std::io::Result<()> {
        let mut file = tempfile::tempfile()?;
        let mut out = Vec::new();
        read_chunks(&mut file, &mut [], &mut out, 0)?;
        assert!(
            read_chunks(&mut file, &mut [], &mut out, 1).is_err(),
            "empty buffer cannot advance"
        );
        assert!(out.is_empty(), "unexpected bytes");
        Ok(())
    }
}
