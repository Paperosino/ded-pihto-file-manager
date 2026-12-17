// Test fixture for the positive capability path on hosts where unprivileged tests
// cannot set security.capability. Only the disposable file carrying the smoke test's
// byte-name marker is affected. The returned V2 value is valid Linux xattr data:
// effective flag, several permitted names (including cap_checkpoint_restore above bit 31),
// and two inheritable names, so narrow-window wrapping and state labels are exercised.
#define _GNU_SOURCE
#include <errno.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/syscall.h>
#include <sys/xattr.h>
#include <unistd.h>

static const unsigned char short_capability[20] = {
    0x01, 0x00, 0x00, 0x02, /* effective V2 */
    0x80, 0x00, 0x00, 0x00, /* permitted: cap_setuid */
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00
};
static const unsigned char long_capability[20] = {
    0x01, 0x00, 0x00, 0x02, /* effective V2 */
    0x00, 0x00, 0x00, 0x00, /* no permitted bits below capability 32 */
    0x00, 0x00, 0x00, 0x00,
    0x00, 0x01, 0x00, 0x00, /* permitted word 1: cap_checkpoint_restore */
    0x00, 0x00, 0x00, 0x00
};
static const unsigned char capability[20] = {
    0x01, 0x00, 0x00, 0x02, /* VFS_CAP_REVISION_2 | VFS_CAP_FLAGS_EFFECTIVE */
    0x80, 0x04, 0x20, 0x80, /* permitted word 0: setuid, net_bind_service, sys_admin, setfcap */
    0x04, 0x04, 0x00, 0x00, /* inheritable word 0: dac_read_search, net_bind_service */
    0x00, 0x01, 0x00, 0x00, /* permitted word 1: checkpoint_restore (capability 40) */
    0x00, 0x00, 0x00, 0x00  /* inheritable word 1 */
};

ssize_t fgetxattr(int fd, const char *name, void *data, size_t size)
{
    if (!strcmp(name, "security.capability")
        && syscall(SYS_fgetxattr, fd, "user.test-\xff", NULL, 0) >= 0) {
        const char *error = getenv("HICS_FM_TEST_CAPABILITY_ERROR");
        if (error) {
            if (!strcmp(error, "unsupported")) { errno = EOPNOTSUPP; return -1; }
            if (!strcmp(error, "denied")) { errno = EACCES; return -1; }
            if (!strcmp(error, "unreadable")) { errno = EIO; return -1; }
            if (!strcmp(error, "invalid")) {
                static const unsigned char invalid[20] = {0};
                if (size && size < 20) { errno = ERANGE; return -1; }
                if (size) memcpy(data, invalid, 20);
                return 20;
            }
        }
        const char *variant = getenv("HICS_FM_TEST_CAPABILITY_VARIANT");
        const unsigned char *value = capability;
        if (variant && !strcmp(variant, "short"))
            value = short_capability;
        else if (variant && !strcmp(variant, "long"))
            value = long_capability;
        if (size && size < 20) {
            errno = ERANGE;
            return -1;
        }
        if (size) {
            memcpy(data, value, 20);
            fputs("fixture: returned synthetic file capability\n", stderr);
        }
        return 20;
    }
    return syscall(SYS_fgetxattr, fd, name, data, size);
}
