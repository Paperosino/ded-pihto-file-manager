//! End-to-end archive stream regressions through the real archive backend,
//! the shared operation engine and the local destination backend.
//!
//! Fixtures are raw USTAR and raw ZIP containers built in this file; payload bytes
//! and CRC-32 values come from the independent generator/oracle below, never from
//! the production decoder or index. The direct reader coverage lives in
//! `archive_stream.rs`; this file owns engine/journal, corruption, gating and
//! cancellation checks and stays within the 1500-line limit.

use flate2::{Compression, write::DeflateEncoder};
use hics_fm_backend_archive::ArchiveBackend;
use hics_fm_backend_local::LocalBackend;
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_ops::{
    Event, EventKind, Journal, Limits, OpId, OperationEngine, OperationError, State,
};
use hics_fm_vfs::{
    ArchiveSourceIdentity, BackendRegistry, CopyFileOptions, CopyMethod, CopySafety, DirStream,
    Follow, ListOptions, OpContext, StatSync, StatxLike, StreamCrcPolicy, StreamCursor,
    StreamDestination, StreamEvidence, StreamRead, StreamSource, StreamSourceRequest, VfsBackend,
    VfsError,
};
use std::{
    error::Error,
    ffi::OsString,
    fs::{self, File, OpenOptions},
    future::Future,
    io::{Read, Write},
    os::unix::{ffi::OsStrExt, fs::MetadataExt},
    path::{Path, PathBuf},
    pin::Pin,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::sync::watch;

type Test = Result<(), Box<dyn Error>>;
type Canary = (PathBuf, Vec<u8>);
type ReadRecord = (u64, u32, usize);
type ReadLog = Arc<Mutex<Vec<ReadRecord>>>;
type EvidenceProbe = Arc<Mutex<Option<StreamEvidence>>>;

const MIB: u64 = 1024 * 1024;
const READ_LIMIT: u32 = 1024 * 1024;
const MEMBER: &str = "member.bin";
const CANARY: &[u8] = b"LOCAL CANARY, never archive payload\n";
const LARGE_LEN: u64 = 64 * MIB + 4099;
const CORRUPT_LEN: u64 = 2 * MIB + 123;
const CANCEL_LEN: u64 = 4 * MIB + 37;
const READ_CHAR_CEILING: u64 = 256 * MIB;
static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn cx() -> OpContext {
    OpContext::new(DirGeneration(1))
}

// ---------------------------------------------------------------------------
// Independent payload and CRC-32 oracle
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
enum Pattern {
    Periodic,
    Mixed,
}

fn payload_table() -> [u8; 251] {
    let mut table = [0u8; 251];
    for (index, slot) in table.iter_mut().enumerate() {
        *slot = u8::try_from(index).unwrap_or(0).wrapping_mul(37).wrapping_add(11);
    }
    table
}

fn mixed_byte(index: u64) -> u8 {
    let value = index.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    u8::try_from(value >> 56).unwrap_or(0)
}

fn fill_payload(pattern: Pattern, offset: u64, out: &mut [u8]) {
    match pattern {
        Pattern::Periodic => {
            let table = payload_table();
            let period = u64::try_from(table.len()).unwrap_or(1);
            let phase = usize::try_from(offset % period).unwrap_or(0);
            for chunk in out.chunks_mut(table.len()) {
                let first = chunk.len().min(table.len() - phase);
                let (tail, head) = chunk.split_at_mut(first);
                tail.copy_from_slice(&table[phase..phase + first]);
                head.copy_from_slice(&table[..head.len()]);
            }
        },
        Pattern::Mixed => {
            let mut at = offset;
            for byte in out {
                *byte = mixed_byte(at);
                at = at.wrapping_add(1);
            }
        },
    }
}

struct Crc32Oracle {
    state: u32,
}
impl Crc32Oracle {
    fn new() -> Self {
        Self { state: 0xffff_ffff }
    }
    fn update(&mut self, input: &[u8]) {
        // Precompute the eight polynomial steps for each possible low byte.
        static TABLE: std::sync::LazyLock<[u32; 256]> = std::sync::LazyLock::new(|| {
            let mut table = [0; 256];
            for index in 0..=u8::MAX {
                let mut value = u32::from(index);
                for _ in 0..8 {
                    let mask = (value & 1).wrapping_neg();
                    value = (value >> 1) ^ (0xedb8_8320 & mask);
                }
                table[usize::from(index)] = value;
            }
            table
        });
        let table = &*TABLE;
        for &byte in input {
            let index = self.state.to_le_bytes()[0] ^ byte;
            self.state = (self.state >> 8) ^ table[usize::from(index)];
        }
    }
    fn finish(self) -> u32 {
        !self.state
    }
}

#[test]
fn fixture_oracles_match_scalar_bytes_and_incremental_crc() {
    let table = payload_table();
    let mut bytes = [0; 1025];
    fill_payload(Pattern::Periodic, 250, &mut bytes);
    let mut scalar = u32::MAX;
    for (i, &byte) in bytes.iter().enumerate() {
        assert_eq!(byte, table[(250 + i) % table.len()], "periodic payload byte {i}");
        scalar ^= u32::from(byte);
        for _ in 0..8 {
            scalar = (scalar >> 1) ^ (0xedb8_8320 & (scalar & 1).wrapping_neg());
        }
    }
    let mut crc = Crc32Oracle::new();
    for chunk in bytes.chunks(37) {
        crc.update(chunk);
    }
    assert_eq!(crc.finish(), !scalar, "split updates must match the bitwise oracle");
    let mut known = Crc32Oracle::new();
    known.update(b"123456789");
    assert_eq!(known.finish(), 0xcbf4_3926, "ZIP CRC-32 check vector");
}

fn ensure_payload(actual: &[u8], expected: &[u8], start: u64, label: &str) -> Test {
    if actual == expected {
        return Ok(());
    }
    let mut at = start;
    for (actual_byte, expected_byte) in actual.iter().zip(expected) {
        if actual_byte != expected_byte {
            return Err(format!(
                "{label}: byte at offset {at} is {:#04x}, expected {:#04x}",
                *actual_byte, *expected_byte
            )
            .into());
        }
        at = at.wrapping_add(1);
    }
    Err(format!(
        "{label}: compared lengths differ: actual={}, expected={}",
        actual.len(),
        expected.len()
    )
    .into())
}

// ---------------------------------------------------------------------------
// Raw fixture builders
// ---------------------------------------------------------------------------

fn tar_header(name: &str, size: u64) -> Result<[u8; 512], Box<dyn Error>> {
    let mut header = [0u8; 512];
    if name.len() >= 100 {
        return Err(format!("fixture TAR name does not fit: {name:?}").into());
    }
    header[..name.len()].copy_from_slice(name.as_bytes());
    let write_octal = |field: &mut [u8], value: u64| -> Test {
        let digits = field.len() - 1;
        let mut remaining = value;
        for slot in field[..digits].iter_mut().rev() {
            *slot = b'0' + u8::try_from(remaining % 8).unwrap_or(0);
            remaining /= 8;
        }
        field[digits] = 0;
        if remaining != 0 {
            return Err(format!("TAR numeric field does not fit value {value}").into());
        }
        Ok(())
    };
    write_octal(&mut header[100..108], 0o644)?;
    write_octal(&mut header[108..116], 0)?;
    write_octal(&mut header[116..124], 0)?;
    write_octal(&mut header[124..136], size)?;
    write_octal(&mut header[136..148], 0)?;
    header[148..156].fill(b' ');
    header[156] = b'0';
    header[257..263].copy_from_slice(b"ustar\0");
    header[263..265].copy_from_slice(b"00");
    let sum: u32 = header.iter().map(|byte| u32::from(*byte)).sum();
    let checksum = format!("{sum:06o}\0 ");
    if checksum.len() != 8 {
        return Err(format!("unexpected TAR checksum width: {checksum:?}").into());
    }
    header[148..156].copy_from_slice(checksum.as_bytes());
    Ok(header)
}

fn write_tar_fixture(
    path: &Path,
    name: &str,
    length: u64,
    pattern: Pattern,
) -> Result<(), Box<dyn Error>> {
    let mut file = File::create(path)?;
    file.write_all(&tar_header(name, length)?)?;
    let mut block = vec![0u8; 256 * 1024];
    let block_len = u64::try_from(block.len())?;
    let mut at = 0u64;
    while at < length {
        let count = usize::try_from((length - at).min(block_len))?;
        fill_payload(pattern, at, &mut block[..count]);
        file.write_all(&block[..count])?;
        at += u64::try_from(count)?;
    }
    let padding = (512 - (length % 512)) % 512;
    file.write_all(&vec![0u8; usize::try_from(padding)?])?;
    file.write_all(&[0u8; 1024])?;
    Ok(())
}

#[derive(Clone, Copy)]
enum ZipFault {
    None,
    BadCrc,
    CorruptTail,
    Truncated,
    WrongSize,
}

struct ZipOracle {
    bytes: Vec<u8>,
    crc: u32,
}

fn push_u16(bytes: &mut Vec<u8>, value: u16) {
    bytes.extend_from_slice(&value.to_le_bytes());
}

fn push_u32(bytes: &mut Vec<u8>, value: u32) {
    bytes.extend_from_slice(&value.to_le_bytes());
}

fn build_deflated_zip(
    pattern: Pattern,
    name: &str,
    length: u64,
    fault: ZipFault,
) -> Result<ZipOracle, Box<dyn Error>> {
    let mut encoder = DeflateEncoder::new(Vec::new(), Compression::fast());
    let mut block = vec![0u8; 256 * 1024];
    let block_len = u64::try_from(block.len())?;
    let mut crc = Crc32Oracle::new();
    let mut at = 0u64;
    while at < length {
        let count = usize::try_from((length - at).min(block_len))?;
        fill_payload(pattern, at, &mut block[..count]);
        encoder.write_all(&block[..count])?;
        crc.update(&block[..count]);
        at += u64::try_from(count)?;
    }
    let mut compressed = encoder.finish()?;
    let actual_crc = crc.finish();
    let mut stored_crc = actual_crc;
    let mut stored_size = length;
    let mut stored_compressed = compressed.len();
    match fault {
        ZipFault::None => {},
        ZipFault::BadCrc => stored_crc ^= 1,
        ZipFault::CorruptTail => {
            let Some(last) = compressed.len().checked_sub(1) else {
                return Err("cannot corrupt an empty deflate stream".into());
            };
            let at = compressed.len().saturating_sub(8).min(last);
            compressed[at] ^= 0xff;
        },
        ZipFault::Truncated => {
            if compressed.len() < 2 {
                return Err("cannot truncate an empty deflate stream".into());
            }
            compressed.truncate(compressed.len() / 2);
            stored_compressed = compressed.len();
        },
        ZipFault::WrongSize => {
            stored_size = length.checked_add(1).ok_or("fixture size overflow")?;
        },
    }
    let name = name.as_bytes();
    let name_len = u16::try_from(name.len())?;
    let compressed_len = u32::try_from(stored_compressed)?;
    let uncompressed_len = u32::try_from(stored_size)?;
    let mut zip = Vec::new();
    zip.extend_from_slice(b"PK\x03\x04");
    push_u16(&mut zip, 20);
    push_u16(&mut zip, 0);
    push_u16(&mut zip, 8);
    push_u16(&mut zip, 0);
    push_u16(&mut zip, 0x21);
    push_u32(&mut zip, actual_crc);
    push_u32(&mut zip, compressed_len);
    push_u32(&mut zip, uncompressed_len);
    push_u16(&mut zip, name_len);
    push_u16(&mut zip, 0);
    zip.extend_from_slice(name);
    zip.extend_from_slice(&compressed);
    let central_offset = u32::try_from(zip.len())?;
    let mut central = Vec::new();
    central.extend_from_slice(b"PK\x01\x02");
    push_u16(&mut central, 20);
    push_u16(&mut central, 20);
    push_u16(&mut central, 0);
    push_u16(&mut central, 8);
    push_u16(&mut central, 0);
    push_u16(&mut central, 0x21);
    push_u32(&mut central, stored_crc);
    push_u32(&mut central, compressed_len);
    push_u32(&mut central, uncompressed_len);
    push_u16(&mut central, name_len);
    push_u16(&mut central, 0);
    push_u16(&mut central, 0);
    push_u16(&mut central, 0);
    push_u16(&mut central, 0);
    push_u32(&mut central, 0);
    push_u32(&mut central, 0);
    central.extend_from_slice(name);
    let central_size = u32::try_from(central.len())?;
    zip.extend_from_slice(&central);
    zip.extend_from_slice(b"PK\x05\x06");
    push_u16(&mut zip, 0);
    push_u16(&mut zip, 0);
    push_u16(&mut zip, 1);
    push_u16(&mut zip, 1);
    push_u32(&mut zip, central_size);
    push_u32(&mut zip, central_offset);
    push_u16(&mut zip, 0);
    Ok(ZipOracle { bytes: zip, crc: actual_crc })
}

// ---------------------------------------------------------------------------
// URI, filesystem and journal helpers
// ---------------------------------------------------------------------------

fn encode_uri(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut encoded = String::new();
    for &byte in bytes {
        if byte.is_ascii_alphanumeric() || b"/-._~".contains(&byte) {
            encoded.push(char::from(byte));
        } else {
            encoded.push('%');
            encoded.push(char::from(HEX[usize::from(byte >> 4)]));
            encoded.push(char::from(HEX[usize::from(byte & 0x0f)]));
        }
    }
    encoded
}

fn file_uri(path: &Path) -> Result<Uri, Box<dyn Error>> {
    Ok(Uri::from_absolute_bytes(path.as_os_str().as_bytes())?)
}

fn member_uri(archive: &Path, member: &str) -> Result<Uri, Box<dyn Error>> {
    let encoded = encode_uri(archive.as_os_str().as_bytes());
    Ok(Uri::parse(&format!("archive://{encoded}!/{}", encode_uri(member.as_bytes())))?)
}

fn assert_file_matches_payload(path: &Path, pattern: Pattern, length: u64, label: &str) -> Test {
    let mut file = File::open(path)?;
    let mut actual = vec![0u8; 1024 * 1024];
    let mut expected = vec![0u8; 1024 * 1024];
    let mut at = 0u64;
    loop {
        let count = file.read(&mut actual)?;
        if count == 0 {
            break;
        }
        let count_u64 = u64::try_from(count)?;
        let remaining = length.checked_sub(at).ok_or("copied file exceeds expected length")?;
        if count_u64 > remaining {
            return Err(format!(
                "{label}: copied file has extra data at offset {at}, expected only {length} bytes"
            )
            .into());
        }
        fill_payload(pattern, at, &mut expected[..count]);
        ensure_payload(&actual[..count], &expected[..count], at, label)?;
        at += count_u64;
    }
    assert_eq!(at, length, "{label}: copied file length");
    Ok(())
}

fn assert_absent(path: &Path, label: &str) -> Test {
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("{label}: cannot prove absence at {path:?}: {error}").into()),
        Ok(metadata) => {
            Err(format!("{label}: unexpected entry at {path:?} with metadata {metadata:?}").into())
        },
    }
}

