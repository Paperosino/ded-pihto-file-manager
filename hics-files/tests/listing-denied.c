// Inject exactly one directory-relative statx failure in the isolated CLI fixture.
#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <string.h>
#include <sys/stat.h>
int statx(int fd, const char *path, int flags, unsigned mask, struct statx *out) {
    if (fd >= 0 && !strcmp(path, "row-042")) {
        errno = EACCES;
        return -1;
    }
    int (*next)(int, const char *, int, unsigned, struct statx *) = dlsym(RTLD_NEXT, "statx");
    return next(fd, path, flags, mask, out);
}
