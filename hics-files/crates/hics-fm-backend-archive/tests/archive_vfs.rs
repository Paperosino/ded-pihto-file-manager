//! Independent regression for the read-only archive VFS backend (REQ-OPS-020).
//!
//! The expected member names and payloads below are fixed in this file and the TAR
//! container is built here from raw USTAR blocks. Nothing is derived from the
//! `Archive` decoder. Local files deliberately shadow every archive member so a
//! backend that falls back from a typed `archive://` URI to a local path returns
//! visibly different bytes, or a missing member suddenly exists.

use hics_fm_backend_archive::ArchiveBackend;
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_vfs::{
    EntryKind, FileHandle, Follow, ListOptions, OpContext, StatSync, VfsBackend, VfsError,
};
use std::{error::Error, fs, os::unix::ffi::OsStrExt};
use tempfile::TempDir;

const HELLO: &[u8] = b"hello from the raw TAR fixture\n";
const SPACED: &[u8] = b"name with a space\n";
const DEEP: &[u8] = b"deep payload from the raw TAR fixture\n";
const TOP: &[u8] = b"top level payload\n";
const BIG_LEN: usize = 1024 * 1024 + 37;
const READ_CHUNK: u32 = 64 * 1024;

type Test = Result<(), Box<dyn Error>>;

struct Fixture {
    _dir: TempDir,
    root: String,
    big: Vec<u8>,
}

impl Fixture {
    fn new() -> Result<Self, Box<dyn Error>> {
        let dir = tempfile::tempdir()?;
        let archive = dir.path().join("fixture #1!.tar");
        let big = big_payload();
        fs::write(&archive, raw_tar(&big)?)?;

        // Plausible local fallback targets. Every one differs from the TAR member.
        let decoys = dir.path().join("dir");
        fs::create_dir_all(decoys.join("nested"))?;
        fs::write(decoys.join("hello.txt"), b"LOCAL DECOY, not the TAR payload\n")?;
        fs::write(decoys.join("with space.txt"), b"LOCAL DECOY with space\n")?;
        fs::write(decoys.join("not-in-archive.txt"), b"LOCAL DECOY missing member\n")?;
        fs::write(decoys.join("nested").join("deep.txt"), b"LOCAL DECOY deep\n")?;
        fs::write(dir.path().join("top.bin"), b"LOCAL DECOY top\n")?;
        fs::write(dir.path().join("big.bin"), b"LOCAL DECOY big\n")?;
        fs::write(dir.path().join("local-only.txt"), b"LOCAL ONLY\n")?;
        let literal = dir.path().join("fixture #1!.tar!").join("dir");
        fs::create_dir_all(&literal)?;
        fs::write(literal.join("hello.txt"), b"LOCAL DECOY literal URI path\n")?;

        let root = format!("archive://{}!/", encode(archive.as_os_str().as_bytes()));
        Ok(Self { _dir: dir, root, big })
    }

    fn uri(&self, member: &str) -> Result<Uri, Box<dyn Error>> {
        Ok(Uri::parse(&format!("{}{}", self.root, encode(member.as_bytes())))?)
    }
}

fn cx() -> OpContext {
    OpContext::new(DirGeneration(1))
}

fn octal(field: &mut [u8], value: u64) {
    let digits = field.len() - 1;
    let mut remaining = value;
    for slot in field[..digits].iter_mut().rev() {
        *slot = b'0' + u8::try_from(remaining % 8).unwrap_or(0);
        remaining /= 8;
    }
    field[digits] = 0;
    assert_eq!(remaining, 0, "TAR numeric field does not fit: value={value}, digits={digits}");
}

