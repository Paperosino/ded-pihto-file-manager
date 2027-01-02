//! Keep the terminated names and their output cells together until every CQE
//! arrives. Moving this owner, including into quarantine, moves neither buffer.
use std::io;

pub(super) struct Packed<T> {
    bytes: Box<[u8]>,
    rows: Box<[(usize, T)]>,
}

impl<T> Packed<T> {
    pub(super) fn new(names: &[&[u8]], init: impl Fn() -> T) -> io::Result<Self> {
        let total = names.iter().try_fold(names.len(), |size, name| {
            size.checked_add(name.len()).ok_or(io::ErrorKind::InvalidInput)
        })?;
        let mut bytes = Vec::with_capacity(total);
        let mut rows = Vec::with_capacity(names.len());
        for name in names {
            if name.contains(&0) {
                return Err(io::ErrorKind::InvalidInput.into());
            }
            bytes.extend_from_slice(name);
            bytes.push(0);
            rows.push((bytes.len(), init()));
        }
        Ok(Self { bytes: bytes.into_boxed_slice(), rows: rows.into_boxed_slice() })
    }

    pub(super) fn requests(&self) -> impl Iterator<Item = (&[u8], &T)> {
        let mut start = 0;
        self.rows.iter().map(move |(end, row)| {
            // Offsets are produced only by new(), after appending the NUL.
            let name = &self.bytes[start..*end];
            start = *end;
            (name, row)
        })
    }

    pub(super) fn outputs(&self) -> impl Iterator<Item = &T> {
        self.rows.iter().map(|(_, row)| row)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boxed_request_names_preserve_binary_bytes_and_terminators() -> io::Result<()> {
        let long = [0xff; 255];
        let raw: [&[u8]; 5] = [b"", b"first", &long, b"\xff", b"first"];
        let slots = Packed::new(&raw, || std::cell::Cell::new(0))?;
        let addresses = |slots: &Packed<std::cell::Cell<usize>>| {
            slots.requests().map(|(name, row)| (name.as_ptr(), row.as_ptr())).collect::<Vec<_>>()
        };
        let before = addresses(&slots);
        let mut held = Some(slots);
        let restored = held.take().ok_or_else(|| io::Error::other("missing request"))?;
        assert_eq!(before, addresses(&restored));
        for (index, ((bytes, row), expected)) in restored.requests().zip(raw).enumerate() {
            assert_eq!(
                std::ffi::CStr::from_bytes_with_nul(bytes).map_err(io::Error::other)?.to_bytes(),
                expected
            );
            row.set(index);
        }
        assert!(
            restored.outputs().map(std::cell::Cell::get).eq(0..raw.len()),
            "moving the batch changed output order"
        );
        assert!(
            Packed::new(&[b"ok", b"bad\0name"], || ()).is_err(),
            "embedded NUL must be rejected"
        );
        Ok(())
    }
}
