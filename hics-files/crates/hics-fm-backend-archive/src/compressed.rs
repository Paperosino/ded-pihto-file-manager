//! Bounded, read-only TAR snapshots. No extracted path is ever passed to the OS.
use super::{Error, Input, OpContext, Result, invalid};
use std::io::{Read, Seek, SeekFrom, Write};

pub(super) fn tar_snapshot(
    input: &mut dyn Input,
    file: &std::fs::File,
    cx: Option<&OpContext>,
    allow_snapshot: bool,
) -> Result<Option<std::fs::File>> {
    let length = input.seek(SeekFrom::End(0))?;
    if length < 4 {
        return Ok(None);
    }
    let signature = super::read_at(input, 0, 4)?;
    input.seek(SeekFrom::Start(0))?;
    if signature == *b"MSCF" {
        // A USTAR member may start with MSCF.
        // Never reinterpret a valid native archive or a rejected native TAR.
        if length >= 512 && super::read_at(input, 257, 5)? == b"ustar" {
            return Ok(None);
        }
        match super::index::load(input, cx) {
            Ok(_) => return Ok(None),
            Err(Error::Invalid("not a ZIP archive")) => {},
            Err(error) => return Err(error),
        }
        input.seek(SeekFrom::Start(0))?;
    }
    let rar = signature == *b"Rar!";
    if rar && !cfg!(feature = "archive-rar") {
        return Err(super::VfsError::Unsupported { op: "read_rar", scheme: "archive" }.into());
    }
    let seven = signature == [55, 122, 188, 175];
    if !signature.starts_with(b"BZh")
        && signature != *b"MSCF"
        && signature != [253, 55, 122, 88]
        && !seven
        && !rar
        && !signature.starts_with(&[31, 139])
        && signature != [40, 181, 47, 253]
    {
        return Ok(None);
    }
    if !allow_snapshot {
        // Streaming offsets must refer to the original descriptor.
        return Err(
            super::VfsError::Unsupported { op: "open_stream_source", scheme: "archive" }.into()
        );
    }
    super::archive_worker::snapshot(file, cx).map(Some)
}

pub(super) fn expand(source: std::fs::File, magic: &[u8], out: &mut impl Write) -> Result<()> {
    let length = source.metadata()?.len();
    let input = std::io::BufReader::with_capacity(256 * 1024, source);
    if magic.starts_with(b"BZh") {
        let mut reader = bzip2::bufread::BzDecoder::new(input);
        std::io::copy(&mut reader, out)?;
        if reader.into_inner().stream_position()? != length {
            return invalid("trailing bzip2 data");
        }
    } else if magic.starts_with(&[253, 55, 122, 88]) {
        let mut reader = lzma_rust2::XzReader::new(input, false);
        std::io::copy(&mut reader, out)?;
        if reader.into_inner().stream_position()? != length {
            return invalid("trailing xz data");
        }
    } else if magic.starts_with(&[31, 139]) {
        let mut reader = flate2::bufread::GzDecoder::new(input);
        std::io::copy(&mut reader, out)?;
        if reader.into_inner().read(&mut [0])? != 0 {
            return invalid("trailing data after gzip frame");
        }
    } else {
        expand_zstd(input, out)?;
    };
    Ok(())
}

fn expand_zstd(input: impl std::io::BufRead, out: &mut impl Write) -> Result<()> {
    // libzstd validates the declared size and optional checksum. Cap its
    // history independently of the worker's output and address-space limits.
    let mut reader = zstd::stream::read::Decoder::with_buffer(input)?.single_frame();
    reader.window_log_max(27)?;
    std::io::copy(&mut reader, out)?;
    if reader.finish().read(&mut [0])? != 0 {
        return invalid("inconsistent zstd frame");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn zstd_requires_one_complete_checked_frame() -> std::io::Result<()> {
        let data = b"bounded snapshot";
        let mut encoder = zstd::stream::Encoder::new(Vec::new(), 1)?;
        encoder.include_checksum(true)?;
        encoder.write_all(data)?;
        let frame = encoder.finish()?;
        let mut decoded = Vec::new();
        assert!(expand_zstd(frame.as_slice(), &mut decoded).is_ok(), "valid frame rejected");
        assert_eq!(decoded, data);
        let mut damaged = frame.clone();
        let tail = damaged.last_mut().ok_or_else(|| std::io::Error::other("missing checksum"))?;
        *tail ^= 1;
        let mut short = frame.clone();
        short.pop();
        let mut trailing = frame.clone();
        trailing.push(0);
        let mut pair = frame.clone();
        pair.extend_from_slice(&frame);
        for (case, input) in [
            ("checksum", damaged),
            ("truncation", short),
            ("suffix", trailing),
            ("two frames", pair),
        ] {
            assert!(
                expand_zstd(input.as_slice(), &mut Vec::new()).is_err(),
                "accepted invalid frame: {case}"
            );
        }
        Ok(())
    }
}