fn write_local_canaries(
    root: &Path,
    container_name: &str,
    member: &str,
) -> Result<Vec<Canary>, Box<dyn Error>> {
    let direct = root.join(member);
    fs::write(&direct, CANARY)?;
    let literal_root = root.join(format!("{container_name}!"));
    fs::create_dir(&literal_root)?;
    let literal = literal_root.join(member);
    fs::write(&literal, CANARY)?;
    Ok(vec![(direct, CANARY.to_vec()), (literal, CANARY.to_vec())])
}

fn assert_canaries(canaries: &[Canary], label: &str) -> Test {
    for (path, expected) in canaries {
        assert_eq!(
            fs::read(path)?.as_slice(),
            expected.as_slice(),
            "{label}: local canary changed at {path:?}"
        );
    }
    Ok(())
}

fn assert_no_unexpected_entries(root: &Path, allowed: &[&str], label: &str) -> Test {
    let mut actual = Vec::new();
    for entry in fs::read_dir(root)? {
        actual.push(entry?.file_name());
    }
    let mut expected: Vec<OsString> = allowed.iter().map(|name| OsString::from(*name)).collect();
    actual.sort();
    expected.sort();
    assert_eq!(actual, expected, "{label}: unexpected temporary or fallback entries in {root:?}");
    Ok(())
}

