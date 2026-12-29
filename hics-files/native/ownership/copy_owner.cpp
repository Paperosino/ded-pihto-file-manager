// The copy path never calls the privileged service. Preserve only ownership
// already obtainable by this user, including a supplementary source group.
#include <cerrno>
#include <fcntl.h>
#include <linux/capability.h>
#include <sys/prctl.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <unistd.h>

namespace {
bool ordinaryUser()
{
    uid_t r, e, s;
    gid_t gr, ge, gs;
    if (getresuid(&r, &e, &s) || !r || r != e || r != s
        || getresgid(&gr, &ge, &gs) || gr != ge || gr != gs)
        return false;
    __user_cap_header_struct header{_LINUX_CAPABILITY_VERSION_3, 0};
    __user_cap_data_struct caps[_LINUX_CAPABILITY_U32S_3]{};
    if (syscall(SYS_capget, &header, caps)) return false;
    for (auto& cap : caps) {
        if (cap.effective || cap.permitted) return false;
        cap.inheritable = 0;
    }
    // A desktop may retain an inactive inheritable set. Discard it too.
    if (syscall(SYS_capset, &header, caps) || syscall(SYS_capget, &header, caps)) return false;
    for (const auto& cap : caps)
        if (cap.effective || cap.permitted || cap.inheritable) return false;
    return true;
}
}

// fd 0 is the private output, fd 1 the read-only source. Never write data
// to either descriptor. Return 1 for protocol errors and 1+errno for I/O.
int copyOwner()
{
    if (prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) || prctl(PR_SET_DUMPABLE, 0, 0, 0, 0)
        || close_range(3, ~0U, 0) || !ordinaryUser()) return 1;
    constexpr int target = STDIN_FILENO, source = STDOUT_FILENO;
    const int destFlags = fcntl(target, F_GETFL);
    const int srcFlags = fcntl(source, F_GETFL);
    if (destFlags < 0 || srcFlags < 0 || (destFlags & (O_ACCMODE | O_APPEND)) != O_RDWR
        || (srcFlags & (O_PATH | O_ACCMODE)) != O_RDONLY) return 1;
    struct stat input{}, output{};
    if (fstat(source, &input) || fstat(target, &output)) return 1 + errno;
    if (!S_ISREG(input.st_mode) || !S_ISREG(output.st_mode)
        || (input.st_dev == output.st_dev && input.st_ino == output.st_ino)
        || output.st_uid != geteuid() || output.st_nlink > 1 || (output.st_mode & 07177)
        || input.st_uid == uid_t(-1) || input.st_gid == gid_t(-1)) return 1;
    if (fchown(target, input.st_uid, input.st_gid)) return 1 + errno;
    struct stat after{};
    if (fstat(target, &after)) return 1 + errno;
    if (after.st_dev != output.st_dev || after.st_ino != output.st_ino
        || after.st_uid != input.st_uid || after.st_gid != input.st_gid
        || after.st_nlink != output.st_nlink || (after.st_mode & 07177)) return 1 + ESTALE;
    return 0;
}
