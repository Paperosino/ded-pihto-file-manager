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
    // Pillow Image.new("RGBA", (1, 1), (255, 0, 0, 255)), saved as PNG.
    // Includes the helper's two-byte image discriminator. Expected URI from Python base64.
    const RED: &[u8] = b"P\n\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01\0\0\0\x01\x08\x06\0\0\0\x1f\x15\xc4\x89\
        \0\0\0\rIDATx\x9cc\xf8\xcf\xc0\xf0\x1f\0\x05\0\x01\xff\x89\x99=\x1d\0\0\0\0IEND\xaeB\x60\x82";

    #[test]
    fn sealed_png_round_trip_and_size_gate() -> Result<(), Box<dyn std::error::Error>> {
        use super::super::{Prepared, parse_reply};
        use std::os::unix::fs::FileExt;
        let mut file = create()?;
        let mut writer = file.try_clone()?;
        writer.write_all(RED)?;
        file.rewind()?;
        let bytes = collect(file, RED.len())?;
        assert_eq!(bytes, RED);
        assert!(writer.write_at(b"x", 2).is_err(), "duplicate could overwrite sealed PNG");
        assert!(writer.set_len(0).is_err(), "duplicate could truncate sealed PNG");
        assert!(writer.write_all(b"x").is_err(), "duplicate could append to sealed PNG");
        let expected = concat!(
            "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJ",
            "AAAADUlEQVR4nGP4z8DwHwAFAAH/iZk9HQAAAABJRU5ErkJggg=="
        );
        assert_eq!(parse_reply(bytes), Ok(Prepared::Image(expected.to_owned())));

        let mut oversized = create()?;
        oversized.write_all(RED)?;
        let mut duplicate = oversized.try_clone()?;
        duplicate.rewind()?;
        // A shared file offset and empty pool distinguish early refusal from read-then-check.
        let empty = Mutex::new(Vec::new());
        assert_eq!(collect_into(oversized, RED.len() - 1, &empty), Err("output_too_large"));
        assert_eq!(duplicate.stream_position()?, 0);
        assert!(duplicate.set_len(0).is_err(), "oversized result was not sealed");
        Ok(())
    }

    #[test]
    fn rejects_broken_png_envelopes() -> Result<(), Box<dyn std::error::Error>> {
        let reject = |data: &[u8]| -> Result<(), Box<dyn std::error::Error>> {
            let mut file = create()?;
            file.write_all(data)?;
            let bytes = collect(file, 256)?;
            assert_eq!(super::super::parse_reply(bytes), Err("invalid_reply"), "{data:?}");
            Ok(())
        };
        // Include every truncation inside IDAT and IEND, even an otherwise complete IHDR.
        for len in 2..RED.len() {
            reject(&RED[..len])?;
        }
        for crc in [29, 54, 66] {
            let mut damaged = RED.to_vec();
            damaged[2 + crc] ^= 1;
            reject(&damaged)?;
        }
        reject(&[&RED[..35], &RED[60..]].concat())?; // valid IHDR and IEND, no IDAT
        reject(&[RED, b"tail"].concat())?;
        reject(&[b"P\nRIFF".as_slice(), b"\0\0\0\0WEBP", &RED[2..]].concat())?;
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
