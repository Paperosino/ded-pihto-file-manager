//! tests module for actions.
use super::*;
use std::os::unix::{fs::symlink, process::ExitStatusExt};

const GOOD: &str = r#"
[plugin]
id="paths"
name="Paths"
api_version="1.0"
abi=1
permissions=["read:path","spawn:basename"]
[[action]]
id="name"
title="Name"
mime=["text/*"]
schemes=["file"]
program="basename"
argv=[{selection="path"}]
"#;

type Test = Result<(), Box<dyn std::error::Error>>;

fn catalog(text: &str) -> Catalog {
    let mut catalog = Catalog::default();
    if let Ok(m) = Manifest::parse(text) {
        catalog.plugins.insert(m.plugin.id.clone(), m);
    }
    catalog
}

#[test]
fn required_manifest_and_version_fields() {
    assert!(Manifest::parse(GOOD).is_ok(), "reference manifest rejected");
    for key in ["name", "api_version", "permissions", "abi", "mime", "schemes", "argv"] {
        let text = GOOD.lines().filter(|l| !l.starts_with(key)).collect::<Vec<_>>().join("\n");
        assert!(Manifest::parse(&text).is_err(), "accepted missing {key}");
    }
}

#[test]
fn incompatible_abi_is_diagnostic() {
    for (old, new, message) in
        [("abi=1", "abi=99", "unsupported ABI"), ("1.0", "9.0", "unsupported api_version")]
    {
        assert!(
            Manifest::parse(&GOOD.replace(old, new)).is_err_and(|e| e.contains(message)),
            "missing reason for {new}"
        );
    }
}

#[tokio::test]
async fn filters_apply_to_discovery_and_dispatch() -> Test {
    let c = catalog(GOOD);
    let uri = Uri::parse("file:///note")?;
    assert_eq!(c.matching(&uri, "text/plain").len(), 1);
    assert!(c.matching(&uri, "image/png").is_empty(), "wrong MIME exposed");
    let other = catalog(
        &GOOD
            .replace("selection=\"path\"", "selection=\"uri\"")
            .replace("[\"file\"]", "[\"archive\"]"),
    );
    assert!(other.matching(&uri, "text/plain").is_empty(), "wrong scheme exposed");
    let grants = ["read:path".into(), "spawn:basename".into()];
    for (host, mime) in [(&c, "image/png"), (&other, "text/plain")] {
        assert!(
            host.invoke_once("paths", "name", &uri, mime, &grants)
                .await
                .is_err_and(|e| e.kind() == io::ErrorKind::InvalidInput),
            "filter bypass"
        );
    }
    Ok(())
}

#[tokio::test]
async fn grants_do_not_persist() -> Test {
    let c = catalog(GOOD);
    let uri = Uri::parse("file:///a/b")?;
    for allow in [false, true, false] {
        let grants: Vec<String> =
            if allow { vec!["read:path".into(), "spawn:basename".into()] } else { vec![] };
        let result = c.invoke_once("paths", "name", &uri, "text/plain", &grants).await;
        if allow {
            assert_eq!(result?, b"b\n");
        } else {
            assert!(
                result.is_err_and(|e| e.kind() == io::ErrorKind::PermissionDenied),
                "action implicitly enabled"
            );
        }
    }
    Ok(())
}

#[tokio::test]
async fn declared_and_granted_permissions_are_both_required() -> Test {
    let uri = Uri::parse("file:///private")?;
    for (declaration, grants) in [
        (GOOD.to_string(), vec!["read:path".into()]),
        (GOOD.to_string(), vec!["spawn:basename".into()]),
        (GOOD.replace("\"read:path\",", ""), vec!["spawn:basename".into(), "read:path".into()]),
        (
            GOOD.replace(",\"spawn:basename\"", ""),
            vec!["spawn:basename".into(), "read:path".into()],
        ),
    ] {
        assert!(
            catalog(&declaration)
                .invoke_once("paths", "name", &uri, "text/plain", &grants)
                .await
                .is_err_and(|e| e.kind() == io::ErrorKind::PermissionDenied),
            "capability bypass"
        );
    }
    Ok(())
}

#[test]
fn no_backend_or_arbitrary_executable() {
    for (old, new) in [
        ("read:path", "read:files"),
        ("read:path", "vfs"),
        ("program=\"basename\"", "program=\"/bin/sh\""),
        ("selection=\"path\"", "selection=\"backend\""),
        ("selection=\"path\"", "selection=\"path\",literal=\"x\""),
    ] {
        assert!(Manifest::parse(&GOOD.replace(old, new)).is_err(), "accepted {new}");
    }
}

