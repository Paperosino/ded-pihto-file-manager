//! Transfer fallbacks and cancellation within a multi-chunk extent.
use super::*;
pub(super) fn check_fallbacks() -> TestResult {
    let root = tempfile::tempdir()?;
    let source = tempfile::tempfile_in(root.path())?;
    let bytes: Vec<_> =
        (0..CHUNK * 3 + 17).map(|n| u8::try_from(n % 251)).collect::<Result<_, _>>()?;
    source.write_all_at(&bytes, 0)?;
    for (cfr, sendfile, expected) in
        [(false, true, CopyMethod::Sendfile), (false, false, CopyMethod::Buffered)]
    {
        let target = tempfile::tempfile_in(root.path())?;
        let mut paths = TransferPaths { cfr, sendfile, buffer: Vec::new() };
        let size = i64::try_from(bytes.len())?;
        let method = paths.transfer(&source, &target, 0, size, &context(), &mut |_| {})?;
        assert!(
            method == expected || (!sendfile && method == CopyMethod::Buffered),
            "expected {expected:?} (sendfile={sendfile}), got {method:?}"
        );
        let mut actual = vec![0; bytes.len()];
        target.read_exact_at(&mut actual, 0)?;
        assert_eq!(actual, bytes);
        assert!(
            matches!(paths.transfer(&source, &target, size, size + 1, &context(), &mut |_| {}), Err(VfsError::Io { ref source, .. }) if source.kind() == io::ErrorKind::UnexpectedEof),
            "copy beyond source size {size} did not return UnexpectedEof"
        );
    }
    Ok(())
}

#[test]
fn cancellation_inside_range_sendfile_and_buffered_transfer_stops_before_next_chunk() -> TestResult
{
    let dir = tempfile::tempdir()?;
    let payload = vec![0x42; CHUNK * 2 + 1];
    let input = tempfile::tempfile_in(dir.path())?;
    input.write_all_at(&payload, 0)?;
    for method in [CopyMethod::CopyFileRange, CopyMethod::Sendfile, CopyMethod::Buffered] {
        let output = tempfile::tempfile_in(dir.path())?;
        let mut paths = TransferPaths {
            cfr: method == CopyMethod::CopyFileRange,
            sendfile: method == CopyMethod::Sendfile,
            buffer: Vec::new(),
        };
        let ctx = context();
        let mut trace = Vec::new();
        let result =
            paths.transfer(&input, &output, 0, i64::try_from(payload.len())?, &ctx, &mut |event| {
                trace.push(event);
                ctx.cancellation.cancel();
            });
        assert!(
            matches!(result, Err(VfsError::Cancelled)),
            "{method:?} ignored mid-transfer cancellation: {result:?}"
        );
        assert_eq!(trace, [Checkpoint::Chunk(method)], "wrong transfer path or chunk count");
        let n = usize::try_from(output.metadata()?.len())?;
        assert!(n > 0 && n <= CHUNK, "unexpected prefix of {n} bytes for {method:?}");
        let mut prefix = vec![0; n];
        output.read_exact_at(&mut prefix, 0)?;
        assert_eq!(prefix, &payload[..n]);
    }
    Ok(())
}
