//! Independent regressions for the archive streaming source contract.
//!
//! Every fixture in this file is a raw USTAR or raw ZIP container assembled here.
//! Expected payload bytes, CRC-32 values and SHA-256 digests come from the payload
//! generator and from the small independent implementations below, never from the
//! production archive decoder or index.
//!
//! The end-to-end engine/journal regressions live in `archive_stream_journal.rs`
//! so each integration test file stays within the 1500-line limit.

use flate2::{Compression, write::DeflateEncoder};
use hics_fm_backend_archive::ArchiveBackend;
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_vfs::{
    ArchiveSourceIdentity, OpContext, SourceIdentity, StreamCrcPolicy, StreamCursor,
    StreamEvidence, StreamRead, VerifiedSourceIdentity, VfsBackend, VfsError,
};
use std::{
    error::Error,
    fs::{self, File, OpenOptions},
    future::Future,
    io::Write,
    os::unix::{ffi::OsStrExt, fs::MetadataExt},
    path::Path,
    pin::Pin,
};

const MIB: u64 = 1024 * 1024;
const READ_LIMIT: u32 = 1024 * 1024;
const MEMBER: &str = "member.bin";
const DIRECT_LEN: u64 = 2 * MIB + 123;

type Test = Result<(), Box<dyn Error>>;

// ---------------------------------------------------------------------------
// Independent oracles
// ---------------------------------------------------------------------------

/// A test-only SHA-256 oracle. Checked against published FIPS vectors below.
struct Sha256 {
    state: [u32; 8],
    length: u64,
    buffer: [u8; 64],
    used: usize,
}

/// A test-only IEEE CRC-32 oracle, independent of both `crc32fast` and the decoder.
struct Crc32Oracle {
    state: u32,
}

