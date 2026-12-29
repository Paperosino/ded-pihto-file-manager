//! One additional compressor, one ordered writer. Large inputs stream directly.
//! Only ZIPs generated here are eligible for raw copying.
use super::{
    BTreeSet, OpContext, Result, Seek, Source, Write, ZipWriter, add_name, reserve, write_member,
};
use std::{io::Cursor, path::PathBuf, sync::mpsc::sync_channel, thread};

const MAX_BUFFERED: u64 = 8 * 1024 * 1024;
type Encoded = zip::ZipArchive<Cursor<Vec<u8>>>;

fn eligible(src: &Source<'_>) -> bool {
    src.initial.is_file()
        && (crate::DEFAULT_CHUNK as u64..=MAX_BUFFERED).contains(&src.initial.len())
}

fn encode(name: &str, source: &mut Source<'_>) -> Result<Encoded> {
    let mut member = ZipWriter::new(Cursor::new(Vec::new()));
    write_member(&mut member, name, source, false)?;
    Ok(member.finish_into_readable()?)
}

pub(super) fn write<W: Write + Seek>(
    out: &mut ZipWriter<W>,
    paths: &[PathBuf],
    ctx: &OpContext,
) -> Result<()> {
    let parallel = paths.len() > 1 && thread::available_parallelism().is_ok_and(|n| n.get() >= 2);
    ordered(out, paths, ctx, parallel).map(|_| ())
}