fn begin_and_commit(journal: &Journal, op: OpId) -> Result<(&Event, &Event), Box<dyn Error>> {
    let mut begin = None;
    let mut commit = None;
    for event in journal.events() {
        if event.op != op {
            continue;
        }
        if matches!(&event.kind, EventKind::Begin { .. }) {
            begin = Some(event);
        }
        if matches!(&event.kind, EventKind::Commit { .. }) {
            commit = Some(event);
        }
    }
    let begin = begin.ok_or("operation has no Begin record")?;
    let commit = commit.ok_or("operation has no Commit record")?;
    Ok((begin, commit))
}

fn assert_no_commit(journal: &Journal, label: &str) {
    let commit =
        journal.events().iter().find(|event| matches!(&event.kind, EventKind::Commit { .. }));
    assert!(commit.is_none(), "{label}: unexpected operation commit: {commit:?}");
}

fn commit_bytes(commit: &Event, label: &str) -> Result<u64, Box<dyn Error>> {
    match &commit.kind {
        EventKind::Commit { bytes, .. } => Ok(*bytes),
        other => Err(format!("{label}: event is not a Commit record: {other:?}").into()),
    }
}

fn assert_begin_declared(
    begin: &Event,
    uri: &Uri,
    archive: &Path,
    size: u64,
    crc: Option<u32>,
    label: &str,
) -> Result<ArchiveSourceIdentity, Box<dyn Error>> {
    assert!(
        begin.archive_source.is_none(),
        "{label}: new Begin must not set legacy archive_source: {:?}",
        begin.archive_source
    );
    assert!(
        begin.archive_verified.is_none(),
        "{label}: Begin must not carry verified EOF evidence: {:?}",
        begin.archive_verified
    );
    let declared = begin
        .archive_declared
        .as_ref()
        .ok_or_else(|| format!("{label}: Begin lacks archive_declared"))?
        .clone();
    assert_eq!(declared.member_uri, uri.as_str(), "{label}: declared member URI");
    assert_eq!(declared.member_size, size, "{label}: declared member size");
    assert_eq!(declared.member_crc32, crc, "{label}: declared member CRC32");
    let metadata = fs::metadata(archive)?;
    assert_eq!(declared.container_size, metadata.len(), "{label}: declared container size");
    assert_eq!(declared.container_inode, metadata.ino(), "{label}: declared container inode");
    assert_eq!(
        declared.container_mtime_sec,
        metadata.mtime(),
        "{label}: declared container mtime seconds"
    );
    assert_eq!(
        declared.container_mtime_nsec,
        metadata.mtime_nsec(),
        "{label}: declared container mtime nanoseconds"
    );
    assert_eq!(
        declared.container_ctime_sec,
        metadata.ctime(),
        "{label}: declared container ctime seconds"
    );
    assert_eq!(
        declared.container_ctime_nsec,
        metadata.ctime_nsec(),
        "{label}: declared container ctime nanoseconds"
    );
    assert_eq!(
        declared.container_device_major,
        libc::major(metadata.dev()),
        "{label}: declared container device major"
    );
    assert_eq!(
        declared.container_device_minor,
        libc::minor(metadata.dev()),
        "{label}: declared container device minor"
    );
    Ok(declared)
}

