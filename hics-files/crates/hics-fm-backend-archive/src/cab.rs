//! Optional CAB fallback. No archive path, environment or writable directory
//! crosses the namespace boundary. bsdtar only transcodes stdin to USTAR.
use std::fs::File;
use std::io::{self, Seek, Write};
use std::os::unix::fs::FileExt;
use std::process::{Command, Stdio};

#[cfg(target_arch = "x86_64")]
fn policy() -> io::Result<File> {
    // Classic BPF sock_filter records in native byte order. Reject foreign
    // architectures before examining syscall numbers (x32 is not listed).
    const LD_ABS: u16 = 0x20;
    const JEQ: u16 = 0x15;
    const RET: u16 = 6;
    const AUDIT_ARCH_X86_64: u32 = 0xc000003e;
    let mut file = tempfile::tempfile_in("/var/tmp")?;
    let mut emit = |code: u16, yes: u8, no: u8, k: u32| -> io::Result<()> {
        file.write_all(&code.to_ne_bytes())?;
        file.write_all(&[yes, no])?;
        file.write_all(&k.to_ne_bytes())
    };
    emit(LD_ABS, 0, 0, 4)?;
    emit(JEQ, 1, 0, AUDIT_ARCH_X86_64)?;
    emit(RET, 0, 0, libc::SECCOMP_RET_KILL_PROCESS)?;
    emit(LD_ABS, 0, 0, 0)?;
    for syscall in [
        libc::SYS_read,
        libc::SYS_write,
        libc::SYS_close,
        libc::SYS_lseek,
        libc::SYS_pread64,
        libc::SYS_fstat,
        libc::SYS_fstatfs,
        libc::SYS_newfstatat,
        libc::SYS_openat,
        libc::SYS_access,
        libc::SYS_mmap,
        libc::SYS_munmap,
        libc::SYS_mprotect,
        libc::SYS_brk,
        libc::SYS_madvise,
        libc::SYS_arch_prctl,
        libc::SYS_set_tid_address,
        libc::SYS_set_robust_list,
        libc::SYS_rseq,
        libc::SYS_getrandom,
        libc::SYS_futex,
        libc::SYS_rt_sigaction,
        libc::SYS_rt_sigprocmask,
        libc::SYS_rt_sigreturn,
        libc::SYS_prlimit64,
        libc::SYS_geteuid,
        libc::SYS_gettid,
        libc::SYS_execve,
        libc::SYS_prctl,
        libc::SYS_capget,
        libc::SYS_capset,
        libc::SYS_dup,
        libc::SYS_landlock_create_ruleset,
        libc::SYS_landlock_add_rule,
        libc::SYS_landlock_restrict_self,
        libc::SYS_wait4,
        libc::SYS_exit_group,
        libc::SYS_exit,
    ] {
        emit(JEQ, 0, 1, u32::try_from(syscall).map_err(io::Error::other)?)?;
        emit(RET, 0, 0, libc::SECCOMP_RET_ALLOW)?;
    }
    emit(RET, 0, 0, libc::SECCOMP_RET_ERRNO | 1)?;
    file.rewind()?;
    Ok(file)
}

#[cfg(not(target_arch = "x86_64"))]
fn policy() -> io::Result<File> {
    Err(io::ErrorKind::Unsupported.into())
}

pub(super) fn spawn_decoder(source: File, len: u64) -> io::Result<std::process::Child> {
    let mut header = [0; 36];
    source.read_exact_at(&mut header, 0)?;
    if !header.starts_with(b"MSCF\0\0\0\0")
        || u64::from(u32::from_le_bytes(
            header.get(8..12).and_then(|v| v.try_into().ok()).ok_or(io::ErrorKind::InvalidData)?,
        )) != len
        || header.get(30).is_none_or(|b| b & 3 != 0)
    {
        return Err(io::ErrorKind::InvalidData.into());
    }
    // bwrap consumes the filter from descriptor 2 before setpriv runs.
    Command::new("/usr/bin/bwrap")
        .env_clear()
        .args([
            "--unshare-all",
            "--die-with-parent",
            "--new-session",
            "--cap-drop",
            "ALL",
            "--ro-bind",
            "/usr/lib",
            "/usr/lib",
            "--symlink",
            "usr/lib",
            "/lib",
            "--symlink",
            "usr/lib",
            "/lib64",
            "--ro-bind",
            "/usr/bin/bsdtar",
            "/usr/bin/bsdtar",
            "--ro-bind",
            "/usr/bin/setpriv",
            "/usr/bin/setpriv",
            "--ro-bind",
            "/usr/bin/prlimit",
            "/usr/bin/prlimit",
            "--seccomp",
            "2",
            "/usr/bin/prlimit",
            "--cpu=10",
            "--core=0",
            "--fsize=67108864",
            "--as=536870912",
            "--nofile=64",
            "--nproc=1",
            "--",
            "/usr/bin/setpriv",
            "--no-new-privs",
            "--landlock-access",
            "fs",
            "--landlock-rule",
            "path-beneath:execute,read-file:/usr/lib",
            "--landlock-rule",
            "path-beneath:execute,read-file:/usr/bin/bsdtar",
            "/usr/bin/bsdtar",
            "-cf",
            "-",
            "--format",
            "ustar",
            "@-",
        ])
        .stdin(source)
        .stdout(Stdio::piped())
        .stderr(policy()?)
        .spawn()
}
