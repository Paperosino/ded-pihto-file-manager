use super::*;
use std::fs;
type Check<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

async fn fixture(root: &std::path::Path, cut: bool) -> Check<(Browser, tokio::process::Child)> {
    let mut child = Command::new("python3")
        .args([
            "-I",
            "-c",
            r#"
import sys,struct,pathlib
while True:
    data=sys.stdin.buffer.read(4)
    if not data: break
    i,=struct.unpack('<I',data)
    assert i in (0,1,2)
    src=(pathlib.Path(sys.argv[1])/str(i)).read_bytes()
    sys.stdout.buffer.write(struct.pack('<I',len(src)))
    if i==1 and sys.argv[2]=='cut':
        sys.stdout.buffer.write(src[:1])
        break
    sys.stdout.buffer.write(src+bytes(4))
    sys.stdout.buffer.flush()
"#,
        ])
        .arg(root)
        .arg(if cut { "cut" } else { "full" })
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()?;
    let children = ["one.JPG", "two.heic", "other.png", "ignore.txt"]
        .into_iter()
        .zip(0_u32..)
        .map(|(name, i)| Object {
            label: name.to_owned(),
            kind: Kind::File(i, 4),
            day: if i == 2 { 0 } else { 20260105 },
        })
        .collect();
    let session = Session {
        tx: child.stdin.take().ok_or(GONE)?,
        rx: child.stdout.take().ok_or(GONE)?,
        stop: CancellationToken::new(),
        tree: vec![Folder { parent: 0, label: String::new(), children }],
        current: 0,
        device_move: false,
        valid: true,
        invalidated: CancellationToken::new(),
    };
    let url = Url::parse("mtp://usb-photo-test/")?;
    let mut entries = Vec::new();
    let view = session.view(&url, &mut entries)?;
    assert_eq!(view.pointer("/items/0/photoDay").and_then(Value::as_str), Some("2026-01-05"));
    let lease = crate::admission::HostLease::reserve(&url)?;
    Ok((
        Browser {
            ranges: flow::Flow::new(1, 1),
            profile: (String::new(), String::new()),
            transport: Transport::Camera(session),
            stack: vec![url],
            entries,
            smb_pending: None,
            bridge: None,
            host_lease: lease,
            _connection: crate::connection::ConnectionId::start("mtp"),
        },
        child,
    ))
}

#[tokio::test]
async fn camera_disconnect_retry_by_day() -> Check {
    let source = tempfile::tempdir()?;
    let originals = ["abcd", "efgh", "ijkl"];
    for (i, s) in originals.iter().enumerate() {
        fs::write(source.path().join(i.to_string()), s)?;
    }
    let dest = tempfile::tempdir()?;
    let uri = Url::from_directory_path(dest.path()).map_err(|_| GONE)?;
    let day = "2026-01-05";
    let folder = dest.path().join(day);
    let (mut client, mut child) = fixture(source.path(), true).await?;
    let mut steps = Vec::new();
    assert!(client.import_by_day(uri.as_str(), day, |i, n| steps.push((i, n))).await.is_err());
    assert_eq!(steps, [(0, 2), (1, 2)]);
    drop(client);
    assert!(child.wait().await?.success());
    assert_eq!(fs::read(folder.join("one.JPG"))?, b"abcd");
    assert_eq!(fs::read_dir(&folder)?.count(), 1);
    let (mut client, mut child) = fixture(source.path(), false).await?;
    assert_eq!(client.import_by_day(uri.as_str(), day, |_, _| {}).await?, (1, 1, 0));
    assert_eq!(fs::read(folder.join("two.heic"))?, b"efgh");
    assert!(!dest.path().join("Undated").exists());
    fs::write(folder.join("one.JPG"), "kept")?;
    assert_eq!(client.import_by_day(uri.as_str(), "*", |_, _| {}).await?, (1, 1, 1));
    assert_eq!(fs::read(folder.join("one.JPG"))?, b"kept");
    assert_eq!(fs::read(dest.path().join("Undated/other.png"))?, b"ijkl");
    let other = tempfile::tempdir()?;
    std::os::unix::fs::symlink(source.path(), other.path().join(day))?;
    let blocked = Url::from_directory_path(other.path()).map_err(|_| GONE)?;
    assert!(client.import_by_day(blocked.as_str(), day, |_, _| {}).await.is_err());
    drop(client);
    assert!(child.wait().await?.success());
    assert_eq!(fs::read_dir(source.path())?.count(), 3);
    for (i, s) in originals.iter().enumerate() {
        assert_eq!(fs::read(source.path().join(i.to_string()))?, s.as_bytes());
    }
    Ok(())
}