fn assert_commit_verified(
    commit: &Event,
    declared: &ArchiveSourceIdentity,
    crc: Option<u32>,
    label: &str,
) -> Test {
    assert!(
        commit.archive_source.is_none(),
        "{label}: new Commit must not set legacy archive_source: {:?}",
        commit.archive_source
    );
    assert!(
        commit.archive_declared.is_none(),
        "{label}: Commit must not carry archive_declared: {:?}",
        commit.archive_declared
    );
    assert_eq!(
        commit.copy_method,
        Some(CopyMethod::ArchiveStream),
        "{label}: Commit copy_method must record ArchiveStream"
    );
    let verified = commit
        .archive_verified
        .as_ref()
        .ok_or_else(|| format!("{label}: Commit lacks archive_verified"))?;
    assert!(
        verified.confirms(declared),
        "{label}: archive_verified must confirm archive_declared: {verified:?} vs {declared:?}"
    );
    assert_eq!(verified.verified_size, declared.member_size, "{label}: verified size");
    assert_eq!(verified.declared_crc32, crc, "{label}: verified declared CRC field");
    assert_eq!(verified.verified_crc32, crc, "{label}: verified computed CRC field");
    let policy =
        if crc.is_some() { StreamCrcPolicy::Declared } else { StreamCrcPolicy::NotDeclared };
    assert_eq!(verified.crc_policy, policy, "{label}: verified CRC policy");
    assert!(verified.container_revalidated, "{label}: verified container revalidation flag");
    Ok(())
}

fn read_rchar() -> Result<u64, Box<dyn Error>> {
    let contents = fs::read_to_string("/proc/self/io")?;
    let value = contents
        .lines()
        .find_map(|line| line.strip_prefix("rchar:"))
        .ok_or("rchar is missing from /proc/self/io")?;
    Ok(value.trim().parse()?)
}

async fn open_engine(
    root: &Path,
    backend: Arc<dyn VfsBackend>,
) -> Result<(OperationEngine, PathBuf), Box<dyn Error>> {
    let mut registry = BackendRegistry::default();
    registry.register("archive", "archive", 0, backend)?;
    let journal = root.join("state").join("undo.jsonl");
    let engine = OperationEngine::open_with_providers(
        journal.clone(),
        Arc::new(LocalBackend),
        Arc::new(registry),
        Some(Arc::new(LocalBackend) as Arc<dyn StreamDestination>),
        Limits::default(),
    )
    .await?;
    Ok((engine, journal))
}

// ---------------------------------------------------------------------------
// Mid-stream gating wrapper around the real archive stream reader
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum GateAt {
    Opening,
    Opened,
    BeforeFirst,
    BeforeSecond,
    BeforeLast,
    Verified,
    First,
    Last,
    AtOrAfter(u64),
    Finish,
}

struct ReadGate {
    at: GateAt,
    total: u64,
    triggered: AtomicBool,
    reached: watch::Sender<bool>,
    release: watch::Receiver<bool>,
}

struct GateControl {
    reached: watch::Receiver<bool>,
    release: watch::Sender<bool>,
}

impl ReadGate {
    fn new(at: GateAt, total: u64) -> (Arc<Self>, GateControl) {
        let (reached_tx, reached_rx) = watch::channel(false);
        let (release_tx, release_rx) = watch::channel(false);
        (
            Arc::new(Self {
                at,
                total,
                triggered: AtomicBool::new(false),
                reached: reached_tx,
                release: release_rx,
            }),
            GateControl { reached: reached_rx, release: release_tx },
        )
    }
    fn matches(&self, start: u64, end: u64) -> bool {
        match self.at {
            GateAt::First => start == 0 && end > start,
            GateAt::Last => end >= self.total && start < self.total,
            GateAt::AtOrAfter(at) => start < self.total && end > at,
            GateAt::Opening
            | GateAt::Opened
            | GateAt::BeforeFirst
            | GateAt::BeforeSecond
            | GateAt::BeforeLast
            | GateAt::Finish
            | GateAt::Verified => false,
        }
    }
    async fn wait_release(&self, cx: &OpContext) -> Result<(), VfsError> {
        let mut release = self.release.clone();
        loop {
            if *release.borrow() {
                return cx.check();
            }
            tokio::select! {
                biased;
                _ = cx.cancellation.cancelled() => return Err(VfsError::Cancelled),
                changed = release.changed() => {
                    changed.map_err(|_| VfsError::Worker(
                        "test gate release sender closed".into()
                    ))?;
                }
            }
        }
    }
    async fn stop_at(&self, at: GateAt, cx: &OpContext) -> Result<(), VfsError> {
        if at != self.at || self.triggered.swap(true, Ordering::SeqCst) {
            return Ok(());
        }
        self.reached
            .send(true)
            .map_err(|_| VfsError::Worker("test gate reached receiver closed".into()))?;
        self.wait_release(cx).await
    }
}

impl GateControl {
    async fn reached(&mut self) -> Test {
        let wait = self.reached.wait_for(|value| *value);
        let ready = tokio::time::timeout(Duration::from_secs(30), wait)
            .await
            .map_err(|_| "copy did not reach the test gate in time")?
            .map_err(|_| "test gate reached receiver closed")?;
        assert!(*ready, "test gate reached signal was false");
        Ok(())
    }
    fn release(&self) -> Test {
        self.release.send(true).map_err(|_| "test gate release has no receiver")?;
        Ok(())
    }
}

struct GatedReader {
    inner: StreamCursor,
    read_gate: Option<Arc<ReadGate>>,
    finish_gate: Option<Arc<ReadGate>>,
    delivered: u64,
    reads: ReadLog,
}

