//! Bounded, read-only TAR snapshots. No extracted path is ever passed to the OS.
use super::{Error, Input, OpContext, Result, invalid};
use std::io::{Read, SeekFrom};

const MAX_SNAPSHOT: u64 = 64 << 20;

fn drain(reader: &mut dyn Read, length: u64) -> Result<Vec<u8>> {
    let limit = MAX_SNAPSHOT.min(length.saturating_mul(super::MAX_STREAM_COMPRESSION_RATIO));
    let mut buffer = vec![0; 65536];
    let mut bytes = Vec::new();
    loop {
        let count = reader.read(&mut buffer)?;
        if count == 0 {
            return Ok(bytes);
        }
        if bytes.len() + count > usize::try_from(limit)? {
            return invalid("compressed TAR exceeds snapshot or ratio limit");
        }
        bytes.extend_from_slice(&buffer[..count]);
    }
}

pub(super) fn tar_snapshot(
    input: &mut dyn Input,
    file: &std::fs::File,
    cx: Option<&OpContext>,
) -> Result<Option<Vec<u8>>> {
    let length = input.seek(SeekFrom::End(0))?;
    if length < 4 {
        return Ok(None);
    }
    let signature = super::read_at(input, 0, 4)?;
    input.seek(SeekFrom::Start(0))?;
    let rar = signature == *b"Rar!";
    if rar && !cfg!(feature = "archive-rar") {
        return Err(super::VfsError::Unsupported { op: "read_rar", scheme: "archive" }.into());
    }
    let seven = signature == [55, 122, 188, 175];
    if !signature.starts_with(b"BZh")
        && signature != [253, 55, 122, 88]
        && !seven
        && !rar
        && !signature.starts_with(&[31, 139])
        && signature != [40, 181, 47, 253]
    {
        return Ok(None);
    }
    if cx.is_some() {
        // Streaming offsets must refer to the original descriptor.
        return Err(
            super::VfsError::Unsupported { op: "open_stream_source", scheme: "archive" }.into()
        );
    }
    if length > MAX_SNAPSHOT {
        return invalid("compressed TAR exceeds input limit");
    }
    super::archive_worker::snapshot(file).map(Some)
}

pub(super) fn expand(source: &[u8]) -> Result<Vec<u8>> {
    let length = u64::try_from(source.len())?;
    let input = std::io::Cursor::new(source);
    let bytes = if source.starts_with(b"BZh") {
        let mut reader = bzip2::bufread::BzDecoder::new(input);
        let data = drain(&mut reader, length)?;
        if reader.into_inner().position() != length {
            return invalid("trailing bzip2 data");
        }
        data
    } else if source.starts_with(&[253, 55, 122, 88]) {
        let mut reader = lzma_rust2::XzReader::new(input, false);
        let data = drain(&mut reader, length)?;
        if reader.into_inner().position() != length {
            return invalid("trailing xz data");
        }
        data
    } else if source.starts_with(&[31, 139]) {
        let mut reader = flate2::bufread::GzDecoder::new(std::io::BufReader::new(input));
        let data = drain(&mut reader, length)?;
        if reader.into_inner().read(&mut [0])? != 0 {
            return invalid("trailing data after gzip frame");
        }
        data
    } else {
        let mut reader = ruzstd::StreamingDecoder::new(input)
            .map_err(|_| Error::Invalid("invalid zstd frame"))?;
        let data = drain(&mut reader, length)?;
        let (source, decoder) = reader.into_parts();
        if source.position() != length
            || decoder
                .get_checksum_from_data()
                .is_some_and(|sum| Some(sum) != decoder.get_calculated_checksum())
            || (decoder.content_size() != 0 && decoder.content_size() != u64::try_from(data.len())?)
        {
            return invalid("inconsistent zstd frame");
        }
        data
    };
    Ok(bytes)
}
