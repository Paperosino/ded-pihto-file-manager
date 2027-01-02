#include <string_view>

int copyOwner();

#ifndef HICS_COPY_ONLY
#include "helper.h"
#include <linux/capability.h>
#include <sys/prctl.h>
#include <sys/syscall.h>

namespace {
// Refuse setuid launches. Drop capabilities before Qt creates any threads.
// Inaccessible directory contents are reported as failures, never bypass DAC.
bool restrictProcess() {
    if (getuid() != 0 || geteuid() != 0 || getgid() != getegid()) return false;
    __user_cap_header_struct header{_LINUX_CAPABILITY_VERSION_3, 0};
    __user_cap_data_struct caps[_LINUX_CAPABILITY_U32S_3]{};
    caps[0].effective = caps[0].permitted = 1U << CAP_CHOWN;
    return prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) == 0 &&
           syscall(SYS_capset, &header, caps) == 0 &&
           prctl(PR_SET_DUMPABLE, 0, 0, 0, 0) == 0;
}
}

#endif

int main(int argc, char **argv) {
    if (argc == 2 && std::string_view(argv[1]) == "--copy-owner") return copyOwner();
#ifdef HICS_COPY_ONLY
    return 1;
#else
    if (argc != 1 || !restrictProcess()) return 1;
    QCoreApplication app(argc, argv);
    auto bus = QDBusConnection::systemBus();
    ownership::Helper helper;
    if (!bus.registerVirtualObject(ownership::path, &helper) ||
        !bus.registerService(ownership::service)) return 1;
    return app.exec();
#endif
}
