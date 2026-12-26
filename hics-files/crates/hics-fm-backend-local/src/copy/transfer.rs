//! Transfer for copy.
use super::*;

pub(super) struct TransferPaths {
    pub(super) cfr: bool,
    pub(super) sendfile: bool,
    pub(super) buffer: Vec<u8>,
}
impl TransferPaths {
    pub(super) fn transfer(
        &mut self,
        source: &File,
        target: &File,
        mut position: i64,
        end: i64,
        context: &OpContext,
        checkpoint: &mut impl FnMut(Checkpoint),
    ) -> Result<CopyMethod, VfsError> {
        let fail = |source| VfsError::Io { source, uri: None };
        let mut method = CopyMethod::NoData;
        while position < end {
            context.blocking_copy_step()?;
            let count = usize::try_from((end - position).min(CHUNK as i64))
                .map_err(|e| VfsError::InvalidInput(e.to_string()))?;
            let n = if self.cfr {
                let n = crate::sys::copy_io::range(source, target, position, count);
                if n < 0 {
                    let error = io::Error::last_os_error();
                    if error.kind() == io::ErrorKind::Interrupted {
                        continue;
                    }
                    if capability_error(&error) {
                        self.cfr = false;
                        continue;
                    }
                    return Err(fail(error));
                }
                if n == 0 {
                    self.cfr = false;
                    continue;
                }
                method = CopyMethod::CopyFileRange;
                n
            } else if self.sendfile {
                seek(target, position, libc::SEEK_SET).map_err(fail)?;
                let n = crate::sys::copy_io::send(source, target, position, count);
                if n < 0 {
                    let error = io::Error::last_os_error();
                    if error.kind() == io::ErrorKind::Interrupted {
                        continue;
                    }
                    if capability_error(&error) {
                        self.sendfile = false;
                        continue;
                    }
                    return Err(fail(error));
                }
                if n == 0 {
                    self.sendfile = false;
                    continue;
                }
                method = CopyMethod::Sendfile;
                n
            } else {
                if self.buffer.is_empty() {
                    self.buffer.resize(BUFFER, 0);
                }
                let count = count.min(self.buffer.len());
                let offset =
                    u64::try_from(position).map_err(|e| VfsError::InvalidInput(e.to_string()))?;
                let n = match source
                    .read_at(self.buffer.get_mut(..count).ok_or_else(invalid_buffer)?, offset)
                {
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                    result => result.map_err(fail)?,
                };
                write_chunk(
                    self.buffer.get(..n).ok_or_else(invalid_buffer)?,
                    offset,
                    context,
                    |data, at| target.write_at(data, at),
                )?;
                method = CopyMethod::Buffered;
                isize::try_from(n).map_err(|e| VfsError::InvalidInput(e.to_string()))?
            };
            if n == 0 {
                return Err(fail(io::Error::from(io::ErrorKind::UnexpectedEof)));
            }
            position += i64::try_from(n).map_err(|e| VfsError::InvalidInput(e.to_string()))?;
            checkpoint(Checkpoint::Chunk(method));
            if let Some(progress) = &context.copy_progress {
                progress.advance_extent(
                    u64::try_from(position).map_err(|e| VfsError::InvalidInput(e.to_string()))?,
                    n.unsigned_abs() as u64,
                );
            }
        }
        Ok(method)
    }
}
