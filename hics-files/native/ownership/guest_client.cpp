// Disposable KVM guest only. No fallback to a host bus or direct mutation.
#include "protocol.h"
#include <QCoreApplication>
#include <QDBusConnectionInterface>
#include <QDBusMessage>
#include <QDBusPendingCallWatcher>
#include <QDBusReply>
#include <QDBusUnixFileDescriptor>
#include <QDir>
#include <QFile>
#include <cstdio>
#include <fcntl.h>
#include <linux/openat2.h>
#include <poll.h>
#include <sys/inotify.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <unistd.h>

namespace {
int fail(const char *reason)
{
    std::fprintf(stderr, "FAIL ownership-guest %s\n", reason);
    return 1;
}

bool lockDuringWalk(int watch, int raw, const QDBusConnection &bus, const QDBusPendingCallWatcher &pending)
{
    // Trigger only on a real child transfer. The guest session script unlocks
    // after checking the result. No Cancel call is issued by this client.
    pollfd ready{watch, POLLIN, 0};
    alignas(inotify_event) char buffer[4096];
    if (poll(&ready, 1, 30000) != 1 || !(ready.revents & POLLIN)) return false;
    const auto size = read(watch, buffer, sizeof(buffer));
    const auto *event = reinterpret_cast<const inotify_event *>(buffer);
    struct stat child{};
    if (size < static_cast<ssize_t>(sizeof(inotify_event)) || !(event->mask & IN_ATTRIB)
        || !event->len || event->len > size - sizeof(inotify_event)
        || fstatat(raw, event->name, &child, AT_SYMLINK_NOFOLLOW)
        || !S_ISREG(child.st_mode) || child.st_uid != 2102 || child.st_gid != 2102
        || pending.isFinished()) return false;
    const auto service = QStringLiteral("org.freedesktop.login1");
    const auto path = QStringLiteral("/org/freedesktop/login1/session/self");
    const auto session = QStringLiteral("org.freedesktop.login1.Session");
    auto lock = QDBusMessage::createMethodCall(service, path, session, QStringLiteral("SetLockedHint"));
    lock << true;
    if (bus.call(lock, QDBus::Block, 3000).type() != QDBusMessage::ReplyMessage) return false;
    auto readSession = QDBusMessage::createMethodCall(service, path,
        QStringLiteral("org.freedesktop.DBus.Properties"), QStringLiteral("GetAll"));
    readSession << session;
    const QDBusReply<QVariantMap> properties = bus.call(readSession, QDBus::Block, 3000);
    const auto locked = properties.value().value(QStringLiteral("LockedHint"));
    return properties.isValid() && locked.typeId() == QMetaType::Bool && locked.toBool();
}

}

