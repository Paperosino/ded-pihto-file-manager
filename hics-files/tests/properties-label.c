// Test fixture for the positive label path on hosts without SELinux.
// Only the disposable file carrying the smoke test's byte-name marker is affected.
#define _GNU_SOURCE
#include <errno.h>
#include <stdio.h>
#include <string.h>
#include <sys/syscall.h>
#include <sys/xattr.h>
#include <unistd.h>

ssize_t fgetxattr(int fd, const char *name, void *data, size_t size)
{
    static const char label[] = "fixture_u:object_r:hics_test_t:s0";
    if (!strcmp(name, "security.selinux")
        && syscall(SYS_fgetxattr, fd, "user.test-\xff", NULL, 0) >= 0) {
        if (size && size < sizeof(label)) {
            errno = ERANGE;
            return -1;
        }
        if (size) {
            memcpy(data, label, sizeof(label));
            fputs("fixture: returned synthetic SELinux context\n", stderr);
        }
        return sizeof(label);
    }
    return syscall(SYS_fgetxattr, fd, name, data, size);
}