fn tar_header(name: &str, size: u64, kind: u8) -> [u8; 512] {
    let mut header = [0u8; 512];
    assert!(name.len() < 100, "fixture TAR name does not fit its 100-byte field: {name:?}");
    header[..name.len()].copy_from_slice(name.as_bytes());
    octal(&mut header[100..108], 0o644);
    octal(&mut header[108..116], 0);
    octal(&mut header[116..124], 0);
    octal(&mut header[124..136], size);
    octal(&mut header[136..148], 0);
    header[148..156].fill(b' ');
    header[156] = kind;
    header[257..263].copy_from_slice(b"ustar\0");
    header[263..265].copy_from_slice(b"00");
    let sum: u32 = header.iter().map(|byte| u32::from(*byte)).sum();
    let checksum = format!("{sum:06o}\0 ");
    assert_eq!(checksum.len(), 8, "unexpected TAR checksum width for {name:?}: {checksum:?}");
    header[148..156].copy_from_slice(checksum.as_bytes());
    header
}

fn append_member(
    archive: &mut Vec<u8>,
    name: &str,
    kind: u8,
    payload: &[u8],
) -> Result<(), Box<dyn Error>> {
    archive.extend_from_slice(&tar_header(name, u64::try_from(payload.len())?, kind));
    archive.extend_from_slice(payload);
    let padding = (512 - payload.len() % 512) % 512;
    archive.resize(archive.len() + padding, 0);
    Ok(())
}

fn raw_tar(big: &[u8]) -> Result<Vec<u8>, Box<dyn Error>> {
    let mut archive = Vec::new();
    append_member(&mut archive, "dir/", b'5', b"")?;
    append_member(&mut archive, "dir/hello.txt", b'0', HELLO)?;
    append_member(&mut archive, "dir/with space.txt", b'0', SPACED)?;
    append_member(&mut archive, "dir/nested/", b'5', b"")?;
    append_member(&mut archive, "dir/nested/deep.txt", b'0', DEEP)?;
    append_member(&mut archive, "top.bin", b'0', TOP)?;
    append_member(&mut archive, "big.bin", b'0', big)?;
    archive.resize(archive.len() + 1024, 0);
    Ok(archive)
}

fn big_payload() -> Vec<u8> {
    let mut payload = Vec::with_capacity(BIG_LEN);
    let mut next = 0u8;
    while payload.len() < BIG_LEN {
        payload.push(next);
        next = next.wrapping_add(1);
    }
    payload
}

fn encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut encoded = String::new();
    for &byte in bytes {
        if byte.is_ascii_alphanumeric() || b"/-._~".contains(&byte) {
            encoded.push(char::from(byte));
        } else {
            encoded.push('%');
            encoded.push(char::from(HEX[usize::from(byte >> 4)]));
            encoded.push(char::from(HEX[usize::from(byte & 15)]));
        }
    }
    encoded
}

async fn list_children(
    backend: &ArchiveBackend,
    uri: &Uri,
) -> Result<Vec<(Vec<u8>, EntryKind)>, Box<dyn Error>> {
    let generation = DirGeneration(1);
    let mut stream = backend.list(uri, ListOptions::default(), OpContext::new(generation))?;
    let mut children = Vec::new();
    let mut complete = false;
    while let Some(step) = stream.next().await {
        let batch = step?;
        assert_eq!(batch.generation, generation, "archive listing epoch for {uri}");
        complete = batch.complete;
        for entry in batch.entries {
            children.push((entry.name.as_bytes().to_vec(), entry.kind));
        }
    }
    assert!(complete, "archive listing for {uri} did not end with a completed batch");
    stream.close().await?;
    children.sort_by(|left, right| left.0.cmp(&right.0));
    Ok(children)
}

async fn read_member(handle: &FileHandle) -> Result<Vec<u8>, Box<dyn Error>> {
    let mut bytes = Vec::new();
    loop {
        let offset = u64::try_from(bytes.len())?;
        let chunk = handle.read_at(offset, READ_CHUNK, cx()).await?;
        if chunk.is_empty() {
            return Ok(bytes);
        }
        bytes.extend_from_slice(&chunk);
    }
}

