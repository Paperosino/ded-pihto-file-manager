//! Strict WinZip header agreement and full-range verification before inflation.
use super::{Error, FAILED, Result, invalid};
use crate::{Input, Record, read_at, word};
use hmac::{Hmac, Mac};
use sha1::Sha1;
use std::io::{Read, SeekFrom};
use zeroize::Zeroizing;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Aes {
    pub version: u16,
    pub method: u16,
    salt_len: usize,
}

impl Aes {
    pub fn parse(mut extra: &[u8]) -> Result<Self> {
        let mut aes = None;
        while !extra.is_empty() {
            let tag = word(extra, 0)?;
            let end = 4 + usize::from(word(extra, 2)?);
            let field = extra.get(4..end).ok_or(Error::Invalid(FAILED))?;
            if tag == 0x9901 {
                let [version @ (1 | 2), 0, b'A', b'E', strength @ 1..=3, method @ (0 | 8), 0] =
                    field
                else {
                    return invalid("unsupported AES field");
                };
                if aes.is_some() {
                    return invalid("duplicate AES field");
                }
                aes = Some(Self {
                    version: u16::from(*version),
                    method: u16::from(*method),
                    salt_len: 4 * (1 + usize::from(*strength)),
                });
            }
            extra = extra.get(end..).ok_or(Error::Invalid(FAILED))?;
        }
        aes.ok_or(Error::Invalid("missing AES field"))
    }

    pub fn local(reader: &mut dyn Input, r: &Record, start: u64) -> Result<Option<Self>> {
        if r.method != 99 {
            return Ok(None);
        }
        let offset = r.offset + 30 + u64::try_from(r.raw.len())?;
        let length = usize::try_from(start.checked_sub(offset).ok_or(Error::Invalid(FAILED))?)?;
        let aes = Self::parse(&read_at(reader, offset, length)?)?;
        let overhead = u64::try_from(aes.salt_len)? + 12;
        let crc = r.crc.ok_or(Error::Invalid(FAILED))?;
        let local_crc = read_at(reader, r.offset + 14, 4)?;
        if r.flags & 0x2041 != 1
            || r.compressed < overhead
            || (aes.method == 0 && r.compressed - overhead != r.size)
            || (aes.version == 2 && crc != 0)
            || (local_crc != crc.to_le_bytes() && (r.flags & 8 == 0 || local_crc != [0; 4]))
        {
            return invalid("invalid AES header");
        }
        Ok(Some(aes))
    }

    // zip 2.4.2 checks the tag only when its reader consumes the last ciphertext
    // byte. Empty stored files never trigger that path. An inflater can also
    // finish early. Authenticate the exact bounded range, including empty input.
    pub fn authenticate(
        self,
        source: &mut dyn Input,
        r: &Record,
        start: u64,
        password: &[u8],
    ) -> Result<()> {
        let salt = read_at(source, start, self.salt_len)?;
        let key_len = self.salt_len * 2;
        let mut keys = Zeroizing::new(vec![0u8; 2 * key_len]);
        pbkdf2::pbkdf2_hmac::<Sha1>(password, &salt, 1000, &mut keys);
        let mut mac =
            Hmac::<Sha1>::new_from_slice(keys.get(key_len..).ok_or(Error::Invalid(FAILED))?)
                .map_err(|_| Error::Invalid(FAILED))?;
        let offset = u64::try_from(self.salt_len)? + 2;
        source.seek(SeekFrom::Start(start + offset))?;
        let mut body = source.take(r.compressed - offset - 10);
        let mut buffer = vec![0; crate::DEFAULT_CHUNK];
        while body.limit() > 0 {
            let n = body.read(&mut buffer)?;
            if n == 0 {
                return invalid(FAILED);
            }
            mac.update(buffer.get(..n).ok_or(Error::Invalid(FAILED))?);
        }
        let mut tag = [0; 10];
        body.into_inner().read_exact(&mut tag)?;
        mac.verify_truncated_left(&tag).map_err(|_| Error::Invalid(FAILED))
    }
}
