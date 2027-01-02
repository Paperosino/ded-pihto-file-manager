// Loaded only inside the private bwrap root. Record the original kernel
// buffers before main(), including empty arguments. Never copy env values.
#include <fcntl.h>
#include <stdio.h>
#include <string.h>
#include <sys/auxv.h>
#include <unistd.h>

__attribute__((constructor)) static void record_entry(void) {
    const char *path = (const char *)getauxval(AT_EXECFN);
    if (!path) _exit(125);
    if (!strcmp(path, "/usr/bin/env") || !strcmp(path, "/usr/bin/strace")) return;
    char name[64], bytes[8192];
    snprintf(name, sizeof name, "/work/trace/entry.%ld", (long)getpid());
    int fd = open(name, O_CREAT | O_EXCL | O_WRONLY | O_CLOEXEC, 0600);
    int env = open("/proc/self/environ", O_RDONLY | O_CLOEXEC);
    int args = open("/proc/self/cmdline", O_RDONLY | O_CLOEXEC);
    if (fd < 0 || env < 0 || args < 0) _exit(125);
    ssize_t n = read(env, bytes, 1);
    if (n < 0 || dprintf(fd, "%s%c%d%c", path, 0, (int)n, 0) < 0) _exit(125);
    while ((n = read(args, bytes, sizeof bytes)) > 0)
        if (write(fd, bytes, n) != n) _exit(125);
    if (n < 0 || close(fd)) _exit(125);
    close(args);
    close(env);
}