#[test]
fn scan_is_bounded_and_rejects_links_and_duplicates() -> Test {
    let root = tempfile::tempdir()?;
    for name in ["a", "b", "c", "d"] {
        fs::create_dir(root.path().join(name))?;
    }
    let file = root.path().join("a/plugin.toml");
    fs::write(&file, GOOD)?;
    fs::write(root.path().join("b/plugin.toml"), GOOD)?;
    fs::write(root.path().join("c/plugin.toml"), vec![b'a'; LIMIT + 1])?;
    symlink(file, root.path().join("d/plugin.toml"))?;
    symlink(root.path().join("a"), root.path().join("e"))?;
    let mut c = Catalog::default();
    c.scan(root.path(), false)?;
    assert_eq!(c.plugins.len(), 1);
    assert_eq!(c.rejected().len(), 4);
    let mut system = Catalog::default();
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(root.path(), fs::Permissions::from_mode(0o770))?;
    system.scan(root.path(), true)?;
    assert!(system.plugins.is_empty(), "writable system root accepted");
    Ok(())
}

#[tokio::test]
async fn argv_preserves_raw_selection_and_literals() -> Test {
    let c = catalog(
        &GOOD
            .replace("basename", "printf")
            .replace("[{selection=\"path\"}]", "[{literal=\"--%s\"},{selection=\"path\"}]"),
    );
    let raw = b"/a b/\xff;$(false)\n--help";
    let uri = Uri::from_absolute_bytes(raw)?;
    let bytes = c
        .invoke_once(
            "paths",
            "name",
            &uri,
            "text/plain",
            &["read:path".into(), "spawn:printf".into()],
        )
        .await?;
    assert_eq!(bytes, [b"--%s\n".as_slice(), raw, b"\n"].concat());
    Ok(())
}

#[tokio::test]
async fn typed_uri_does_not_grant_path() -> Test {
    let c = catalog(&GOOD.replace("basename", "printf").replace("path\"", "uri\""));
    let uri = Uri::from_absolute_bytes(b"/two words")?;
    let bytes = c
        .invoke_once(
            "paths",
            "name",
            &uri,
            "text/plain",
            &["read:uri".into(), "spawn:printf".into()],
        )
        .await?;
    assert_eq!(bytes, b"file:///two%20words\n");
    Ok(())
}

#[tokio::test]
async fn deadline_kills_and_reaps_real_process() -> Test {
    let mut child = Command::new("/usr/bin/sleep")
        .arg("60")
        .kill_on_drop(true)
        .stdout(Stdio::piped())
        .spawn()?;
    let started = std::time::Instant::now();
    let response = tokio::spawn(async { tokio::task::yield_now().await });
    let result = CommandSpec::collect(&mut child, Duration::from_millis(100)).await;
    assert!(response.is_finished(), "host executor stopped responding");
    response.await?;
    assert!(result.is_err_and(|e| e.kind() == io::ErrorKind::TimedOut), "missing timeout");
    assert_eq!(child.try_wait()?.and_then(|s| s.signal()), Some(9));
    assert!(started.elapsed() < Duration::from_secs(5), "termination stalled");
    Ok(())
}

#[tokio::test]
async fn child_environment_and_output_limit() -> Test {
    let empty = CommandSpec { program: "/usr/bin/env", args: vec![] }.run(DEADLINE).await?;
    assert!(empty.is_empty(), "inherited environment");
    let large = CommandSpec { program: "/usr/bin/yes", args: vec![] }.run(DEADLINE).await;
    assert!(large.is_err_and(|e| e.kind() == io::ErrorKind::InvalidData), "unbounded output");
    Ok(())
}

#[tokio::test]
async fn builtin_and_user_actions_share_registry_and_permissions() -> Test {
    let mut c = Catalog::default();
    c.register("builtin", "builtin", Manifest::parse(BUILTIN));
    c.register("user", "paths", Manifest::parse(GOOD));
    c.register("user", "shadow", Manifest::parse(BUILTIN));
    assert_eq!(c.rejected().len(), 1);
    let uri = Uri::parse("file:///dir/file.txt")?;
    let rows = c.matching(&uri, "text/plain");
    assert_eq!(rows.len(), 2);
    for entry in rows {
        assert!(
            c.invoke_once(entry.plugin, entry.action, &uri, "text/plain", &[])
                .await
                .is_err_and(|e| e.kind() == io::ErrorKind::PermissionDenied),
            "implicit privilege for {}",
            entry.plugin
        );
        assert_eq!(
            c.invoke_once(entry.plugin, entry.action, &uri, "text/plain", entry.permissions)
                .await?,
            b"file.txt\n"
        );
    }
    Ok(())
}

#[tokio::test]
async fn panic_isolation_disables_only_offender_on_third_failure() -> Test {
    let c = catalog(GOOD);
    let uri = Uri::parse("file:///a")?;
    for n in 1..=3 {
        let error = c
            .host
            .guarded("paths", async {
                tokio::task::yield_now().await;
                std::panic::resume_unwind(Box::new("isolated test fault"))
            })
            .await;
        assert!(error.is_err(), "panic escaped containment");
        assert_eq!(c.matching(&uri, "text/plain")[0].disabled, n == 3);
    }
    let ran = std::cell::Cell::new(false);
    let result = c
        .host
        .guarded("paths", async {
            ran.set(true);
            Ok(vec![])
        })
        .await;
    assert!(result.is_err() && !ran.get(), "disabled extension executed");
    let other = c.host.guarded("other", async { Ok(vec![7]) }).await?;
    assert_eq!(other, [7]);
    let reloaded = c.host.clone();
    assert!(reloaded.disabled("paths"), "session lost strike count");
    Ok(())
}

