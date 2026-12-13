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