impl StreamRead for GatedReader {
    fn read_next<'a>(
        &'a mut self,
        max_length: u32,
        cx: OpContext,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<u8>, VfsError>> + Send + Sync + 'a>> {
        Box::pin(async move {
            cx.check()?;
            let start = self.delivered;
            let gate = self.read_gate.clone();
            if let Some(gate) = &gate {
                if start == 0 {
                    gate.stop_at(GateAt::BeforeFirst, &cx).await?;
                }
                if start == u64::from(READ_LIMIT) {
                    gate.stop_at(GateAt::BeforeSecond, &cx).await?;
                }
                if start < gate.total && gate.total - start <= u64::from(max_length) {
                    gate.stop_at(GateAt::BeforeLast, &cx).await?;
                }
            }
            let data = self.inner.read_next(max_length, cx.child()).await?;
            let returned = data.len();
            let end = start
                .checked_add(
                    u64::try_from(returned)
                        .map_err(|_| VfsError::Worker("test stream length overflow".into()))?,
                )
                .ok_or_else(|| VfsError::Worker("test stream offset overflow".into()))?;
            self.delivered = end;
            {
                let mut log = self
                    .reads
                    .lock()
                    .map_err(|_| VfsError::Worker("test read log poisoned".into()))?;
                log.push((start, max_length, returned));
            }
            if let Some(gate) = gate {
                if gate.matches(start, end) {
                    gate.stop_at(gate.at, &cx).await?;
                }
            }
            Ok(data)
        })
    }
    fn finish<'a>(
        &'a mut self,
        cx: OpContext,
    ) -> Pin<
        Box<
            dyn Future<Output = Result<hics_fm_vfs::VerifiedSourceIdentity, VfsError>>
                + Send
                + Sync
                + 'a,
        >,
    > {
        Box::pin(async move {
            cx.check()?;
            if let Some(gate) = self.finish_gate.clone() {
                gate.stop_at(GateAt::Finish, &cx).await?;
            }
            let verified = self.inner.finish(cx.child()).await?;
            if let Some(gate) = &self.finish_gate {
                gate.stop_at(GateAt::Verified, &cx).await?;
            }
            Ok(verified)
        })
    }
}

#[derive(Clone)]
struct InterceptArchive {
    inner: ArchiveBackend,
    read_gate: Option<Arc<ReadGate>>,
    finish_gate: Option<Arc<ReadGate>>,
    reads: ReadLog,
    evidence_probe: EvidenceProbe,
}

type PlainArchive = (InterceptArchive, ReadLog, EvidenceProbe);

impl InterceptArchive {
    fn plain() -> PlainArchive {
        let reads = Arc::new(Mutex::new(Vec::new()));
        let probe = Arc::new(Mutex::new(None));
        (
            Self {
                inner: ArchiveBackend::default(),
                read_gate: None,
                finish_gate: None,
                reads: Arc::clone(&reads),
                evidence_probe: Arc::clone(&probe),
            },
            reads,
            probe,
        )
    }
}

impl VfsBackend for InterceptArchive {
    fn open_stream_source(&self, uri: &Uri, cx: OpContext) -> StreamSourceRequest {
        let inner = self.inner.clone();
        let uri = uri.clone();
        let read_gate = self.read_gate.clone();
        let finish_gate = self.finish_gate.clone();
        let reads = Arc::clone(&self.reads);
        let probe = Arc::clone(&self.evidence_probe);
        Box::pin(async move {
            if let Some(gate) = &read_gate {
                gate.stop_at(GateAt::Opening, &cx).await?;
            }
            let source = inner.open_stream_source(&uri, cx.child()).await?;
            if let Some(gate) = &read_gate {
                gate.stop_at(GateAt::Opened, &cx).await?;
            }
            let StreamSource { reader, identity, logical_bytes, evidence } = source;
            {
                let mut slot = probe
                    .lock()
                    .map_err(|_| VfsError::Worker("test evidence probe poisoned".into()))?;
                *slot = Some(evidence.clone());
            }
            Ok(StreamSource {
                reader: StreamCursor::new(GatedReader {
                    inner: reader,
                    read_gate,
                    finish_gate,
                    delivered: 0,
                    reads,
                }),
                identity,
                logical_bytes,
                evidence,
            })
        })
    }
    fn stat(
        &self,
        uri: &Uri,
        follow: Follow,
        sync: StatSync,
        cx: OpContext,
    ) -> Pin<Box<dyn Future<Output = Result<StatxLike, VfsError>> + Send + Sync>> {
        self.inner.stat(uri, follow, sync, cx)
    }
    fn list(&self, uri: &Uri, options: ListOptions, cx: OpContext) -> Result<DirStream, VfsError> {
        self.inner.list(uri, options, cx)
    }
}

fn probe_evidence(probe: &EvidenceProbe, label: &str) -> Result<StreamEvidence, Box<dyn Error>> {
    let captured = probe.lock().map_err(|_| "test evidence probe poisoned")?.clone();
    Ok(captured.ok_or_else(|| format!("{label}: stream source was never opened"))?)
}

fn assert_evidence_empty(probe: &EvidenceProbe, label: &str) -> Test {
    let evidence = probe_evidence(probe, label)?;
    assert!(
        evidence.verified().is_none(),
        "{label}: failed copy published verified evidence: {:?}",
        evidence.verified()
    );
    Ok(())
}

fn assert_linear_reads(reads: &[ReadRecord], total: u64, label: &str) -> Test {
    let mut at = 0u64;
    for (offset, requested, returned) in reads {
        assert!(*requested <= READ_LIMIT, "{label}: read request {requested} exceeds one MiB");
        let returned = u64::try_from(*returned)?;
        assert!(
            returned <= u64::from(*requested),
            "{label}: read returned {returned} bytes for a {requested}-byte request"
        );
        if *offset == total {
            assert_eq!(returned, 0, "{label}: stream returned data past its declared end");
            continue;
        }
        assert_eq!(*offset, at, "{label}: stream read did not continue sequentially at byte {at}");
        if returned == 0 {
            return Err(format!(
                "{label}: stream ended early at byte {at} of {total} without an EOF probe"
            )
            .into());
        }
        at = at.checked_add(returned).ok_or("stream copy offset overflow in test")?;
        assert!(at <= total, "{label}: stream read covered past the member at byte {at}");
    }
    assert_eq!(at, total, "{label}: stream read sequence did not cover the member");
    Ok(())
}

// ---------------------------------------------------------------------------
// Engine and journal coverage
// ---------------------------------------------------------------------------

