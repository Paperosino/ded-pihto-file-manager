#include "admin.h"
#include "protocol.h"
#include <QCoreApplication>
#include <QDBusConnectionInterface>
#include <QDBusMessage>
#include <QDBusUnixFileDescriptor>
#include <cerrno>
#include <sys/mman.h>
#include <unistd.h>

int main(int argc, char **argv) {
    if (!getuid() || getuid() != geteuid() || getgid() != getegid()) return 1;
    QCoreApplication app(argc, argv);
    const auto args = app.arguments();
    if (argc != 3 || (args[1] != "etc" && args[1] != "share") || !ownership::validLeaf(args[2])) {
        fprintf(stderr, "Usage: hics-fm-admin-copy etc|share NAME < SOURCE (new file only, max 8 MiB)\n");
        return 2;
    }
    QByteArray data;
    char chunk[65536];
    for (;;) {
        const auto count = read(STDIN_FILENO, chunk, sizeof(chunk));
        if (count < 0 && errno == EINTR) continue;
        if (count < 0 || data.size() + count > ownership::maxPayload) {
            fprintf(stderr, "Input unreadable or larger than 8 MiB. No request sent.\n");
            return 3;
        }
        if (count == 0) break;
        data.append(chunk, count);
    }
    QDBusUnixFileDescriptor snapshot;
    snapshot.giveFileDescriptor(memfd_create("hics-admin-copy", MFD_CLOEXEC | MFD_ALLOW_SEALING));
    const auto fd = snapshot.fileDescriptor();
    if (fd < 0 || write(fd, data.constData(), data.size()) != data.size() ||
        fcntl(fd, F_ADD_SEALS, ownership::requiredSeals)) return 3;
    auto bus = QDBusConnection::systemBus();
    if (!bus.interface()) {
        fprintf(stderr, "System bus unavailable.\n");
        return 4;
    }
    const auto owner = bus.interface()->serviceOwner(ownership::service);
    if (!owner.isValid()) {
        fprintf(stderr, "Administrative helper unavailable.\n");
        return 4;
    }
    const auto uid = bus.interface()->serviceUid(owner.value());
    if (!uid.isValid() || uid.value() != 0) return 4;
    auto call = QDBusMessage::createMethodCall(owner.value(), ownership::path,
                                               ownership::interface, "Publish");
    call << QVariant::fromValue(snapshot) << uint(args[1] == "share") << args[2];
    fprintf(stderr, "admin-copy sender=%s\n", qPrintable(bus.baseService()));
    const auto reply = bus.call(call, QDBus::Block, 150000);
    if (reply.type() != QDBusMessage::ReplyMessage || reply.signature() != "suuuu") {
        fprintf(stderr, "Unknown outcome. Check destination before retrying.\n");
        return 5;
    }
    const auto status = reply.arguments().first().toString();
    fprintf(stderr, "admin-copy: %s\n", qPrintable(status));
    return status == "success" ? 0 : 6;
}