#[derive(Clone, Copy)]
enum Pattern {
    Periodic,
    Mixed,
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

type ZipFixture = (ZipOracle, Option<[u8; 32]>);

// ---------------------------------------------------------------------------
// Direct stream reader coverage
// ---------------------------------------------------------------------------

struct DirectRead {
    sha: [u8; 32],
    requests: u64,
    peak: u32,
}

struct OversizedStream;
impl Sha256 {
    fn new() -> Self {
        Self {
            state: [
                0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
                0x5be0cd19,
            ],
            length: 0,
            buffer: [0; 64],
            used: 0,
        }
    }
    fn update(&mut self, mut input: &[u8]) {
        self.length = self.length.wrapping_add(u64::try_from(input.len()).unwrap_or(0));
        if self.used > 0 {
            let take = (64 - self.used).min(input.len());
            self.buffer[self.used..self.used + take].copy_from_slice(&input[..take]);
            self.used += take;
            input = &input[take..];
            if self.used == 64 {
                let block = self.buffer;
                self.compress(&block);
                self.used = 0;
            }
        }
        while input.len() >= 64 {
            self.compress(&input[..64]);
            input = &input[64..];
        }
        if !input.is_empty() {
            self.buffer[..input.len()].copy_from_slice(input);
            self.used = input.len();
        }
    }
    fn compress(&mut self, block: &[u8]) {
        const K: [u32; 64] = [
            0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
            0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
            0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
            0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
            0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
            0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
            0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
            0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
            0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
            0xc67178f2,
        ];
        let mut w = [0u32; 64];
        for (index, slot) in w.iter_mut().take(16).enumerate() {
            let at = index * 4;
            *slot = u32::from_be_bytes([block[at], block[at + 1], block[at + 2], block[at + 3]]);
        }
        for index in 16..64 {
            let s0 = w[index - 15].rotate_right(7)
                ^ w[index - 15].rotate_right(18)
                ^ (w[index - 15] >> 3);
            let s1 = w[index - 2].rotate_right(17)
                ^ w[index - 2].rotate_right(19)
                ^ (w[index - 2] >> 10);
            w[index] = w[index - 16].wrapping_add(s0).wrapping_add(w[index - 7]).wrapping_add(s1);
        }
        let mut va = self.state[0];
        let mut vb = self.state[1];
        let mut vc = self.state[2];
        let mut vd = self.state[3];
        let mut ve = self.state[4];
        let mut vf = self.state[5];
        let mut vg = self.state[6];
        let mut vh = self.state[7];
        for (&constant, &word) in K.iter().zip(w.iter()) {
            let s1 = ve.rotate_right(6) ^ ve.rotate_right(11) ^ ve.rotate_right(25);
            let ch = (ve & vf) ^ ((!ve) & vg);
            let temp1 =
                vh.wrapping_add(s1).wrapping_add(ch).wrapping_add(constant).wrapping_add(word);
            let s0 = va.rotate_right(2) ^ va.rotate_right(13) ^ va.rotate_right(22);
            let maj = (va & vb) ^ (va & vc) ^ (vb & vc);
            let temp2 = s0.wrapping_add(maj);
            vh = vg;
            vg = vf;
            vf = ve;
            ve = vd.wrapping_add(temp1);
            vd = vc;
            vc = vb;
            vb = va;
            va = temp1.wrapping_add(temp2);
        }
        self.state[0] = self.state[0].wrapping_add(va);
        self.state[1] = self.state[1].wrapping_add(vb);
        self.state[2] = self.state[2].wrapping_add(vc);
        self.state[3] = self.state[3].wrapping_add(vd);
        self.state[4] = self.state[4].wrapping_add(ve);
        self.state[5] = self.state[5].wrapping_add(vf);
        self.state[6] = self.state[6].wrapping_add(vg);
        self.state[7] = self.state[7].wrapping_add(vh);
    }
    fn finish(mut self) -> [u8; 32] {
        let bits = self.length.wrapping_mul(8);
        self.buffer[self.used] = 0x80;
        self.used += 1;
        if self.used > 56 {
            self.buffer[self.used..].fill(0);
            let block = self.buffer;
            self.compress(&block);
            self.used = 0;
        }
        self.buffer[self.used..56].fill(0);
        self.buffer[56..64].copy_from_slice(&bits.to_be_bytes());
        let block = self.buffer;
        self.compress(&block);
        let mut out = [0u8; 32];
        for (chunk, word) in out.as_chunks_mut::<4>().0.iter_mut().zip(self.state) {
            chunk.copy_from_slice(&word.to_be_bytes());
        }
        out
    }
}
impl Crc32Oracle {
    fn new() -> Self {
        Self { state: 0xffff_ffff }
    }
    fn update(&mut self, input: &[u8]) {
        for &byte in input {
            self.state ^= u32::from(byte);
            for _ in 0..8 {
                let mask = (self.state & 1).wrapping_neg();
                self.state = (self.state >> 1) ^ (0xedb8_8320 & mask);
            }
        }
    }
    fn finish(self) -> u32 {
        !self.state
    }
}

impl StreamRead for OversizedStream {
    fn read_next<'a>(
        &'a mut self,
        _max_length: u32,
        cx: OpContext,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<u8>, VfsError>> + Send + Sync + 'a>> {
        Box::pin(async move {
            cx.check()?;
            Ok(vec![0u8; 8])
        })
    }
    fn finish<'a>(
        &'a mut self,
        cx: OpContext,
    ) -> Pin<Box<dyn Future<Output = Result<VerifiedSourceIdentity, VfsError>> + Send + Sync + 'a>>
    {
        Box::pin(async move {
            cx.check()?;
            Err(VfsError::InvalidInput("test stream has no verified identity".into()))
        })
    }
}

fn cx() -> OpContext {
    OpContext::new(DirGeneration(1))
}

fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut text = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        text.push(char::from(DIGITS[usize::from(byte >> 4)]));
        text.push(char::from(DIGITS[usize::from(byte & 0x0f)]));
    }
    text
}

