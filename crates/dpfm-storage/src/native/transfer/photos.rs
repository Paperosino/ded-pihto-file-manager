use super::*;
use crate::StorageError::{Changed, Exists, Local, Unsupported};
use std::os::unix::fs::FileExt;

impl Browser {
    /// Import one device UTC day or all days (*) from the live camera folder.
    /// Returns counts of published, byte-identical and conflicting files.
    /// # Errors
    /// Device or local errors stop the batch without removing earlier publications.
    pub async fn import_by_day(
        &mut self,
        folder: &str,
        choice: &str,
        mut progress: impl FnMut(usize, usize) + Send,
    ) -> Result<(usize, usize, usize)> {
        let Transport::Camera(session) = &mut self.transport else { return Err(Unsupported) };
        import(session, local_path(folder)?, choice, &mut progress).await
    }
}

async fn import(
    session: &mut super::super::camera::Session,
    root: PathBuf,
    choice: &str,
    progress: &mut (dyn FnMut(usize, usize) + Send),
) -> Result<(usize, usize, usize)> {
    let plan = session.photo_plan(choice)?;
    let total = plan.len();
    let mut counts = (0, 0, 0);
    progress(0, total);
    let anchor = tokio::task::spawn_blocking(move || pin(&root, true).map(|fd| (root, fd)))
        .await
        .map_err(|_| Local)??;
    for (i, (index, day, name)) in plan.into_iter().enumerate() {
        let base = anchor.1.try_clone().map_err(|_| Local)?;
        let path = anchor.0.join(&day);
        let (parent, stage) = tokio::task::spawn_blocking(move || prepare(&base, &day))
            .await
            .map_err(|_| Local)??;
        let mut out = tokio::fs::File::from_std(stage);
        session.download(index, &mut out, &mut |_, _| {}).await?;
        out.flush().await.map_err(|_| Local)?;
        out.sync_all().await.map_err(|_| Local)?;
        let file = out.into_std().await;
        let result =
            tokio::task::spawn_blocking(move || match publish(&parent, &path, &file, &name) {
                Ok(()) => Ok(None),
                Err(Exists) => same(&parent, &name, &file).map(Some),
                Err(e) => Err(e),
            })
            .await
            .map_err(|_| crate::StorageError::Unconfirmed)??;
        match result {
            None => counts.0 += 1,
            Some(true) => counts.1 += 1,
            Some(false) => counts.2 += 1,
        }
        progress(i + 1, total);
    }
    Ok(counts)
}

const SAFE: ResolveFlags =
    ResolveFlags::BENEATH.union(ResolveFlags::NO_SYMLINKS).union(ResolveFlags::NO_XDEV);
fn prepare(base: &File, day: &str) -> Result<(File, File)> {
    match rustix::fs::mkdirat(base, day, Mode::RWXU) {
        Ok(()) => base.sync_all().map_err(|_| Local)?,
        Err(rustix::io::Errno::EXIST) => (),
        Err(_) => return Err(Local),
    }
    let dir = File::from(
        openat2(
            base,
            day,
            OFlags::DIRECTORY | OFlags::CLOEXEC | OFlags::RDONLY,
            Mode::empty(),
            SAFE,
        )
        .map_err(|_| Local)?,
    );
    let stage = openat2(
        &dir,
        ".",
        OFlags::TMPFILE | OFlags::RDWR | OFlags::CLOEXEC,
        Mode::RUSR | Mode::WUSR,
        SAFE,
    )
    .map_err(|_| Local)?;
    Ok((dir, File::from(stage)))
}

fn same(dir: &File, name: &str, stage: &File) -> Result<bool> {
    let lookup = || {
        openat2(dir, name, OFlags::PATH | OFlags::CLOEXEC, Mode::empty(), SAFE)
            .map(File::from)
            .map_err(|_| Changed)
    };
    let meta = lookup()?.metadata().map_err(|_| Local)?;
    if !meta.is_file() || meta.len() != stage.metadata().map_err(|_| Local)?.len() {
        return Ok(false);
    }
    let old = File::from(
        openat2(
            dir,
            name,
            OFlags::RDONLY | OFlags::NONBLOCK | OFlags::CLOEXEC | OFlags::NOCTTY,
            Mode::empty(),
            SAFE,
        )
        .map_err(|_| Changed)?,
    );
    let stamp = identity(&meta);
    if identity(&old.metadata().map_err(|_| Local)?) != stamp {
        return Err(Changed);
    }
    let mut a = vec![0; CHUNK];
    let mut b = vec![0; CHUNK];
    for pos in (0..meta.len()).step_by(CHUNK) {
        let n = usize::try_from((meta.len() - pos).min(CHUNK as u64)).map_err(|_| Local)?;
        let left = a.get_mut(..n).ok_or(Local)?;
        let right = b.get_mut(..n).ok_or(Local)?;
        old.read_exact_at(left, pos).map_err(|_| Changed)?;
        stage.read_exact_at(right, pos).map_err(|_| Local)?;
        if left != right {
            return Ok(false);
        }
    }
    if identity(&lookup()?.metadata().map_err(|_| Local)?) != stamp {
        return Err(Changed);
    }
    Ok(true)
}
