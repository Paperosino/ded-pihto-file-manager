//! Independent streams, never shared cursors. Workers have no publication path.
use super::{
    Archive, Error, Extraction, File, OpContext, Result, Step, anonymous, set_time, sync_window,
};
use crate::namespace::read_pin;
use std::{collections::VecDeque, sync::OnceLock};

impl Extraction {
    pub(super) fn stage_deflate<'a>(
        &self,
        root: &File,
        steps: impl Iterator<Item = &'a Step>,
        ctx: &OpContext,
        staged: &mut VecDeque<Result<File>>,
    ) -> Result<()> {
        if self.preserve_suid || self.archive.snapshot || !self.archive.address.chain.is_empty() {
            return Ok(());
        }
        let Some(container) = self.archive.input.backing_file() else { return Ok(()) };
        let mut jobs = Vec::new();
        let mut failure = None;
        for step in steps.take(4) {
            let Some(index) = step.member else { break };
            let record =
                self.archive.records.get(index).ok_or(Error::Invalid("invalid archive range"))?;
            if record.method != 8
                || record.crc.is_none()
                || record.flags & 1 != 0
                || !(64 * 1024..=8 * 1024 * 1024).contains(&record.size)
                || record.compressed > 8 * 1024 * 1024
                || step.path.contains(&b'/')
            {
                break;
            }
            ctx.check()?;
            self.archive.check()?;
            // This is an optional fast path. Without anonymous staging or
            // independently pinned cursors let the sequential path decide.
            let file = match anonymous(root) {
                Ok(file) => file,
                Err(error) => {
                    failure = staging_failure(error.into());
                    break;
                },
            };
            let input = match read_pin(container) {
                Ok(input) => input,
                Err(error) => {
                    failure = staging_failure(error);
                    break;
                },
            };
            jobs.push((record, std::sync::Mutex::new(input), file, OnceLock::new()));
        }
        if jobs.is_empty() {
            staged.extend(failure.map(Err));
            return Ok(());
        }
        if jobs.len() < 2 && failure.is_none() {
            return Ok(());
        }
        sync_window(&jobs, jobs.len(), |(record, input, file, status)| {
            ctx.check()?;
            let mut reader = input.lock().map_err(|_| Error::Invalid("archive cursor poisoned"))?;
            let mut sink = file;
            let result = Archive::stream(
                &mut *reader,
                record,
                self.archive.boundary,
                self.archive.chunk,
                Some(ctx),
                &mut sink,
            )
            .and_then(|()| set_time(file, record.modified))
            .and_then(|()| {
                ctx.check()?;
                Ok(file.sync_all()?)
            });
            status.set(result).map_err(|_| Error::Invalid("duplicate archive job"))
        })?;
        ctx.check()?;
        self.archive.check()?;
        for (_, _, file, status) in jobs {
            let result = status.into_inner().ok_or(Error::Invalid("missing archive job"))?;
            // The decoder also needs descriptors for its executable and
            // pipes. Keep earlier results (including CRC or sync failures)
            // and let the normal path retry from this unpublished entry.
            if descriptor_limit(&result) {
                return Ok(());
            }
            staged.push_back(result.map(|()| file));
        }
        staged.extend(failure.map(Err));
        Ok(())
    }
}

// Reopening an independent cursor is optional. Preserve real storage
// failures at their original member position, after earlier results.
fn staging_failure(error: std::io::Error) -> Option<Error> {
    match error.raw_os_error() {
        Some(
            libc::EMFILE
            | libc::ENFILE
            | libc::EOPNOTSUPP
            | libc::EINVAL
            | libc::EISDIR
            | libc::EACCES
            | libc::EPERM
            | libc::ENOENT
            | libc::ENOSYS,
        ) => None,
        _ => Some(Error::Io(error)),
    }
}