#[test]
fn independent_sha256_and_crc32_oracles_match_published_vectors() {
    let empty = Sha256::new().finish();
    assert_eq!(
        hex(&empty),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
        "SHA-256 of empty input"
    );
    let mut abc = Sha256::new();
    abc.update(b"abc");
    assert_eq!(
        hex(&abc.finish()),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        "SHA-256 of abc"
    );
    let mut crc = Crc32Oracle::new();
    crc.update(b"123456789");
    assert_eq!(crc.finish(), 0xcbf4_3926, "CRC-32 check value of 123456789");
    let mut empty_crc = Crc32Oracle::new();
    empty_crc.update(b"");
    assert_eq!(empty_crc.finish(), 0, "CRC-32 of empty input");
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
            let mut phase = usize::try_from(offset % period).unwrap_or(0);
            for byte in out {
                *byte = table[phase];
                phase += 1;
                if phase == table.len() {
                    phase = 0;
                }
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
    want_sha: bool,
) -> Result<Option<[u8; 32]>, Box<dyn Error>> {
    let mut file = File::create(path)?;
    file.write_all(&tar_header(name, length)?)?;
    let mut block = vec![0u8; 256 * 1024];
    let block_len = u64::try_from(block.len())?;
    let mut sha = Sha256::new();
    let mut at = 0u64;
    while at < length {
        let count = usize::try_from((length - at).min(block_len))?;
        fill_payload(pattern, at, &mut block[..count]);
        file.write_all(&block[..count])?;
        if want_sha {
            sha.update(&block[..count]);
        }
        at += u64::try_from(count)?;
    }
    let padding = (512 - (length % 512)) % 512;
    file.write_all(&vec![0u8; usize::try_from(padding)?])?;
    file.write_all(&[0u8; 1024])?;
    Ok(want_sha.then(|| sha.finish()))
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
    want_sha: bool,
) -> Result<ZipFixture, Box<dyn Error>> {
    let mut encoder = DeflateEncoder::new(Vec::new(), Compression::fast());
    let mut block = vec![0u8; 256 * 1024];
    let block_len = u64::try_from(block.len())?;
    let mut crc = Crc32Oracle::new();
    let mut sha = Sha256::new();
    let mut at = 0u64;
    while at < length {
        let count = usize::try_from((length - at).min(block_len))?;
        fill_payload(pattern, at, &mut block[..count]);
        encoder.write_all(&block[..count])?;
        crc.update(&block[..count]);
        if want_sha {
            sha.update(&block[..count]);
        }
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
    Ok((ZipOracle { bytes: zip, crc: actual_crc }, want_sha.then(|| sha.finish())))
}

// ---------------------------------------------------------------------------
// URI and identity helpers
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

fn member_uri(archive: &Path, member: &str) -> Result<Uri, Box<dyn Error>> {
    let encoded = encode_uri(archive.as_os_str().as_bytes());
    Ok(Uri::parse(&format!("archive://{encoded}!/{}", encode_uri(member.as_bytes())))?)
}

fn assert_container_stamp(identity: &ArchiveSourceIdentity, archive: &Path, label: &str) -> Test {
    let metadata = fs::metadata(archive)?;
    assert_eq!(identity.container_size, metadata.len(), "{label}: container size");
    assert_eq!(identity.container_inode, metadata.ino(), "{label}: container inode");
    assert_eq!(identity.container_mtime_sec, metadata.mtime(), "{label}: container mtime seconds");
    assert_eq!(
        identity.container_mtime_nsec,
        metadata.mtime_nsec(),
        "{label}: container mtime nanoseconds"
    );
    assert_eq!(identity.container_ctime_sec, metadata.ctime(), "{label}: container ctime seconds");
    assert_eq!(
        identity.container_ctime_nsec,
        metadata.ctime_nsec(),
        "{label}: container ctime nanoseconds"
    );
    assert_eq!(
        identity.container_device_major,
        libc::major(metadata.dev()),
        "{label}: container device major"
    );
    assert_eq!(
        identity.container_device_minor,
        libc::minor(metadata.dev()),
        "{label}: container device minor"
    );
    Ok(())
}

fn assert_declared(
    declared: &ArchiveSourceIdentity,
    uri: &Uri,
    archive: &Path,
    expected_size: u64,
    expected_crc: Option<u32>,
    label: &str,
) -> Test {
    assert_eq!(declared.member_uri, uri.as_str(), "{label}: declared member URI");
    assert_eq!(declared.member_size, expected_size, "{label}: declared member size");
    assert_eq!(declared.member_crc32, expected_crc, "{label}: declared member CRC32");
    assert_container_stamp(declared, archive, label)
}

fn assert_verified(
    verified: &VerifiedSourceIdentity,
    declared: &ArchiveSourceIdentity,
    archive: &Path,
    expected_crc: Option<u32>,
    label: &str,
) -> Test {
    assert!(
        verified.confirms(declared),
        "{label}: verified identity must confirm the declaration: {verified:?} vs {declared:?}"
    );
    assert_eq!(verified.member_uri, declared.member_uri, "{label}: verified member URI");
    assert_eq!(verified.verified_size, declared.member_size, "{label}: verified size");
    assert_eq!(verified.declared_crc32, expected_crc, "{label}: verified declared CRC field");
    assert_eq!(verified.verified_crc32, expected_crc, "{label}: verified computed CRC field");
    let expected_policy = if expected_crc.is_some() {
        StreamCrcPolicy::Declared
    } else {
        StreamCrcPolicy::NotDeclared
    };
    assert_eq!(verified.crc_policy, expected_policy, "{label}: verified CRC policy");
    assert_eq!(verified.container_inode, declared.container_inode, "{label}: verified inode");
    assert_eq!(verified.container_size, declared.container_size, "{label}: verified size stamp");
    assert_eq!(
        verified.container_mtime_sec, declared.container_mtime_sec,
        "{label}: verified mtime seconds"
    );
    assert_eq!(
        verified.container_mtime_nsec, declared.container_mtime_nsec,
        "{label}: verified mtime nanoseconds"
    );
    assert_eq!(
        verified.container_ctime_sec, declared.container_ctime_sec,
        "{label}: verified ctime seconds"
    );
    assert_eq!(
        verified.container_ctime_nsec, declared.container_ctime_nsec,
        "{label}: verified ctime nanoseconds"
    );
    assert_eq!(
        verified.container_device_major, declared.container_device_major,
        "{label}: verified device major"
    );
    assert_eq!(
        verified.container_device_minor, declared.container_device_minor,
        "{label}: verified device minor"
    );
    assert!(
        verified.container_revalidated,
        "{label}: verified identity must report container revalidation"
    );
    let metadata = fs::metadata(archive)?;
    assert_eq!(verified.container_inode, metadata.ino(), "{label}: verified inode vs disk");
    assert_eq!(verified.container_size, metadata.len(), "{label}: verified size vs disk");
    Ok(())
}

fn archive_identity(
    identity: &SourceIdentity,
    label: &str,
) -> Result<ArchiveSourceIdentity, Box<dyn Error>> {
    match identity {
        SourceIdentity::Archive(identity) => Ok(identity.clone()),
        other => {
            Err(format!("{label}: stream source did not carry archive identity: {other:?}").into())
        },
    }
}

async fn read_to_declared_end(
    reader: &mut StreamCursor,
    evidence: &StreamEvidence,
    pattern: Pattern,
    length: u64,
    label: &str,
) -> Result<DirectRead, Box<dyn Error>> {
    let mut sha = Sha256::new();
    let mut expected = vec![0u8; usize::try_from(READ_LIMIT)?];
    let mut at = 0u64;
    let mut requests = 0u64;
    let mut peak = 0u32;
    while at < length {
        let want = u32::try_from((length - at).min(u64::from(READ_LIMIT)))?;
        peak = peak.max(want);
        requests = requests.checked_add(1).ok_or("test read counter overflow")?;
        let chunk = reader.read_next(want, cx()).await?;
        if chunk.is_empty() {
            return Err(format!("{label}: stream ended early at {at} of {length} bytes").into());
        }
        if chunk.len() > usize::try_from(want)? {
            return Err(format!(
                "{label}: read at {at} returned {} bytes for a {want}-byte request",
                chunk.len()
            )
            .into());
        }
        fill_payload(pattern, at, &mut expected[..chunk.len()]);
        ensure_payload(&chunk, &expected[..chunk.len()], at, label)?;
        sha.update(&chunk);
        at = at.checked_add(u64::try_from(chunk.len())?).ok_or("test stream offset overflow")?;
        assert!(
            evidence.verified().is_none(),
            "{label}: evidence published after reading {at} of {length} bytes; it must stay empty until finish"
        );
    }
    Ok(DirectRead { sha: sha.finish(), requests, peak })
}

#[tokio::test]
async fn stored_tar_declares_size_without_crc_and_publishes_evidence_only_at_finish() -> Test {
    let root = tempfile::tempdir()?;
    let archive = root.path().join("source.tar");
    let expected_sha = write_tar_fixture(&archive, MEMBER, DIRECT_LEN, Pattern::Periodic, true)?
        .ok_or("TAR fixture SHA missing")?;
    let uri = member_uri(&archive, MEMBER)?;
    let backend = ArchiveBackend::default();
    let mut source = backend.open_stream_source(&uri, cx()).await?;
    let declared = archive_identity(&source.identity, "TAR open")?;
    assert_declared(&declared, &uri, &archive, DIRECT_LEN, None, "TAR declared")?;
    assert_eq!(source.logical_bytes, DIRECT_LEN, "TAR declared logical length");
    assert!(
        source.evidence.verified().is_none(),
        "TAR evidence must be empty before payload access"
    );
    let read = read_to_declared_end(
        &mut source.reader,
        &source.evidence,
        Pattern::Periodic,
        DIRECT_LEN,
        "TAR direct",
    )
    .await?;
    assert_eq!(read.sha, expected_sha, "TAR decoded SHA-256 mismatch");
    assert!(
        read.requests >= 3,
        "a {DIRECT_LEN}-byte member needs at least three bounded reads, got {}",
        read.requests
    );
    assert_eq!(read.peak, READ_LIMIT, "TAR peak requested read length");
    assert!(
        source.evidence.verified().is_none(),
        "TAR evidence must still be empty after the final chunk and before finish"
    );
    let eof = source.reader.read_next(1, cx()).await?;
    assert!(
        eof.is_empty(),
        "TAR EOF probe before finish must return no bytes, got {} bytes",
        eof.len()
    );
    assert!(
        source.evidence.verified().is_none(),
        "TAR read_next at EOF before finish must not publish evidence"
    );
    let verified = source.reader.finish(cx()).await?;
    assert_verified(&verified, &declared, &archive, None, "TAR finish")?;
    assert_eq!(
        source.evidence.verified().as_ref(),
        Some(&verified),
        "TAR evidence must equal the finish result after finish"
    );
    assert!(
        source.reader.read_next(1, cx()).await?.is_empty(),
        "verified TAR stream must report EOF without bytes"
    );
    Ok(())
}

#[tokio::test]
async fn deflated_zip_declares_crc_and_publishes_evidence_only_at_finish() -> Test {
    let root = tempfile::tempdir()?;
    let archive = root.path().join("source.zip");
    let (oracle, sha) =
        build_deflated_zip(Pattern::Periodic, MEMBER, DIRECT_LEN, ZipFault::None, true)?;
    let expected_sha = sha.ok_or("ZIP fixture SHA missing")?;
    fs::write(&archive, oracle.bytes)?;
    let uri = member_uri(&archive, MEMBER)?;
    let backend = ArchiveBackend::default();
    let mut source = backend.open_stream_source(&uri, cx()).await?;
    let declared = archive_identity(&source.identity, "ZIP open")?;
    assert_declared(&declared, &uri, &archive, DIRECT_LEN, Some(oracle.crc), "ZIP declared")?;
    assert_eq!(source.logical_bytes, DIRECT_LEN, "ZIP declared logical length");
    assert!(
        source.evidence.verified().is_none(),
        "ZIP evidence must be empty before payload access"
    );
    let read = read_to_declared_end(
        &mut source.reader,
        &source.evidence,
        Pattern::Periodic,
        DIRECT_LEN,
        "ZIP direct",
    )
    .await?;
    assert_eq!(read.sha, expected_sha, "ZIP decoded SHA-256 mismatch");
    assert!(
        read.requests >= 3,
        "a {DIRECT_LEN}-byte member needs at least three bounded reads, got {}",
        read.requests
    );
    assert_eq!(read.peak, READ_LIMIT, "ZIP peak requested read length");
    assert!(
        source.evidence.verified().is_none(),
        "ZIP evidence must still be empty after the final chunk and before finish"
    );
    let eof = source.reader.read_next(1, cx()).await?;
    assert!(
        eof.is_empty(),
        "ZIP EOF probe before finish must return no bytes, got {} bytes",
        eof.len()
    );
    assert!(
        source.evidence.verified().is_none(),
        "ZIP read_next at EOF before finish must not publish evidence"
    );
    let verified = source.reader.finish(cx()).await?;
    assert_verified(&verified, &declared, &archive, Some(oracle.crc), "ZIP finish")?;
    assert_eq!(
        source.evidence.verified().as_ref(),
        Some(&verified),
        "ZIP evidence must equal the finish result after finish"
    );
    assert!(
        source.reader.read_next(1, cx()).await?.is_empty(),
        "verified ZIP stream must report EOF without bytes"
    );
    Ok(())
}

#[tokio::test]
async fn corrupt_or_truncated_zip_fails_without_publishing_evidence() -> Test {
    let length = 512 * 1024 + 37;
    for (label, fault) in [
        ("corrupt last deflate block", ZipFault::CorruptTail),
        ("declared CRC mismatch", ZipFault::BadCrc),
        ("truncated compressed stream", ZipFault::Truncated),
        ("wrong uncompressed size", ZipFault::WrongSize),
    ] {
        let root = tempfile::tempdir()?;
        let archive = root.path().join("source.zip");
        let (oracle, _) = build_deflated_zip(Pattern::Periodic, MEMBER, length, fault, false)?;
        fs::write(&archive, oracle.bytes)?;
        let uri = member_uri(&archive, MEMBER)?;
        let source = ArchiveBackend::default().open_stream_source(&uri, cx()).await?;
        let logical = source.logical_bytes;
        let mut reader = source.reader;
        let evidence = source.evidence;
        let mut at = 0u64;
        let mut read_failed = false;
        while at < logical {
            let want = u32::try_from((logical - at).min(u64::from(READ_LIMIT)))?;
            match reader.read_next(want, cx()).await {
                Ok(chunk) => {
                    if chunk.is_empty() || chunk.len() > usize::try_from(want)? {
                        read_failed = true;
                        break;
                    }
                    let count = u64::try_from(chunk.len())?;
                    at = at.checked_add(count).ok_or("test offset overflow")?;
                },
                Err(_) => {
                    read_failed = true;
                    break;
                },
            }
            assert!(
                evidence.verified().is_none(),
                "{label}: evidence published while reading corrupt member at byte {at}"
            );
        }
        let finish = reader.finish(cx()).await;
        assert!(
            read_failed || finish.is_err(),
            "{label}: corrupt ZIP member was accepted as a complete stream"
        );
        assert!(finish.is_err(), "{label}: finish must reject a corrupt member, got {finish:?}");
        assert!(
            evidence.verified().is_none(),
            "{label}: failed verification must leave evidence empty"
        );
    }
    Ok(())
}

#[tokio::test]
async fn stream_rejects_redirected_ancestor_even_when_it_still_names_the_pinned_inode() -> Test {
    for at_finish in [false, true] {
        let root = tempfile::tempdir()?;
        let original = root.path().join("original");
        let saved = root.path().join("saved");
        fs::create_dir(&original)?;
        let archive = original.join("member.tar");
        let _ = write_tar_fixture(&archive, MEMBER, 1024, Pattern::Mixed, false)?;
        let uri = member_uri(&archive, MEMBER)?;
        let mut source = ArchiveBackend::default().open_stream_source(&uri, cx()).await?;
        if at_finish {
            assert_eq!(source.reader.read_next(1024, cx()).await?.len(), 1024);
        }
        let inode = fs::metadata(&archive)?.ino();
        fs::rename(&original, &saved)?;
        std::os::unix::fs::symlink(&saved, &original)?;
        assert_eq!(fs::metadata(&archive)?.ino(), inode);
        let result = if at_finish {
            source.reader.finish(cx()).await.map(|_| ())
        } else {
            source.reader.read_next(1024, cx()).await.map(|_| ())
        };
        assert!(
            matches!(result,Err(VfsError::Io { source, .. }) if source.raw_os_error() == Some(libc::ESTALE)),
            "accepted redirected ancestor (finish={at_finish})"
        );
        fs::remove_file(&original)?;
        fs::rename(&saved, &original)?;
        assert!(source.reader.finish(cx()).await.is_err(), "resumed a poisoned stream");
        assert!(source.evidence.verified().is_none(), "published stale stream evidence");
    }
    Ok(())
}

#[tokio::test]
async fn container_stamp_change_and_path_replacement_mid_stream_fail_typed_without_evidence() -> Test
{
    for (label, replace) in [("container stamp change", false), ("archive path replacement", true)]
    {
        let root = tempfile::tempdir()?;
        let archive = root.path().join("source.tar");
        let _ = write_tar_fixture(&archive, MEMBER, DIRECT_LEN, Pattern::Periodic, false)?;
        let uri = member_uri(&archive, MEMBER)?;
        let mut source = ArchiveBackend::default().open_stream_source(&uri, cx()).await?;
        let first = source.reader.read_next(64 * 1024, cx()).await?;
        assert_eq!(first.len(), 64 * 1024, "{label}: first chunk length");
        assert!(
            source.evidence.verified().is_none(),
            "{label}: evidence must be empty after the first chunk"
        );
        if replace {
            let replacement = root.path().join("replacement.tar");
            let _ = write_tar_fixture(&replacement, MEMBER, DIRECT_LEN, Pattern::Mixed, false)?;
            let moved = root.path().join("source.tar.moved");
            fs::rename(&archive, &moved)?;
            fs::rename(&replacement, &archive)?;
        } else {
            let mut file = OpenOptions::new().append(true).open(&archive)?;
            file.write_all(b"stamp change")?;
        }
        match source.reader.read_next(64 * 1024, cx()).await {
            Err(VfsError::Unsupported { .. }) => {
                return Err(format!("{label}: changed container mapped to Unsupported").into());
            },
            Err(_) => {},
            Ok(chunk) => {
                return Err(format!(
                    "{label}: changed container still delivered {} bytes",
                    chunk.len()
                )
                .into());
            },
        }
        assert!(
            source.evidence.verified().is_none(),
            "{label}: changed container must not publish evidence"
        );
        let finish = source.reader.finish(cx()).await;
        assert!(finish.is_err(), "{label}: finish must reject a changed container, got {finish:?}");
        assert!(
            source.evidence.verified().is_none(),
            "{label}: failed finish must not publish evidence"
        );
    }
    Ok(())
}

#[tokio::test]
async fn stream_cursor_rejects_invalid_lengths_and_oversized_chunks() -> Test {
    let mut cursor = StreamCursor::new(OversizedStream);
    let zero = cursor.read_next(0, cx()).await;
    assert!(
        matches!(zero, Err(VfsError::InvalidInput(_))),
        "zero-length stream read must be typed InvalidInput, got {zero:?}"
    );
    let too_large = cursor.read_next(READ_LIMIT + 1, cx()).await;
    assert!(
        matches!(too_large, Err(VfsError::InvalidInput(_))),
        "stream read above 1 MiB must be typed InvalidInput, got {too_large:?}"
    );
    let oversized = cursor.read_next(4, cx()).await;
    assert!(
        matches!(oversized, Err(VfsError::InvalidInput(_))),
        "reader returning more bytes than requested must be rejected, got {oversized:?}"
    );
    Ok(())
}