#[tokio::test]
async fn typed_archive_vfs_stats_lists_and_streams_bytes_from_raw_tar_oracle() -> Test {
    let fixture = Fixture::new()?;
    let backend = ArchiveBackend::default();

    let file_uri = fixture.uri("dir/hello.txt")?;
    let file = backend.stat(&file_uri, Follow::NoFollow, StatSync::Cached, cx()).await?;
    assert_eq!(file.kind, EntryKind::File, "archive file kind for {file_uri}");
    assert_eq!(file.size, Some(u64::try_from(HELLO.len())?), "archive file size for {file_uri}");

    let directory_uri = fixture.uri("dir/")?;
    let directory = backend.stat(&directory_uri, Follow::NoFollow, StatSync::Cached, cx()).await?;
    assert_eq!(directory.kind, EntryKind::Directory, "archive directory kind for {directory_uri}");

    let root_uri = fixture.uri("")?;
    let root_children = list_children(&backend, &root_uri).await?;
    assert_eq!(
        root_children,
        vec![
            (b"big.bin".to_vec(), EntryKind::File),
            (b"dir".to_vec(), EntryKind::Directory),
            (b"top.bin".to_vec(), EntryKind::File),
        ],
        "archive root must list only direct children for {root_uri}"
    );
    let directory_children = list_children(&backend, &directory_uri).await?;
    assert_eq!(
        directory_children,
        vec![
            (b"hello.txt".to_vec(), EntryKind::File),
            (b"nested".to_vec(), EntryKind::Directory),
            (b"with space.txt".to_vec(), EntryKind::File),
        ],
        "archive directory must list only direct children for {directory_uri}"
    );

    let handle = backend.open_read(&file_uri, cx()).await?;
    assert_eq!(read_member(&handle).await?, HELLO, "streamed hello payload for {file_uri}");
    handle.close();

    let spaced_uri = fixture.uri("dir/with space.txt")?;
    let spaced = backend.open_read(&spaced_uri, cx()).await?;
    assert_eq!(
        read_member(&spaced).await?,
        SPACED,
        "streamed spaced-name payload for {spaced_uri}"
    );
    spaced.close();

    let big_uri = fixture.uri("big.bin")?;
    let big = backend.open_read(&big_uri, cx()).await?;
    assert_eq!(
        read_member(&big).await?,
        fixture.big,
        "chunked stream of a member larger than one MiB for {big_uri}"
    );
    let error = match big.read_at(0, 1_048_577, cx()).await {
        Ok(bytes) => {
            return Err(
                format!("over-one-MiB read returned {} bytes for {big_uri}", bytes.len()).into()
            );
        },
        Err(error) => error,
    };
    assert_eq!(
        error.code(),
        "vfs.invalid_input",
        "over-one-MiB read must be refused by the handle for {big_uri}: {error:?}"
    );
    big.close();
    Ok(())
}

#[tokio::test]
async fn missing_members_never_fall_back_to_matching_local_decoys() -> Test {
    let fixture = Fixture::new()?;
    let backend = ArchiveBackend::default();
    let missing = fixture.uri("dir/not-in-archive.txt")?;

    let error = match backend.stat(&missing, Follow::NoFollow, StatSync::Cached, cx()).await {
        Ok(value) => {
            return Err(format!(
                "missing archive member was statted via local decoy as {value:?}: {missing}"
            )
            .into());
        },
        Err(error) => error,
    };
    assert_eq!(
        error.code(),
        "vfs.not_found",
        "missing archive member stat must be not found for {missing}: {error:?}"
    );
    assert!(
        matches!(&error, VfsError::NotFound { uri } if uri == &missing),
        "missing archive member stat must carry its URI for {missing}: {error:?}"
    );

    let error = match backend.open_read(&missing, cx()).await {
        Ok(_) => {
            return Err(
                format!("missing archive member opened through a local decoy: {missing}").into()
            );
        },
        Err(error) => error,
    };
    assert_eq!(
        error.code(),
        "vfs.not_found",
        "missing archive member open must be not found for {missing}: {error:?}"
    );
    assert!(
        matches!(&error, VfsError::NotFound { uri } if uri == &missing),
        "missing archive member open must carry its URI for {missing}: {error:?}"
    );
    Ok(())
}