fn descriptor_limit(result: &Result<()>) -> bool {
    matches!(result, Err(Error::Io(error))
        if matches!(error.raw_os_error(), Some(libc::EMFILE | libc::ENFILE)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Address, ExtractionOptions};
    use hics_fm_core::DirGeneration;
    use std::{
        fs,
        io::{Read, Seek, Write},
        os::unix::fs::PermissionsExt,
    };
    use zip::{ZipWriter, write::SimpleFileOptions};

    type TestResult<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

    fn fixture() -> TestResult<(tempfile::TempDir, Extraction, File, Vec<u8>)> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("group.zip");
        let stage = dir.path().join("stage");
        fs::create_dir(&stage)?;
        fs::set_permissions(&stage, fs::Permissions::from_mode(0o700))?;
        let mut writer = ZipWriter::new(File::create(&path)?);
        let options =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        let mut data = vec![0_u8; 65536];
        let mut state = 17_u32;
        for byte in &mut data {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            *byte = state.to_be_bytes()[0];
        }
        for i in 0..5_u8 {
            writer.start_file(format!("entry{i}"), options)?;
            writer.write_all(&[i])?;
            writer.write_all(&data)?;
        }
        drop(writer.finish()?);
        let root = File::open(&stage)?;
        let ctx = OpContext::new(DirGeneration(1));
        let archive =
            Archive::open(Address::parse(&format!("archive://{}!/", path.display()), 1)?)?;
        let plan = archive.plan(ExtractionOptions::default(), &ctx)?;
        Ok((dir, plan, root, data))
    }

    #[test]
    fn bounded_deflate_stages_verified_members_without_exposing_later_names() -> TestResult {
        let (dir, plan, root, data) = fixture()?;
        let stage = dir.path().join("stage");
        let ctx = OpContext::new(DirGeneration(1));
        let mut staged = VecDeque::new();
        plan.stage_deflate(&root, plan.steps.iter(), &ctx, &mut staged)?;
        assert_eq!(staged.len(), 4);
        for (i, file) in staged.into_iter().enumerate() {
            let mut file = file?;
            file.rewind()?;
            let mut actual = Vec::new();
            file.read_to_end(&mut actual)?;
            assert_eq!(actual.first().copied(), Some(u8::try_from(i)?));
            assert_eq!(actual.get(1..), Some(data.as_slice()));
        }
        assert!(fs::read_dir(&stage)?.next().is_none(), "staging published a file before commit");
        let mut calls = 0;
        let result = plan.write(&root, &ctx, |step| {
            calls += 1;
            assert_eq!(step.path(), b"entry0");
            assert!(stage.join("entry0").is_file(), "callback preceded the first publication");
            Err(std::io::ErrorKind::Interrupted.into())
        });
        assert!(result.is_err(), "interrupted callback did not stop publication");
        assert_eq!(calls, 1);
        assert_eq!(fs::read_dir(&stage)?.count(), 1);
        Ok(())
    }
    #[test]
    fn only_descriptor_pressure_retries_the_unpublished_suffix() {
        for code in [libc::EMFILE, libc::ENFILE, libc::EIO, libc::ENOSPC] {
            let failure = staging_failure(std::io::Error::from_raw_os_error(code));
            assert_eq!(failure.is_some(), matches!(code, libc::EIO | libc::ENOSPC));
            let result = Err(Error::Io(std::io::Error::from_raw_os_error(code)));
            assert_eq!(descriptor_limit(&result), matches!(code, libc::EMFILE | libc::ENFILE));
        }
    }

    #[test]
    fn bad_deflate_crc_is_not_published_or_confused_with_adjacent_results() -> TestResult {
        let (dir, mut plan, root, _) = fixture()?;
        let stage = dir.path().join("stage");
        let ctx = OpContext::new(DirGeneration(1));
        // Change just the expected CRC, preserving a completely valid DEFLATE payload.
        let record = plan.archive.records.get_mut(1).ok_or("missing second record")?;
        record.crc = Some(record.crc.ok_or("missing ZIP CRC")? ^ 1);
        let mut pending = VecDeque::new();
        plan.stage_deflate(&root, plan.steps.iter(), &ctx, &mut pending)?;
        assert_eq!(pending.len(), 4);
        assert!(
            matches!(pending.get(1), Some(Err(Error::Invalid("ZIP entry size or CRC mismatch")))),
            "corrupt member was not reported in its original slot"
        );
        assert_eq!(pending.iter().filter(|item| item.is_ok()).count(), 3);
        drop(pending);
        assert!(
            fs::read_dir(&stage)?.next().is_none(),
            "dropping staged members left a visible file"
        );
        let mut events = Vec::new();
        let result = plan.write_report(&root, &ctx, |step, ok| {
            events.push((step.path().to_vec(), ok));
            Ok(())
        });
        assert!(
            matches!(result, Err(Error::Member { index: 2, .. })),
            "wrong member reported after CRC failure"
        );
        assert_eq!(events.len(), 5);
        for (i, (name, ok)) in events.into_iter().enumerate() {
            let expected = format!("entry{i}");
            assert_eq!(name, expected.as_bytes());
            assert_eq!(ok, i != 1);
            assert_eq!(stage.join(expected).exists(), ok);
        }
        Ok(())
    }

    #[test]
    fn cancellation_after_first_deflate_link_discards_verified_tail() -> TestResult {
        let (dir, plan, root, _) = fixture()?;
        let stage = dir.path().join("stage");
        let ctx = OpContext::new(DirGeneration(1));
        let result = plan.write(&root, &ctx, |step| {
            assert_eq!(step.path(), b"entry0");
            ctx.cancellation.cancel();
            Ok(())
        });
        assert!(
            matches!(result, Err(Error::Vfs(hics_fm_vfs::VfsError::Cancelled))),
            "publication did not propagate cancellation"
        );
        assert_eq!(fs::read_dir(&stage)?.count(), 1);
        assert!(stage.join("entry0").is_file(), "cancellation removed the committed first entry");
        Ok(())
    }
}
