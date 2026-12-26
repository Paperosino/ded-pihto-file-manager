//! Linux/glibc spawn boundary for desktop launchers. No shell or global cwd change.
use std::{
    ffi::{CString, OsString},
    io,
    mem::MaybeUninit,
    os::unix::ffi::OsStrExt,
    path::Path,
    ptr,
};

fn checked(rc: i32) -> io::Result<()> {
    if rc == 0 { Ok(()) } else { Err(io::Error::from_raw_os_error(rc)) }
}

struct Actions(libc::posix_spawn_file_actions_t);
impl Drop for Actions {
    fn drop(&mut self) {
        // SAFETY: constructed only after successful init, destroyed once.
        unsafe {
            libc::posix_spawn_file_actions_destroy(&mut self.0);
        }
    }
}

/// Spawn an absolute program, passing only the supplied environment. Caller reaps the PID.
#[must_use = "observe the child id or propagate the launch error"]
pub fn spawn_desktop(argv: &[OsString], env: &[OsString], cwd: Option<&Path>) -> io::Result<i32> {
    if !argv.first().is_some_and(|p| Path::new(p).is_absolute())
        || cwd.is_some_and(|p| !p.is_absolute())
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let encode = |words: &[OsString]| {
        words.iter().map(|s| CString::new(s.as_bytes())).collect::<Result<Vec<_>, _>>()
    };
    let args = encode(argv)?;
    let vars = encode(env)?;
    let pointers = |strings: &[CString]| {
        strings.iter().map(|s| s.as_ptr().cast_mut()).chain([ptr::null_mut()]).collect::<Vec<_>>()
    };
    let args_ptr = pointers(&args);
    let vars_ptr = pointers(&vars);
    let dir = cwd.map(|p| CString::new(p.as_os_str().as_bytes())).transpose()?;
    let mut raw = MaybeUninit::uninit();
    // SAFETY: writable uninitialised storage, consumed only after init succeeds.
    checked(unsafe { libc::posix_spawn_file_actions_init(raw.as_mut_ptr()) })?;
    // SAFETY: init returned zero.
    let mut actions = Actions(unsafe { raw.assume_init() });
    let mut pid = 0;
    // SAFETY: the initialized actions and all nul-terminated buffers outlive spawn.
    // glibc consumes argv/envp synchronously and never mutates their strings.
    unsafe {
        checked(libc::posix_spawn_file_actions_addopen(
            &mut actions.0,
            0,
            c"/dev/null".as_ptr(),
            libc::O_RDONLY,
            0,
        ))?;
        checked(libc::posix_spawn_file_actions_addclosefrom_np(&mut actions.0, 3))?;
        if let Some(path) = dir {
            checked(libc::posix_spawn_file_actions_addchdir_np(&mut actions.0, path.as_ptr()))?;
        }
        checked(libc::posix_spawn(
            &mut pid,
            args.first().ok_or(io::ErrorKind::InvalidInput)?.as_ptr(),
            &actions.0,
            ptr::null(),
            args_ptr.as_ptr(),
            vars_ptr.as_ptr(),
        ))?;
    }
    Ok(pid)
}
