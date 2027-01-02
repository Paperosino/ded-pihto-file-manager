#include "walk.h"

#include <cerrno>
#include <dirent.h>
#include <fcntl.h>
#include <linux/magic.h>
#include <linux/openat2.h>
#include <linux/xattr.h>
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

constexpr auto strict = RESOLVE_BENEATH | RESOLVE_NO_SYMLINKS | RESOLVE_NO_MAGICLINKS;

int beneath(int parent, const char* name, unsigned flags,
            unsigned resolve = strict | RESOLVE_NO_XDEV)
{
    open_how how{};
    how.flags = flags | O_CLOEXEC;
    how.resolve = resolve;
    for (unsigned attempt = 0;; ++attempt) {
        const int fd = static_cast<int>(syscall(SYS_openat2, parent, name, &how, sizeof(how)));
        if (fd >= 0 || errno != EAGAIN || attempt == 3) return fd;
    }
}

int descriptorTable(int root)
{
    File proc(beneath(root, "proc", O_PATH | O_DIRECTORY, strict));
    struct statfs fs{};
    if (proc.fd < 0 || fstatfs(proc.fd, &fs) || fs.f_type != PROC_SUPER_MAGIC) return -1;
    // thread-self is an ordinary kernel symlink. Remain on this procfs.
    return beneath(proc.fd, "thread-self/fd", O_PATH | O_DIRECTORY,
                   RESOLVE_BENEATH | RESOLVE_NO_MAGICLINKS | RESOLVE_NO_XDEV);
}

bool trustedMount(int root, int fd)
{
    // Reject descriptors from private/idmapped mounts, even on the same device.
    struct statx source{};
    if (statx(fd, "", AT_EMPTY_PATH | AT_STATX_DONT_SYNC, STATX_MNT_ID_UNIQUE, &source)
        || !(source.stx_mask & STATX_MNT_ID_UNIQUE))
        return false;
    for (const char* anchor : {".", "home", "var/tmp"}) {
        File dir(beneath(root, anchor, O_PATH | O_DIRECTORY, strict));
        struct statx mount{};
        if (dir.fd < 0 || statx(dir.fd, "", AT_EMPTY_PATH | AT_STATX_DONT_SYNC,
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

int validate(int table, int fd, uid_t caller, struct stat& st)
{
    if (fstat(fd, &st))
        return errno;
    if (st.st_uid != caller || (st.st_mode & (S_ISUID | S_ISGID))
        || (!S_ISREG(st.st_mode) && !S_ISDIR(st.st_mode))
        || !st.st_nlink || (S_ISREG(st.st_mode) && st.st_nlink != 1))
        return EPERM;
    // AT_EMPTY_PATH cannot read attributes from O_PATH. Inspect the
    // kernel-generated link in this task's pinned table, then query only
    // this live numeric descriptor. No sender-controlled path or reopen.
    const auto number = std::to_string(fd);
    File link(beneath(table, number.c_str(), O_PATH | O_NOFOLLOW));
    struct stat entry{};
    if (link.fd < 0 || fstat(link.fd, &entry) || !S_ISLNK(entry.st_mode)) return EPERM;
    xattr_args args{};
    if (syscall(SYS_getxattrat, table, number.c_str(), 0, "security.capability",
                &args, sizeof(args)) >= 0) return EPERM;
    return errno == ENODATA ? 0 : errno;
}

struct Traversal {
    uid_t caller, uid;
    gid_t gid;
    bool recursive;
    const std::function<bool()>& stop;
    Result result{};
    File root{open("/", O_PATH | O_DIRECTORY | O_CLOEXEC)};
    File table{descriptorTable(root.fd)};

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
        if (int error = validate(table.fd, fd, caller, st))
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
        if (int error = validate(table.fd, fd, caller, st))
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
    File root(open("/", O_PATH | O_DIRECTORY | O_CLOEXEC));
    File table(descriptorTable(root.fd));
    const int flags = fcntl(fd, F_GETFL);
    struct stat st{};
    return caller && caller != uid_t(-1) && flags >= 0 && (flags & O_PATH)
        && table.fd >= 0 && trustedMount(root.fd, fd) && !validate(table.fd, fd, caller, st);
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
        || flags < 0 || !(flags & O_PATH) || traversal.table.fd < 0
        || !trustedMount(traversal.root.fd, fd))
        traversal.fail(EPERM);
    else
        traversal.visit(fd, 0);
    return traversal.result;
}

} // namespace ownership
