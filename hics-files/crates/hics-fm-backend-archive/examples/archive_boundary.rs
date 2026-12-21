//! Exercise the real extraction boundary inside a private mount namespace.
use hics_fm_backend_archive::{Address, Archive, ExtractionOptions};
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_vfs::OpContext;
use std::{fs::File, io, path::PathBuf, process::Command};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let base = PathBuf::from(std::env::args_os().nth(1).ok_or("missing fixture")?);
    let ctx = OpContext::new(DirGeneration(1));
    let root = base.join("root");
    let file = Uri::from_absolute_bytes(base.join("boundary.tar").as_os_str().as_encoded_bytes())?;
    let addr = Address::parse(Address::container_root(&file)?.as_str(), 2)?;
    let plan = Archive::open(addr)?.plan(ExtractionOptions::default(), &ctx)?;
    let mut mounted = false;
    let result = plan.write(&File::open(&root)?, &ctx, |step| {
        if step.directory() && step.path() == b"nested" {
            if !Command::new("mount")
                .arg("--bind")
                .arg(base.join("foreign"))
                .arg(root.join("nested"))
                .status()?
                .success()
            {
                return Err(io::Error::other("bind failed"));
            }
            mounted = true;
        }
        Ok(())
    });
    let err = result.err().ok_or("crossed mount")?;
    use hics_fm_backend_archive::Error;
    if mounted
        && matches!(&err, Error::Member{index:2,source} if matches!(source.as_ref(),Error::System(rustix::io::Errno::XDEV)))
    {
        println!("PASS mount boundary");
        return Ok(());
    }
    Err(err.into())
}
