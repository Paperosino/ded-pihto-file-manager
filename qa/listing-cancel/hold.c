// REQ-UX-003: hold one real directory-entry read inside the disposable GUI.
// Do not intercept arbitrary variadic syscalls or modify fixture files.
#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <stdatomic.h>
#include <string.h>
#include <sys/inotify.h>
#include <sys/stat.h>
#include <unistd.h>

static void mark(const char *path) {
    int fd = open(path, O_WRONLY | O_CLOEXEC | O_CREAT | O_EXCL, 0600);
    if (fd < 0 || close(fd) < 0) _exit(80);
}

static void wait_for_release(const char *blocked, const char *release) {
    int fd = inotify_init1(IN_CLOEXEC);
    if (fd < 0 || inotify_add_watch(fd, "/work", IN_CREATE | IN_MOVED_TO) < 0) _exit(81);
    mark(blocked);
    struct pollfd wait = {.fd = fd, .events = POLLIN};
    char events[4096];
    while (access(release, F_OK) != 0) {
        if (poll(&wait, 1, 15000) != 1 || !(wait.revents & POLLIN)
            || read(fd, events, sizeof(events)) <= 0) _exit(82);
    }
    close(fd);
}

int statx(int fd, const char *path, int flags, unsigned mask, struct statx *value) {
    static atomic_bool claimed, retried;
    int (*next)(int, const char *, int, unsigned, struct statx *) = dlsym(RTLD_NEXT, "statx");
    if (!next) _exit(83);
    int status = next(fd, path, flags, mask, value);
    int saved = errno;
    const int manual = status == 0 && strcmp(path, "file10.txt") == 0
        && access("/work/armed", F_OK) == 0;
    if (status == 0 && (manual || strcmp(path, "child.txt") == 0)
        && !atomic_exchange(&claimed, 1)) {
        wait_for_release("/work/blocked", "/work/release");
        mark("/work/released");
        // Simulate a vanished entry in the late F5 scan without an inotify
        // change. Publishing it would drop file10.txt from the complete list.
        if (manual) {
            errno = ENOENT;
            return -1;
        }
    } else if (manual && access("/work/retry-armed", F_OK) == 0
               && !atomic_exchange(&retried, 1)) {
        wait_for_release("/work/retry-blocked", "/work/retry-release");
        mark("/work/retry-released");
    }
    errno = saved;
    return status;
}
