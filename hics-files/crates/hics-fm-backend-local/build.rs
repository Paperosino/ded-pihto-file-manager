//! Locate the native POSIX ACL library before linking the local filesystem backend.
fn main() -> Result<(), Box<dyn std::error::Error>> {
    pkg_config::Config::new().atleast_version("2.3").probe("libacl")?;
    Ok(())
}