int main(int argc, char **argv)
{
    QFile cmdline("/proc/cmdline");
    if (argc != 5 || !getuid() || getuid() != geteuid() || getgid() != getegid()
        || !cmdline.open(QIODevice::ReadOnly)
        || !cmdline.readAll().simplified().split(' ').contains("hics_ownership_test=1"))
        return fail("expected unprivileged guest and MODE PATH UID GID");

    QCoreApplication app(argc, argv);
    const auto args = app.arguments();
    if (args.size() != 5) return fail("argument count");
    const auto mode = args.at(1);
    const auto file = args.at(2);
    const auto root = QStringLiteral("/var/tmp/ownership-fixture");
    const uint uid = args.at(3).toUInt(), gid = args.at(4).toUInt();
    if (mode != "allow" && mode != "deny" && mode != "path"
        && mode != "recursive" && mode != "cancel" && mode != "prompt-cancel"
        && mode != "revoke" && mode != "seed" && mode != "large" && mode != "count")
        return fail("unknown test");
    if ((file != root && !file.startsWith(root + '/')) || QDir::cleanPath(file) != file
        || QString::number(uid) != args.at(3) || QString::number(gid) != args.at(4))
        return fail("invalid fixture or IDs");

    open_how how{};
    how.flags = O_PATH | O_CLOEXEC;
    how.resolve = RESOLVE_NO_SYMLINKS | RESOLVE_NO_MAGICLINKS;
    const auto bytes = QFile::encodeName(file);
    const int raw = syscall(SYS_openat2, AT_FDCWD, bytes.constData(), &how, sizeof(how));
    if (raw < 0) {
        std::perror("openat2 fixture");
        return 1;
    }
    QDBusUnixFileDescriptor fd;
    fd.giveFileDescriptor(raw);
    struct stat before{}, after{};
    if (fstat(raw, &before) || (!S_ISREG(before.st_mode) && !S_ISDIR(before.st_mode))
        || (mode == "recursive" && !S_ISDIR(before.st_mode)))
        return fail("unexpected fixture type");

    const bool revokeTree = file == root + "/revoke";
    auto verifyTree = [&](unsigned expected) {
        unsigned moved = 0;
        for (unsigned i = 0; i < 200000; ++i) {
            const auto leaf = QByteArray::number(i);
            if (mode == "seed") {
                const int child = openat(raw, leaf.constData(), O_CREAT | O_EXCL | O_CLOEXEC | O_WRONLY, 0600);
                if (child < 0 || close(child)) return fail("cannot create large tree");
            }
            struct stat st{};
            if (fstatat(raw, leaf.constData(), &st, AT_SYMLINK_NOFOLLOW)
                || !S_ISREG(st.st_mode) || st.st_nlink != 1 || st.st_size != 0)
                return fail("unexpected large tree entry");
            if (st.st_uid == uid && st.st_gid == gid) ++moved;
            else if (st.st_uid != getuid() || st.st_gid != getgid()) return fail("unexpected owner");
        }
        if (moved != expected) return fail("incorrect disk count");
        std::printf("PASS %s-tree entries=200000 moved=%u\n", revokeTree ? "revoke" : "large", moved);
        return 0;
    };
    QDBusUnixFileDescriptor watch;
    if (mode == "seed" || mode == "count" || mode == "large" || mode == "revoke") {
        if ((file != root + "/large" && !revokeTree) || !S_ISDIR(before.st_mode)
            || before.st_uid != 2101 || before.st_gid != 2101 || getuid() != 2101
            || getgid() != 2101 || uid != 2102 || gid != 2102
            || (mode != "seed" && revokeTree != (mode == "revoke")))
            return fail("expected private large tree");
        if (mode == "seed" || mode == "count") return verifyTree(mode == "seed" ? 0U : 99999U);
        if (mode == "revoke") {
            watch.giveFileDescriptor(inotify_init1(IN_CLOEXEC | IN_NONBLOCK));
            const auto directory = QByteArray("/proc/self/fd/") + QByteArray::number(raw);
            if (!watch.isValid() || inotify_add_watch(watch.fileDescriptor(), directory.constData(),
                                                      IN_ATTRIB | IN_ONLYDIR) < 0)
                return fail("watch revoke tree");
        }
    }

    const auto bus = QDBusConnection::connectToBus(
        QStringLiteral("unix:path=/run/dbus/system_bus_socket"), QStringLiteral("ownership-guest"));
    if (!bus.interface()) return fail("guest bus");
    const auto owner = bus.interface()->serviceOwner(ownership::service);
    if (!owner.isValid() || !owner.value().startsWith(':')) return fail("helper name");
    const auto serviceUid = bus.interface()->serviceUid(owner.value());
    if (!serviceUid.isValid() || serviceUid.value() != 0) return fail("helper UID");
    auto method = [&](const QString &name) {
        return QDBusMessage::createMethodCall(owner.value(), ownership::path, ownership::interface, name);
    };
    auto request = method("Chown");
    // The string is only sent in the negative signature test.
    request << (mode == "path" ? QVariant(file) : QVariant::fromValue(fd))
            << uid << gid << (mode == "recursive" || mode == "cancel" || mode == "large" || mode == "revoke");
    std::printf("ownership-guest mode=%s sender=%s caller=%u before=%u:%u target=%u:%u\n",
                qPrintable(mode), qPrintable(bus.baseService()), getuid(), before.st_uid, before.st_gid, uid, gid);
    std::fflush(stdout);
    QDBusPendingCallWatcher pending(bus.asyncCall(request, 150000));
    if (mode == "revoke") {
        if (!lockDuringWalk(watch.fileDescriptor(), raw, bus, pending)) return fail("lock during walk");
        std::puts("PASS revoke-locked-during-walk");
    }
    if (mode == "prompt-cancel" || mode == "allow") {
        const auto log = root + (mode == "allow" ? "/agent-1.log" : "/agent-stop.log");
        bool prompted = false;
        for (int attempt = 0; attempt < 300 && !pending.isFinished(); ++attempt) {
            QFile agent(log);
            if (agent.open(QIODevice::ReadOnly) && agent.read(8192).contains("Password:")) {
                prompted = true;
                break;
            }
            usleep(20000);
        }
        if (!prompted) return fail("expected active authentication prompt");
        if (mode == "allow") {
            const auto other = QDBusConnection::connectToBus(
                QStringLiteral("unix:path=/run/dbus/system_bus_socket"), QStringLiteral("other"));
            if (!other.isConnected() || other.baseService() == bus.baseService()
                || other.call(method("Cancel"), QDBus::Block, 5000).type() != QDBusMessage::ReplyMessage
                || pending.isFinished()) return fail("other sender cancel");
            QFile marker(root + "/other-sender");
            if (!marker.open(QIODevice::WriteOnly | QIODevice::NewOnly)) return fail("marker");
        }
    }
    if (mode == "cancel" || mode == "prompt-cancel") {
        const auto ack = bus.call(method("Cancel"), QDBus::Block, 5000);
        if (ack.type() != QDBusMessage::ReplyMessage || !ack.signature().isEmpty())
            return fail("cancel acknowledgement");
    }
    pending.waitForFinished();
    const auto reply = pending.reply();
    if (fstat(raw, &after)) return fail("post-operation fstat");
    const bool unchanged = before.st_uid == after.st_uid && before.st_gid == after.st_gid;
    if (mode == "path") {
        if (!unchanged || reply.type() != QDBusMessage::ErrorMessage
            || reply.errorName() != "org.freedesktop.DBus.Error.UnknownMethod")
            return fail("expected UnknownMethod and unchanged owner");
        std::puts("PASS ownership-guest path UnknownMethod");
        return 0;
    }
    if (reply.type() != QDBusMessage::ReplyMessage || reply.signature() != "suuuu") {
        std::fprintf(stderr, "unexpected reply %s %s\n", qPrintable(reply.errorName()), qPrintable(reply.signature()));
        return 1;
    }
    const auto result = reply.arguments();
    const auto status = result.at(0).toString();
    const uint changed = result.at(1).toUInt(), failed = result.at(2).toUInt();
    const uint skipped = result.at(3).toUInt(), visited = result.at(4).toUInt();
    std::printf("ownership-guest status=%s changed=%u failed=%u skipped=%u visited=%u after=%u:%u\n",
                qPrintable(status), changed, failed, skipped, visited, after.st_uid, after.st_gid);
    if (visited > 100000 || quint64(changed) + failed + skipped != visited)
        return fail("invalid counters");
    const bool transferred = !unchanged && after.st_uid == uid && after.st_gid == gid;
    const bool ok =
        (mode == "allow" && status == "success" && visited == 1 && changed == 1 && transferred)
        || (mode == "deny" && status == "denied" && !visited && unchanged)
        || (mode == "revoke" && status == "cancelled" && changed > 0 && changed < 99999 && !failed
            && (skipped == 1 || skipped == 2) && unchanged)
        || (mode == "large" && status == "limit" && changed == 99999 && !failed && skipped == 1
            && visited == 100000 && unchanged)
        || (mode == "recursive" && status == "partial" && changed == 2 && failed == 1 && !skipped && visited == 3 && transferred)
        || ((mode == "cancel" || mode == "prompt-cancel") && status == "cancelled" && !changed && unchanged);
    if (!ok) return fail("unexpected status, counters or ownership");
    if (mode == "revoke" && verifyTree(changed)) return 1;
    std::printf("PASS ownership-guest %s %s\n", qPrintable(mode), qPrintable(status));
    return 0;
}