#[tokio::test]
async fn stored_tar_above_snapshot_limit_copies_with_declared_and_verified_journal() -> Test {
    let _serial = SERIAL.lock().await;
    let root = tempfile::tempdir()?;
    let archive = root.path().join("source.tar");
    write_tar_fixture(&archive, MEMBER, LARGE_LEN, Pattern::Periodic)?;
    let uri = member_uri(&archive, MEMBER)?;
    let canaries = write_local_canaries(root.path(), "source.tar", MEMBER)?;
    let (backend, reads, probe) = InterceptArchive::plain();
    let (engine, journal_path) = open_engine(root.path(), Arc::new(backend)).await?;
    let target_path = root.path().join("copied.bin");
    let target = file_uri(&target_path)?;
    let before = read_rchar()?;
    let receipt = engine
        .copy_archive_to_local(uri.clone(), target, CopyFileOptions::private_data(), cx())
        .await?;
    let after = read_rchar()?;
    let read_bytes = after.saturating_sub(before);
    assert!(
        read_bytes <= READ_CHAR_CEILING,
        "stream copy read {read_bytes} bytes for a {LARGE_LEN}-byte member; possible repeated re-decoding"
    );
    let op = receipt.op;
    let copied = receipt.copied.ok_or("archive copy receipt lacks copy data")?;
    assert_eq!(copied.method, CopyMethod::ArchiveStream, "TAR receipt copy method");
    assert_eq!(copied.safety, CopySafety::Staged, "TAR receipt must be staged, never direct");
    assert_eq!(copied.logical_bytes, LARGE_LEN, "TAR receipt logical length");
    assert_file_matches_payload(&target_path, Pattern::Periodic, LARGE_LEN, "TAR copy")?;
    assert_canaries(&canaries, "TAR copy")?;
    {
        let log = reads.lock().map_err(|_| "test read log poisoned")?;
        assert_linear_reads(&log, LARGE_LEN, "TAR copy")?;
    }
    assert_no_unexpected_entries(
        root.path(),
        &["source.tar", "source.tar!", MEMBER, "copied.bin", "state"],
        "TAR copy",
    )?;
    drop(engine);
    let journal = Journal::open_existing(&journal_path, Limits::default())?;
    assert_eq!(journal.state(op), Some(State::Committed), "TAR reopened journal state");
    let (begin, commit) = begin_and_commit(&journal, op)?;
    let declared = assert_begin_declared(begin, &uri, &archive, LARGE_LEN, None, "TAR journal")?;
    assert_commit_verified(commit, &declared, None, "TAR journal")?;
    assert_eq!(commit_bytes(commit, "TAR journal")?, LARGE_LEN, "TAR Commit byte count");
    let text = fs::read_to_string(&journal_path)?;
    assert!(
        !text.contains("\"archive_source\""),
        "new archive records must not write the legacy archive_source field: {text}"
    );
    assert!(
        text.contains("\"archive_declared\""),
        "new Begin must persist archive_declared: {text}"
    );
    assert!(
        text.contains("\"archive_verified\""),
        "new Commit must persist archive_verified: {text}"
    );
    let evidence = probe_evidence(&probe, "TAR copy")?;
    let verified = evidence.verified().ok_or("TAR copy published no verified evidence")?;
    let committed = commit.archive_verified.as_ref().ok_or("TAR Commit lacks archive_verified")?;
    assert_eq!(&verified, committed, "stream evidence and journal archive_verified must match");
    assert!(verified.confirms(&declared), "TAR end-to-end evidence must confirm the declaration");
    Ok(())
}

#[tokio::test]
async fn deflated_zip_above_snapshot_limit_copies_with_declared_crc_and_verified_journal() -> Test {
    let _serial = SERIAL.lock().await;
    let root = tempfile::tempdir()?;
    let archive = root.path().join("source.zip");
    let ZipOracle { bytes, crc } =
        build_deflated_zip(Pattern::Periodic, MEMBER, LARGE_LEN, ZipFault::None)?;
    fs::write(&archive, bytes)?;
    let uri = member_uri(&archive, MEMBER)?;
    let canaries = write_local_canaries(root.path(), "source.zip", MEMBER)?;
    let (backend, reads, probe) = InterceptArchive::plain();
    let (engine, journal_path) = open_engine(root.path(), Arc::new(backend)).await?;
    let target_path = root.path().join("copied.bin");
    let target = file_uri(&target_path)?;
    let before = read_rchar()?;
    let receipt = engine
        .copy_archive_to_local(uri.clone(), target, CopyFileOptions::private_data(), cx())
        .await?;
    let after = read_rchar()?;
    let read_bytes = after.saturating_sub(before);
    assert!(
        read_bytes <= READ_CHAR_CEILING,
        "ZIP stream copy read {read_bytes} bytes for a {LARGE_LEN}-byte member; possible repeated re-decoding"
    );
    let op = receipt.op;
    let copied = receipt.copied.ok_or("archive copy receipt lacks copy data")?;
    assert_eq!(copied.method, CopyMethod::ArchiveStream, "ZIP receipt copy method");
    assert_eq!(copied.safety, CopySafety::Staged, "ZIP receipt must be staged, never direct");
    assert_eq!(copied.logical_bytes, LARGE_LEN, "ZIP receipt logical length");
    assert_file_matches_payload(&target_path, Pattern::Periodic, LARGE_LEN, "ZIP copy")?;
    assert_canaries(&canaries, "ZIP copy")?;
    {
        let log = reads.lock().map_err(|_| "test read log poisoned")?;
        assert_linear_reads(&log, LARGE_LEN, "ZIP copy")?;
    }
    assert_no_unexpected_entries(
        root.path(),
        &["source.zip", "source.zip!", MEMBER, "copied.bin", "state"],
        "ZIP copy",
    )?;
    drop(engine);
    let journal = Journal::open_existing(&journal_path, Limits::default())?;
    assert_eq!(journal.state(op), Some(State::Committed), "ZIP reopened journal state");
    let (begin, commit) = begin_and_commit(&journal, op)?;
    let declared =
        assert_begin_declared(begin, &uri, &archive, LARGE_LEN, Some(crc), "ZIP journal")?;
    assert_commit_verified(commit, &declared, Some(crc), "ZIP journal")?;
    assert_eq!(commit_bytes(commit, "ZIP journal")?, LARGE_LEN, "ZIP Commit byte count");
    let text = fs::read_to_string(&journal_path)?;
    assert!(
        !text.contains("\"archive_source\""),
        "new archive records must not write the legacy archive_source field: {text}"
    );
    assert!(
        text.contains("\"archive_verified\""),
        "new Commit must persist archive_verified: {text}"
    );
    let evidence = probe_evidence(&probe, "ZIP copy")?;
    let verified = evidence.verified().ok_or("ZIP copy published no verified evidence")?;
    assert_eq!(verified.verified_crc32, Some(crc), "ZIP verified CRC must equal the oracle CRC");
    let committed = commit.archive_verified.as_ref().ok_or("ZIP Commit lacks archive_verified")?;
    assert_eq!(&verified, committed, "stream evidence and journal archive_verified must match");
    Ok(())
}

