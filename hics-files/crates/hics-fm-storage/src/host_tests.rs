use super::{Result, admission::HostLease};
#[test]
fn host_budget_survives_worker_and_ignores_port_path_and_scheme() -> Result<()> {
    let reserve = |s: &str| HostLease::reserve(&super::native::endpoint(s)?);
    let first = reserve("sftp://TEAM.invalid.:222/a")?;
    let worker = first.clone();
    let _second = reserve("ftp://team.invalid/b")?;
    drop(first);
    assert_eq!(reserve("davs://team.invalid/").err(), Some("backendUnavailable"));
    let _other = reserve("davs://other.invalid/")?;
    drop(worker);
    let _again = reserve("sftp://team.invalid/")?;
    Ok(())
}

#[cfg(feature = "native-sftp")]
#[test]
fn stalled_ssh_keeps_its_host_and_socket_reservations() -> Result<()> {
    let reserve = |s: &str| HostLease::reserve(&super::native::endpoint(s)?);
    let first = reserve("sftp://recovery.invalid/a")?;
    let second = reserve("sftp://RECOVERY.invalid.:2200/b")?;
    let stalled = first.ssh()?;
    let retry = first.ssh()?;
    assert_eq!(second.ssh().err(), Some("backendUnavailable"));
    drop(first);
    drop(retry);
    let active = second.ssh()?;
    assert_eq!(reserve("ftp://recovery.invalid/c").err(), Some("backendUnavailable"));
    assert_eq!(second.ssh().err(), Some("backendUnavailable"));
    drop(stalled);
    let _again = reserve("sftp://recovery.invalid/c")?.ssh()?;
    drop(active);
    Ok(())
}
