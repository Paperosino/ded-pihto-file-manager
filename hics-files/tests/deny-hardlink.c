// Test-only filesystem fault for gui-crossfs-move.py. Only the two known
// destination names can fail. Anonymous staging inodes must publish normally.
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <unistd.h>

int linkat(int from, const char *src, int to, const char *name, int flags)
{
    if (to >= 0 && (flags & AT_SYMLINK_FOLLOW)
        && (!strcmp(name, "alias") || !strcmp(name, "body"))) {
        struct stat item;
        if (fstatat(from, src, &item, 0) == 0 && item.st_nlink > 0 && S_ISREG(item.st_mode)) {
            fprintf(stderr, "fixture EOPNOTSUPP on hardlink %s\n", name);
            errno = EOPNOTSUPP;
            return -1;
        }
    }
    return (int)syscall(SYS_linkat, from, src, to, name, flags);
}