#[test]
fn management_rows_expose_host_origin_and_compatibility_errors() -> Test {
    let mut c = Catalog::default();
    let text = GOOD.replace("api_version=", "author=\"Writer\"\nversion=\"2.5\"\napi_version=");
    c.register("user", "known", Manifest::parse(&text));
    c.register("user", "obsolete", Manifest::parse(&text.replace("1.0", "9.0")));
    c.register("user", "fake", Manifest::parse(&text.replace("abi=1", "source=\"system\"\nabi=1")));
    let uri = Uri::parse("file:///a")?;
    let rows = c.matching(&uri, "text/plain");
    assert_eq!(rows.len(), 1);
    assert_eq!(
        (rows[0].source, rows[0].author, rows[0].version, rows[0].api_version),
        ("user", "Writer", "2.5", "1.0")
    );
    assert_eq!(rows[0].permissions, ["read:path", "spawn:basename"]);
    assert_eq!(c.rejected().len(), 2);
    assert!(
        c.rejected()[0].contains("obsolete: unsupported api_version"),
        "missing rejection reason"
    );
    Ok(())
}

#[test]
fn preview_is_explicit_in_changelog_and_rust_surface() {
    let changes = include_str!("../../../../CHANGELOG.md");
    assert!(
        changes
            .contains("Experimental extension contracts live in `hics_fm_api::unstable::actions`"),
        "missing experimental release note"
    );
    let host = crate::unstable::actions::ActionHost::default();
    assert!(!host.disabled("new"), "new host unexpectedly disabled");
}

#[test]
fn projection_checks_grants_before_reading_selection() -> Test {
    struct PathOnly;
    impl crate::unstable::actions::ActionSelection for PathOnly {
        fn local_path(&self) -> Option<&[u8]> {
            Some(b"/isolated/name")
        }
        fn encoded_uri(&self) -> &str {
            unreachable!("unexpected URI disclosure")
        }
    }
    let m = Manifest::parse(GOOD)?;
    let spec = m.action[0].command(&PathOnly, &m.plugin.permissions, &m.plugin.permissions)?;
    assert_eq!(spec.args.last(), Some(&OsString::from("/isolated/name")), "wrong path projection");
    let denied = m.action[0].command(&PathOnly, &m.plugin.permissions, &["spawn:basename".into()]);
    assert!(
        matches!(denied, Err(e) if e.kind()==io::ErrorKind::PermissionDenied),
        "missing path grant"
    );
    Ok(())
}

#[tokio::test]
async fn consent_belongs_to_one_action() -> Test {
    let source = GOOD.replace("permissions=[", "permissions=[\"spawn:printf\",\"read:uri\",");
    let catalog = catalog(&format!(
        "{source}{}",
        r#"
[[action]]
id="show"
title="Show"
mime=["text/*"]
schemes=["file"]
program="printf"
argv=[{selection="uri"}]
"#
    ));
    let uri = Uri::parse("file:///name")?;
    let rows = catalog.matching(&uri, "text/plain");
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].permissions, ["read:path", "spawn:basename"]);
    assert_eq!(rows[1].permissions, ["spawn:printf", "read:uri"]);
    for (index, row) in rows.iter().enumerate() {
        let own = row.permissions.to_vec();
        let other = rows[1 - index].permissions.to_vec();
        for wrong in [other.clone(), [own.clone(), other].concat(), [own.clone(), own].concat()] {
            let result = catalog.invoke_once("paths", row.action, &uri, "text/plain", &wrong).await;
            assert!(
                result.is_err_and(|e| e.kind() == io::ErrorKind::PermissionDenied),
                "incorrect grants accepted for {}",
                row.action
            );
        }
        let bytes =
            catalog.invoke_once("paths", row.action, &uri, "text/plain", row.permissions).await?;
        assert_eq!(bytes, if index == 0 { b"name\n".as_slice() } else { b"file:///name\n" });
    }
    Ok(())
}

#[test]
fn rejected_manifest_does_not_log_directory_name() -> Test {
    let root = tempfile::tempdir()?;
    let entry = root.path().join("fixture-secret-check");
    fs::create_dir(&entry)?;
    fs::write(entry.join("plugin.toml"), "invalid syntax")?;
    let mut c = Catalog::default();
    c.scan(root.path(), false)?;
    assert_eq!(c.rejected().len(), 1);
    assert!(!c.rejected()[0].contains("fixture-secret-check"), "private name in diagnostic");
    Ok(())
}

#[test]
fn manifest_input_has_wiping_owner() -> Test {
    fn requires_wipe<T: zeroize::ZeroizeOnDrop>(_: &T) {}
    let root = tempfile::tempdir()?;
    fs::create_dir(root.path().join("entry"))?;
    fs::write(root.path().join("entry/plugin.toml"), GOOD)?;
    let dir = File::open(root.path())?;
    let data = read_manifest(&dir, std::ffi::OsStr::new("entry"), false)?;
    requires_wipe(&data);
    assert_eq!(data.as_slice(), GOOD.as_bytes());
    Ok(())
}
