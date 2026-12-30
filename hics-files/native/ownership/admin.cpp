#include "admin.h"
#include "auth.h"
#include <QCryptographicHash>
#include <linux/magic.h>
#include <linux/openat2.h>
#include <sys/stat.h>
#include <sys/statfs.h>
#include <sys/syscall.h>
#include <unistd.h>

namespace ownership {
namespace {
struct Fd {
    int value;
    ~Fd() { if (value >= 0) close(value); }
};
int confined(int dir, const char *name, int flags, int mode = 0) {
    open_how how{};
    how.flags = flags | O_CLOEXEC;
    how.mode = mode;
    how.resolve = RESOLVE_BENEATH | RESOLVE_NO_MAGICLINKS | RESOLVE_NO_SYMLINKS | RESOLVE_NO_XDEV;
    for (int i = 0; i < 4; ++i) {
        int fd = syscall(SYS_openat2, dir, name, &how, sizeof(how));
        if (fd >= 0 || errno != EAGAIN) return fd;
    }
    return -1;
}
bool trusted(int fd) {
    struct stat s{};
    return fstat(fd, &s) == 0 && S_ISDIR(s.st_mode) && s.st_uid == 0 &&
           (s.st_mode & (S_IWGRP | S_IWOTH | S_ISGID)) == 0;
}
}

// The directory is selected by an enum. No user-supplied path, mode or
// ownership ever reaches an open call in the privileged process.
QString publish(const QString &sender, int fd, uint area, const QString &name,
                const std::atomic_bool &stop) {
    if (area > 1 || !validLeaf(name) || stop || !active(sender)) return "denied";
    struct stat s{};
    struct statfs fs{};
    if (fstat(fd, &s) || !S_ISREG(s.st_mode) || s.st_nlink != 0 ||
        fstatfs(fd, &fs) || fs.f_type != TMPFS_MAGIC ||
        fcntl(fd, F_GET_SEALS) != requiredSeals || fstat(fd, &s) ||
        s.st_size < 0 || s.st_size > maxPayload) return "denied";
    QByteArray data(s.st_size, Qt::Uninitialized);
    if (pread(fd, data.data(), data.size(), 0) != data.size()) return "failed";
    const QString target = (area ? QStringLiteral("/usr/local/share/") : QStringLiteral("/etc/")) + name;
    const auto hash = QCryptographicHash::hash(data, QCryptographicHash::Sha256).toHex();
    if (!authorizePublish(sender, target, QString::fromLatin1(hash), data.size(), stop) ||
        stop || !active(sender)) return "denied";

    Fd root{open("/", O_PATH | O_DIRECTORY | O_CLOEXEC)};
    if (!trusted(root.value)) return "failed";
    int parent = root.value;
    Fd usr{-1}, local{-1};
    if (area) {
        usr.value = confined(parent, "usr", O_PATH | O_DIRECTORY);
        if (!trusted(usr.value)) return "failed";
        local.value = confined(usr.value, "local", O_PATH | O_DIRECTORY);
        if (!trusted(local.value)) return "failed";
        parent = local.value;
    }
    Fd dir{confined(parent, area ? "share" : "etc", O_RDONLY | O_DIRECTORY)};
    if (!trusted(dir.value)) return "failed";
    Fd tmp{confined(dir.value, ".", O_TMPFILE | O_WRONLY, 0600)};
    if (tmp.value < 0 || write(tmp.value, data.constData(), data.size()) != data.size() ||
        fchmod(tmp.value, 0600) || fsync(tmp.value)) return "failed";
    if (stop || !active(sender) || stop) return "cancelled";
    if (linkat(tmp.value, "", dir.value, name.toLatin1().constData(), AT_EMPTY_PATH))
        return errno == EEXIST ? "occupied" : "failed";
    return fsync(dir.value) == 0 ? "success" : "published-unsynced";
}
}
