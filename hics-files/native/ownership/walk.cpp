#include "walk.h"

#include <cerrno>
#include <dirent.h>
#include <fcntl.h>
#include <linux/magic.h>
#include <linux/openat2.h>
#include <sys/xattr.h>
#include <string>
#include <memory>
#include <string_view>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/vfs.h>
#include <unistd.h>

namespace ownership {
namespace {

constexpr uint32_t maxObjects = 100000;
constexpr unsigned maxDepth = 128;

struct File {
    int fd;
    explicit File(int fd) : fd(fd) {}
    File(const File&) = delete;
    File& operator=(const File&) = delete;
    ~File() { if (fd >= 0) close(fd); }
};

bool trustedMount(int fd)
{
    // Reject descriptors from private/idmapped mounts, even on the same device.
    struct statx source{};
    if (statx(fd, "", AT_EMPTY_PATH | AT_STATX_DONT_SYNC, STATX_MNT_ID_UNIQUE, &source)
        || !(source.stx_mask & STATX_MNT_ID_UNIQUE))
        return false;
    for (const char* anchor : {"/", "/home", "/var/tmp"}) {
        struct statx mount{};
        if (statx(AT_FDCWD, anchor, AT_SYMLINK_NOFOLLOW | AT_NO_AUTOMOUNT,
                  STATX_MNT_ID_UNIQUE | STATX_TYPE, &mount)
            || !(mount.stx_mask & STATX_MNT_ID_UNIQUE) || !S_ISDIR(mount.stx_mode)
            || mount.stx_mnt_id != source.stx_mnt_id)
            continue;
        struct statfs fs{};
        return !fstatfs(fd, &fs) && (fs.f_type == BTRFS_SUPER_MAGIC
            || fs.f_type == EXT4_SUPER_MAGIC || fs.f_type == XFS_SUPER_MAGIC
            || fs.f_type == F2FS_SUPER_MAGIC);
    }
    return false;
}

int validate(int fd, uid_t caller, struct stat& st)
{
    if (fstat(fd, &st))
        return errno;
    if (st.st_uid != caller || (st.st_mode & (S_ISUID | S_ISGID))
        || (!S_ISREG(st.st_mode) && !S_ISDIR(st.st_mode))
        || !st.st_nlink || (S_ISREG(st.st_mode) && st.st_nlink != 1))
        return EPERM;
    // Linux rejects getxattrat(AT_EMPTY_PATH) on O_PATH. Query the pinned
    // descriptor through the helper's own procfs link. Never readlink,
    // reopen the file, or resolve any name supplied by the sender.
    const auto link = "/proc/self/fd/" + std::to_string(fd);
    if (getxattr(link.c_str(), "security.capability", nullptr, 0) >= 0)
        return EPERM;
    return errno == ENODATA ? 0 : errno;
}

int beneath(int parent, const char* name, unsigned flags)
{
    open_how how{};
    how.flags = flags | O_CLOEXEC;
    how.resolve = RESOLVE_BENEATH | RESOLVE_NO_SYMLINKS | RESOLVE_NO_MAGICLINKS
                  | RESOLVE_NO_XDEV;
    return static_cast<int>(syscall(SYS_openat2, parent, name, &how, sizeof(how)));
}

struct Traversal {
    uid_t caller, uid;
    gid_t gid;
    bool recursive;
    const std::function<bool()>& stop;
    Result result{};

    void fail(int error)
    {
        ++result.failed;
        if (!result.firstError)
            result.firstError = error;
    }

    bool interrupted()
    {
        if (!result.limited && !result.cancelled && stop && stop())
            result.cancelled = true;
        return result.cancelled || result.limited;
    }

    int children(int fd, unsigned depth)
    {
        const int stream = beneath(fd, ".", O_DIRECTORY | O_RDONLY);
        if (stream < 0)
            return errno;
        const auto closeDir = [](DIR* d) { closedir(d); };
        std::unique_ptr<DIR, decltype(closeDir)> directory(fdopendir(stream), closeDir);
        if (!directory) {
            const int error = errno;
            close(stream);
            return error;
        }
        while (!interrupted()) {
            errno = 0;
            const auto* entry = readdir(directory.get());
            if (!entry)
                return errno;
            std::string_view name(entry->d_name);
            if (name == "." || name == "..")
                continue;
            if (result.visited == maxObjects) {
                result.limited = true;
                break;
            }
            // Even vanished or rejected entries consume the budget.
            ++result.visited;
            if (name.empty() || name.find('/') != name.npos) {
                fail(EINVAL);
                continue;
            }
            File child(beneath(fd, entry->d_name, O_PATH));
            if (child.fd < 0)
                fail(errno);
            else
                visit(child.fd, depth + 1);
        }
        return 0;
    }

    void visit(int fd, unsigned depth)
    {
        struct stat st{};
        if (int error = validate(fd, caller, st))
            return fail(error);
        if (recursive && S_ISDIR(st.st_mode)) {
            if (depth >= maxDepth)
                return fail(EOVERFLOW);
            if (int error = children(fd, depth))
                return fail(error);
        }
        // Postorder: never hand a directory over before visiting its children.
        if (interrupted()) {
            ++result.skipped;
            return;
        }
        if (int error = validate(fd, caller, st))
            return fail(error);
        if (st.st_uid == uid && st.st_gid == gid) {
            ++result.skipped;
            return;
        }
#ifdef HICS_OWNERSHIP_TEST
        const int rc = simulateChange(fd, uid, gid);
#else
        const int rc = fchownat(fd, "", uid, gid, AT_EMPTY_PATH | AT_SYMLINK_NOFOLLOW);
#endif
        if (rc)
            fail(errno);
        else
            ++result.changed;
    }
};

} // namespace

bool eligible(int fd, uid_t caller)
{
    const int flags = fcntl(fd, F_GETFL);
    struct stat st{};
    return caller && caller != uid_t(-1) && flags >= 0 && (flags & O_PATH)
        && trustedMount(fd) && !validate(fd, caller, st);
}

#ifdef HICS_OWNERSHIP_TEST
Result walkForTest(
#else
Result walk(
#endif
            int fd, uid_t caller, uid_t uid, gid_t gid, bool recursive,
            const std::function<bool()>& cancelled)
{
    Traversal traversal{caller, uid, gid, recursive, cancelled};
    if (traversal.interrupted())
        return traversal.result;
    ++traversal.result.visited;
    const int flags = fcntl(fd, F_GETFL);
    if (!uid || !gid || !caller || caller == uid_t(-1) || uid == uid_t(-1) || gid == gid_t(-1)
        || flags < 0 || !(flags & O_PATH) || !trustedMount(fd))
        traversal.fail(EPERM);
    else
        traversal.visit(fd, 0);
    return traversal.result;
}

} // namespace ownership