fn ordered<W: Write + Seek>(
    out: &mut ZipWriter<W>,
    paths: &[PathBuf],
    ctx: &OpContext,
    parallel: bool,
) -> Result<bool> {
    thread::scope(|scope| {
        // Both rendezvous have zero capacity. A failed writer drops the receiver
        // before the scope joins the compressor, including on early returns.
        let (send, jobs) = sync_channel::<(&str, Source<'_>)>(0);
        let (done, results) = sync_channel(0);
        let mut start = Some(move || {
            for (name, mut source) in jobs {
                let encoded = encode(name, &mut source);
                if done.send((encoded, source)).is_err() {
                    break;
                }
            }
        });
        let mut worker = None;
        let mut names = BTreeSet::new();
        let mut inputs = paths.iter().map(|path| {
            ctx.check()?;
            let name = add_name(path)?;
            reserve(&mut names, name)?;
            Ok::<_, crate::Error>((name, Source::new(path, ctx)?))
        });
        while let Some(first) = inputs.next() {
            let (name, mut source) = first?;
            if !parallel || !eligible(&source) {
                write_member(out, name, &mut source, false)?;
                continue;
            }
            let Some(second) = inputs.next() else {
                write_member(out, name, &mut source, false)?;
                break;
            };
            let (next, mut other) = second?;
            if eligible(&other) {
                if let Some(task) = start.take() {
                    worker = thread::Builder::new()
                        .name("zip-deflate".into())
                        .spawn_scoped(scope, task)
                        .ok();
                }
                if worker.is_some() {
                    send.send((next, other)).map_err(|_| "ZIP compressor stopped")?;
                    write_member(out, name, &mut source, false)?;
                    let (encoded, input) = results.recv().map_err(|_| "ZIP compressor stopped")?;
                    let mut member = encoded?;
                    ctx.check()?;
                    // Regenerate the header at its final offset, including ZIP64 offsets.
                    out.raw_copy_file(member.by_index_raw(0)?)?;
                    input.verify()?;
                    continue;
                }
            }
            write_member(out, name, &mut source, false)?;
            write_member(out, next, &mut other, false)?;
        }
        drop(send);
        let used_worker = worker.is_some();
        if let Some(handle) = worker {
            handle.join().map_err(|_| "ZIP compressor panicked")?;
        }
        Ok(used_worker)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::{Edit, apply};
    use hics_fm_core::DirGeneration;
    use std::{
        fs,
        io::{self, Read},
    };

    fn files(dir: &std::path::Path) -> Result<Vec<PathBuf>> {
        let paths = ["first", "второй", "third", "fourth", "tail"].map(|name| dir.join(name));
        for (i, path) in paths.iter().enumerate() {
            let bytes: Vec<_> =
                (0..=u8::MAX).cycle().skip(i).take(crate::DEFAULT_CHUNK + i).collect();
            fs::write(path, bytes)?;
        }
        Ok(paths.into())
    }

    #[test]
    fn pairs_preserve_order_deflate_bytes_crc_and_odd_tail() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let mut paths = files(temp.path())?;
        let dir = temp.path().join("empty");
        fs::create_dir(&dir)?;
        paths.insert(2, dir);
        let ctx = OpContext::new(DirGeneration(1));
        let build = |parallel| -> Result<Encoded> {
            let mut out = ZipWriter::new(Cursor::new(Vec::new()));
            assert_eq!(ordered(&mut out, &paths, &ctx, parallel)?, parallel);
            Ok(zip::ZipArchive::new(out.finish()?)?)
        };
        let mut serial = build(false)?;
        let mut paired = build(true)?;
        assert_eq!(paired.len(), paths.len());
        for (i, path) in paths.iter().enumerate() {
            let name = add_name(path)?;
            let mut file = paired.by_index(i)?;
            if path.is_dir() {
                assert!(file.is_dir(), "directory member lost its type");
                assert_eq!(file.name()?, format!("{name}/"));
                continue;
            }
            assert_eq!(file.name()?, name);
            assert_eq!(file.compression(), zip::CompressionMethod::Deflated);
            let expected = fs::read(path)?;
            assert_eq!(file.crc32(), crc32fast::hash(&expected));
            let mut bytes = Vec::new();
            file.read_to_end(&mut bytes)?;
            assert_eq!(bytes, expected);
            drop(file);
            let mut reference = Vec::new();
            serial.by_index_raw(i)?.read_to_end(&mut reference)?;
            bytes.clear();
            paired.by_index_raw(i)?.read_to_end(&mut bytes)?;
            assert_eq!(bytes, reference);
        }
        Ok(())
    }

    // Trigger after both inputs have been pinned, without a timing race.
    struct OnWrite<F>(Cursor<Vec<u8>>, Option<F>);
    impl<F: FnOnce() -> io::Result<()>> Write for OnWrite<F> {
        fn write(&mut self, data: &[u8]) -> io::Result<usize> {
            if let Some(trigger) = self.1.take() {
                trigger()?;
            }
            self.0.write(data)
        }
        fn flush(&mut self) -> io::Result<()> {
            self.0.flush()
        }
    }
    impl<F> Seek for OnWrite<F> {
        fn seek(&mut self, pos: io::SeekFrom) -> io::Result<u64> {
            self.0.seek(pos)
        }
    }

    #[test]
    fn changed_second_input_and_cancelled_writer_stop_the_pair() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let paths = files(temp.path())?;
        let second = paths.get(1).ok_or("missing fixture")?;
        for cancel in [true, false] {
            let ctx = OpContext::new(DirGeneration(1));
            let trigger = || {
                if cancel {
                    ctx.cancellation.cancel();
                    Ok(())
                } else {
                    fs::write(second, b"changed")
                }
            };
            let mut out = ZipWriter::new(OnWrite(Cursor::new(Vec::new()), Some(trigger)));
            assert!(
                ordered(&mut out, &paths, &ctx, true).is_err(),
                "failed compression was accepted"
            );
        }
        Ok(())
    }

    #[test]
    fn oversized_input_streams_and_late_duplicate_cleans_staging() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let mut paths = files(temp.path())?;
        let large = temp.path().join("large");
        fs::File::create(&large)?.set_len(MAX_BUFFERED + 1)?;
        let ctx = OpContext::new(DirGeneration(1));
        assert!(!eligible(&Source::new(&large, &ctx)?), "oversize member selected for buffering");
        paths.push(large);
        let archive = temp.path().join("created.zip");
        apply(&archive, Edit::Create(&paths), &ctx)?;
        let mut zip = zip::ZipArchive::new(fs::File::open(archive)?)?;
        assert_eq!(zip.len(), paths.len());
        let mut member = zip.by_name("large")?;
        assert_eq!(io::copy(&mut member, &mut io::sink())?, MAX_BUFFERED + 1);
        paths.push(temp.path().join("first"));
        let target = temp.path().join("out.zip");
        let result = apply(&target, Edit::Create(&paths), &ctx);
        assert!(
            matches!(result, Err(crate::Error::Invalid("duplicate member"))),
            "duplicate archive member was accepted"
        );
        for path in [target, temp.path().join("out.zip.part")] {
            assert_eq!(
                fs::symlink_metadata(&path).err().map(|e| e.kind()),
                Some(io::ErrorKind::NotFound),
                "unexpected archive entry or lookup failure at {path:?}"
            );
        }
        Ok(())
    }
}