#[tokio::test]
async fn corrupt_or_truncated_members_leave_no_target_temp_canary_or_commit() -> Test {
    let _serial = SERIAL.lock().await;
    for (label, fault) in [
        ("corrupt last deflate block", ZipFault::CorruptTail),
        ("declared CRC mismatch", ZipFault::BadCrc),
        ("truncated compressed stream", ZipFault::Truncated),
        ("wrong uncompressed size", ZipFault::WrongSize),
    ] {
        let root = tempfile::tempdir()?;
        let archive = root.path().join("source.zip");
        let ZipOracle { bytes, .. } =
            build_deflated_zip(Pattern::Periodic, MEMBER, CORRUPT_LEN, fault)?;
        fs::write(&archive, bytes)?;
        let uri = member_uri(&archive, MEMBER)?;
        let canaries = write_local_canaries(root.path(), "source.zip", MEMBER)?;
        let (backend, _reads, probe) = InterceptArchive::plain();
        let (engine, journal_path) = open_engine(root.path(), Arc::new(backend)).await?;
        let target_path = root.path().join("target.bin");
        let target = file_uri(&target_path)?;
        let result = engine
            .copy_archive_to_local(uri.clone(), target, CopyFileOptions::private_data(), cx())
            .await;
        assert!(result.is_err(), "{label}: corrupt member was accepted: {result:?}");
        assert_absent(&target_path, label)?;
        assert_canaries(&canaries, label)?;
        assert_evidence_empty(&probe, label)?;
        assert_no_unexpected_entries(
            root.path(),
            &["source.zip", "source.zip!", MEMBER, "state"],
            label,
        )?;
        drop(engine);
        let journal = Journal::open_existing(&journal_path, Limits::default())?;
        let begins: Vec<_> = journal
            .events()
            .iter()
            .filter(|event| matches!(&event.kind, EventKind::Begin { .. }))
            .collect();
        assert_eq!(
            begins.len(),
            1,
            "{label}: failed archive copy must persist exactly one Begin: {:?}",
            journal.events()
        );
        let begin = begins[0];
        assert!(
            begin.archive_source.is_none(),
            "{label}: failed Begin must not write legacy archive_source"
        );
        let declared = begin
            .archive_declared
            .as_ref()
            .ok_or_else(|| format!("{label}: failed Begin lacks archive_declared"))?;
        assert_eq!(declared.member_uri, uri.as_str(), "{label}: failed Begin member URI");
        assert_no_commit(&journal, label);
    }
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn container_stamp_change_and_path_replacement_leave_no_target_or_commit() -> Test {
    let _serial = SERIAL.lock().await;
    for (label, replace) in [("container stamp change", false), ("archive path replacement", true)]
    {
        let root = tempfile::tempdir()?;
        let archive = root.path().join("source.tar");
        write_tar_fixture(&archive, MEMBER, CANCEL_LEN, Pattern::Periodic)?;
        let uri = member_uri(&archive, MEMBER)?;
        let canaries = write_local_canaries(root.path(), "source.tar", MEMBER)?;
        let (gate, mut control) =
            ReadGate::new(GateAt::AtOrAfter(u64::from(READ_LIMIT)), CANCEL_LEN);
        let reads = Arc::new(Mutex::new(Vec::new()));
        let probe = Arc::new(Mutex::new(None));
        let backend = InterceptArchive {
            inner: ArchiveBackend::default(),
            read_gate: Some(gate),
            finish_gate: None,
            reads,
            evidence_probe: Arc::clone(&probe),
        };
        let (engine, journal_path) = open_engine(root.path(), Arc::new(backend)).await?;
        let target_path = root.path().join("target.bin");
        let target = file_uri(&target_path)?;
        let copy_engine = engine.clone();
        let source_uri = uri.clone();
        let copy = tokio::spawn(async move {
            copy_engine
                .copy_archive_to_local(source_uri, target, CopyFileOptions::private_data(), cx())
                .await
        });
        control.reached().await?;
        assert_absent(&target_path, label)?;
        if replace {
            let replacement = root.path().join("replacement.tar");
            write_tar_fixture(&replacement, MEMBER, CANCEL_LEN, Pattern::Mixed)?;
            let moved = root.path().join("source.tar.moved");
            fs::rename(&archive, &moved)?;
            fs::rename(&replacement, &archive)?;
        } else {
            let mut file = OpenOptions::new().append(true).open(&archive)?;
            file.write_all(b"stamp change")?;
        }
        control.release()?;
        let joined = tokio::time::timeout(Duration::from_secs(60), copy)
            .await
            .map_err(|_| "gated change test copy did not stop")?;
        let result = joined?;
        match result {
            Err(OperationError::Backend(error)) => assert!(
                !matches!(error, VfsError::Unsupported { .. }),
                "{label}: changed container returned Unsupported: {error:?}"
            ),
            Err(OperationError::Uncertain { .. }) => {},
            Err(other) => {
                return Err(
                    format!("{label}: unexpected container change failure: {other:?}").into()
                );
            },
            Ok(receipt) => {
                return Err(format!("{label}: changed container was accepted: {receipt:?}").into());
            },
        }
        assert_absent(&target_path, label)?;
        assert_canaries(&canaries, label)?;
        assert_evidence_empty(&probe, label)?;
        if replace {
            assert_no_unexpected_entries(
                root.path(),
                &["source.tar", "source.tar.moved", "source.tar!", MEMBER, "state"],
                label,
            )?;
        } else {
            assert_no_unexpected_entries(
                root.path(),
                &["source.tar", "source.tar!", MEMBER, "state"],
                label,
            )?;
        }
        drop(engine);
        let journal = Journal::open_existing(&journal_path, Limits::default())?;
        assert_no_commit(&journal, label);
    }
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn cancellation_at_first_last_compressible_and_finish_never_publishes() -> Test {
    let _serial = SERIAL.lock().await;
    for zip in [false, true] {
        for point in [
            GateAt::Opening,
            GateAt::Opened,
            GateAt::BeforeFirst,
            GateAt::First,
            GateAt::BeforeSecond,
            GateAt::AtOrAfter(MIB),
            GateAt::AtOrAfter(CANCEL_LEN / 2),
            GateAt::AtOrAfter(3 * MIB),
            GateAt::BeforeLast,
            GateAt::Last,
            GateAt::Finish,
            GateAt::Verified,
        ] {
            let label = &format!("zip={zip} {point:?}");
            let root = tempfile::tempdir()?;
            let archive_name = if zip { "source.zip" } else { "source.tar" };
            let archive = root.path().join(archive_name);
            if zip {
                let ZipOracle { bytes, .. } =
                    build_deflated_zip(Pattern::Periodic, MEMBER, CANCEL_LEN, ZipFault::None)?;
                fs::write(&archive, bytes)?;
            } else {
                write_tar_fixture(&archive, MEMBER, CANCEL_LEN, Pattern::Periodic)?;
            }
            let uri = member_uri(&archive, MEMBER)?;
            let canaries = write_local_canaries(root.path(), archive_name, MEMBER)?;
            let original = fs::read(&archive)?;
            let (gate, mut control) = ReadGate::new(point, CANCEL_LEN);
            let (read_gate, finish_gate) = if matches!(point, GateAt::Finish | GateAt::Verified) {
                (None, Some(gate))
            } else {
                (Some(gate), None)
            };
            let reads = Arc::new(Mutex::new(Vec::new()));
            let probe = Arc::new(Mutex::new(None));
            let backend = InterceptArchive {
                inner: ArchiveBackend::default(),
                read_gate,
                finish_gate,
                reads,
                evidence_probe: Arc::clone(&probe),
            };
            let (engine, journal_path) = open_engine(root.path(), Arc::new(backend)).await?;
            let target_path = root.path().join("target.bin");
            let target = file_uri(&target_path)?;
            let copy_engine = engine.clone();
            let source_uri = uri.clone();
            let context = cx();
            let cancellation = context.cancellation.clone();
            let copy = tokio::spawn(async move {
                copy_engine
                    .copy_archive_to_local(
                        source_uri,
                        target,
                        CopyFileOptions::private_data(),
                        context,
                    )
                    .await
            });
            control.reached().await?;
            assert_absent(&target_path, label)?;
            cancellation.cancel();
            let joined = tokio::time::timeout(Duration::from_secs(60), copy)
                .await
                .map_err(|_| "cancelled copy did not stop")?;
            let result = joined?;
            match result {
                Err(OperationError::Backend(VfsError::Cancelled)) => {},
                other => {
                    return Err(format!(
                        "{label}: cancellation did not end as vfs.cancelled: {other:?}"
                    )
                    .into());
                },
            }
            assert_absent(&target_path, label)?;
            assert_canaries(&canaries, label)?;
            assert!(fs::read(&archive)? == original, "{label}: source archive changed");
            match point {
                GateAt::Opening | GateAt::Opened => assert!(
                    probe.lock().map_err(|_| "probe lock")?.is_none(),
                    "{label}: premature stream"
                ),
                GateAt::Verified => assert!(
                    probe_evidence(&probe, label)?.verified().is_some(),
                    "{label}: verification did not finish"
                ),
                _ => assert_evidence_empty(&probe, label)?,
            }
            let literal = format!("{archive_name}!");
            assert_no_unexpected_entries(
                root.path(),
                &[archive_name, literal.as_str(), MEMBER, "state"],
                label,
            )?;
            drop(engine);
            let journal = Journal::open_existing(&journal_path, Limits::default())?;
            assert_no_commit(&journal, label);
            let events = journal.events();
            if matches!(point, GateAt::Opening | GateAt::Opened) {
                assert!(events.is_empty(), "{label}: journal started before opening");
            } else {
                assert_eq!(events.len(), 2, "{label}: expected begin and abort, got {events:?}");
                assert!(
                    matches!(events[0].kind, EventKind::Begin { .. })
                        && matches!(events[1].kind, EventKind::Abort { .. }),
                    "{label}: bad journal state {events:?}"
                );
                assert_eq!(events[0].op, events[1].op, "{label}: wrong abort identity");
            }
        }
    }
    Ok(())
}

#[tokio::test]
async fn archive_sources_copy_only_to_local_targets_with_typed_unsupported() -> Test {
    let _serial = SERIAL.lock().await;
    let root = tempfile::tempdir()?;
    let archive = root.path().join("source.tar");
    write_tar_fixture(&archive, MEMBER, CORRUPT_LEN, Pattern::Periodic)?;
    let archive_source = member_uri(&archive, MEMBER)?;
    let local_path = root.path().join("local.txt");
    fs::write(&local_path, b"local source")?;
    let local_source = file_uri(&local_path)?;
    let target_container = root.path().join("target.zip");
    let archive_target = member_uri(&target_container, MEMBER)?;
    let (backend, _reads, _probe) = InterceptArchive::plain();
    let (engine, journal_path) = open_engine(root.path(), Arc::new(backend)).await?;
    for (label, source) in
        [("local to archive", local_source), ("archive to archive", archive_source)]
    {
        let result = engine
            .copy_archive_to_local(
                source,
                archive_target.clone(),
                CopyFileOptions::private_data(),
                cx(),
            )
            .await;
        match result {
            Err(OperationError::Backend(VfsError::Unsupported {
                op: "copy",
                scheme: "archive",
            })) => {},
            other => {
                return Err(format!(
                    "{label}: expected a typed copy/archive Unsupported, got {other:?}"
                )
                .into());
            },
        }
    }
    assert_absent(&target_container, "archive target container")?;
    assert_no_unexpected_entries(
        root.path(),
        &["source.tar", "local.txt", "state"],
        "archive target refusal",
    )?;
    drop(engine);
    let journal = Journal::open_existing(&journal_path, Limits::default())?;
    assert!(
        journal.events().is_empty(),
        "refused archive directions must not journal events: {:?}",
        journal.events()
    );
    Ok(())
}

#[tokio::test]
async fn abandoned_verification_cannot_be_retried_with_a_fresh_token() -> Test {
    let _serial = SERIAL.lock().await;
    let root = tempfile::tempdir()?;
    let path = root.path().join("abandoned.tar");
    write_tar_fixture(&path, MEMBER, 64, Pattern::Periodic)?;
    let bytes = fs::read(&path)?;
    let (mut backend, _, probe) = InterceptArchive::plain();
    let (gate, mut control) = ReadGate::new(GateAt::Finish, 64);
    backend.finish_gate = Some(gate);
    let mut stream = backend.open_stream_source(&member_uri(&path, MEMBER)?, cx()).await?;
    assert_eq!(stream.reader.read_next(64, cx()).await?.len(), 64);
    tokio::select! {
        result=stream.reader.finish(cx())=>return Err(format!("finish bypassed barrier: {result:?}").into()),
        reached=control.reached()=>reached?,
    }
    assert!(stream.reader.finish(cx()).await.is_err(), "dropped finish was retried");
    assert!(
        stream.reader.read_next(1, cx()).await.is_err(),
        "dropped finish permitted another read"
    );
    assert_evidence_empty(&probe, "abandoned verification")?;
    assert_eq!(fs::read(&path)?, bytes);
    Ok(())
}
