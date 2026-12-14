use super::*;

// Only run on the private bus provisioned by this test's own Python parent.
#[tokio::test]
async fn shared_expiry_on_private_bus() -> std::result::Result<(), Box<dyn std::error::Error>> {
    let Some(root) = std::env::var_os("HICS_GOA_FIXTURE") else { return Ok(()) };
    let root = std::path::PathBuf::from(root);
    assert!(root.starts_with("/var/tmp/dpfm"));
    let address = format!("unix:path={}", root.join("bus").display());
    assert_eq!(std::env::var("DBUS_SESSION_BUS_ADDRESS")?, address);
    let cancel = CancellationToken::new();
    let id = "/org/gnome/OnlineAccounts/Accounts/private_fixture";
    let first = tokio::spawn(watch_account(id.to_owned(), cancel.clone()));
    let second = tokio::spawn(watch_account(id.to_owned(), cancel.clone()));
    tokio::time::timeout(Duration::from_secs(5), async {
        first.await?;
        second.await?;
        Ok::<_, tokio::task::JoinError>(())
    })
    .await??;
    Ok(())
}
