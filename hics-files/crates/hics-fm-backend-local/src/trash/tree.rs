//! Descriptor-relative fallback copying for trash objects.
use super::*;
use crate::namespace::{beneath, opened};
use crate::trash_common::{pin_child, visit};
use rustix::fs::{Mode, OFlags};

/// Both path arguments are diagnostics only. A replaced parent cannot redirect the copy.
pub(super) fn copy(
    pin: &File,
    dir: &File,
    name: &CStr,
    source: &Path,
    target: &Path,
    created: &mut bool,
) -> Result<(), VfsError> {
    let mut tree = CopyTree { source, target, created, root: None };
    tree.insert(pin, dir, name, 0)?;
    opened(dir, c".", libc::O_DIRECTORY, 0)
        .and_then(|f| f.sync_all())
        .map_err(|e| io_error(e, target))
}

struct CopyTree<'a> {
    source: &'a Path,
    target: &'a Path,
    created: &'a mut bool,
    root: Option<(u64, u64)>,
}

impl CopyTree<'_> {
    fn insert(&mut self, pin: &File, dir: &File, name: &CStr, depth: u16) -> Result<(), VfsError> {
        let source = self.source;
        let target = self.target;
        let input_error = |e| io_error(e, source);
        let output_error = |e| io_error(e, target);
        let meta = pin.metadata().map_err(input_error)?;
        if meta.file_type().is_symlink() {
            let text =
                rustix::fs::readlinkat(pin, c"", Vec::new()).map_err(|e| input_error(e.into()))?;
            rustix::fs::symlinkat(text.as_c_str(), dir, name)
                .map_err(|e| output_error(e.into()))?;
            *self.created = true;
            return Ok(());
        }
        let output = if meta.is_file() {
            // The pin has already excluded special files. Never reopen the user-supplied path.
            let mut input = OpenOptions::new()
                .read(true)
                .open(format!("/proc/self/fd/{}", pin.as_raw_fd()))
                .map_err(input_error)?;
            let mut output = opened(
                dir,
                name,
                libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW,
                0o600,
            )
            .map_err(output_error)?;
            *self.created = true;
            io::copy(&mut input, &mut output).map_err(output_error)?;
            output
        } else if meta.is_dir() {
            if depth >= 128 || self.root == Some((meta.dev(), meta.ino())) {
                return Err(invalid("recursive trash destination or directory depth limit"));
            }
            rustix::fs::mkdirat(dir, name, Mode::from_raw_mode(0o700))
                .map_err(|e| output_error(e.into()))?;
            *self.created = true;
            let output = File::from(
                beneath(
                    dir,
                    name,
                    OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::RDONLY,
                    Mode::empty(),
                )
                .map_err(|e| output_error(e.into()))?,
            );
            let held = output.metadata().map_err(output_error)?;
            self.root.get_or_insert((held.dev(), held.ino()));
            visit(pin, source, |child, held| self.insert(&held, &output, child, depth + 1))?;
            output
        } else {
            return Err(invalid("special files cannot be copied into the fallback trash"));
        };
        // Ownership is not transferred. Never confer setuid/setgid on the new owner.
        output
            .set_permissions(fs::Permissions::from_mode(meta.mode() & 0o1777))
            .map_err(output_error)?;
        output.sync_all().map_err(output_error)?;
        let observed = pin_child(dir, name, target)?.metadata().map_err(output_error)?;
        let held = output.metadata().map_err(output_error)?;
        if (held.dev(), held.ino()) != (observed.dev(), observed.ino()) {
            return Err(invalid("trash destination changed during copy"));
        }
        Ok(())
    }
}
