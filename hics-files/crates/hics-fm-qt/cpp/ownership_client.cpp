#include "ownership_client.h"
#include "../../../native/ownership/protocol.h"
#include <QDBusConnectionInterface>
#include <QDBusPendingCallWatcher>
#include <QUuid>
#include <QFutureWatcher>
#include <QtConcurrentRun>
#include <fcntl.h>
#include <linux/openat2.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <unistd.h>

namespace hics {
OwnershipClient::~OwnershipClient() {
    cancel();
    if (busy()) QDBusConnection::disconnectFromBus(connection);
}

void OwnershipClient::finish(const QString &result) {
    const bool running = busy();
    if (running) QDBusConnection::disconnectFromBus(connection);
    connection.clear();
    destination.clear();
    outcome = result;
    emit updated();
    if (running) emit busyChanged();
}

void OwnershipClient::reset() {
    if (busy()) return;
    target = {};
    selection.clear();
    successes = errors = omissions = total = 0;
    finish({});
}

bool OwnershipClient::prepare(const QString &uri, const QString &identity) {
    if (busy()) return false;
    reset();
    auto reject = [this] { finish("failed"); return false; };
    if (!uri.startsWith("file:///") || uri.contains('?') || uri.contains('#')) return reject();
    const auto bytes = QByteArray::fromPercentEncoding(uri.mid(7).toUtf8());
    if (bytes.contains('\0') || bytes == "/") return reject();
    open_how how{};
    how.flags = O_PATH | O_CLOEXEC;
    how.resolve = RESOLVE_NO_SYMLINKS | RESOLVE_NO_MAGICLINKS;
    QDBusUnixFileDescriptor fd;
    const int raw = syscall(SYS_openat2, AT_FDCWD, bytes.constData(), &how, sizeof(how));
    if (raw < 0) return reject();
    fd.giveFileDescriptor(raw);
    struct statx st{};
    constexpr unsigned fields = STATX_TYPE | STATX_INO | STATX_MNT_ID_UNIQUE | STATX_BTIME | STATX_UID;
    if (statx(raw, "", AT_EMPTY_PATH, fields, &st) || (st.stx_mask & fields) != fields ||
        st.stx_uid != getuid() || (!S_ISREG(st.stx_mode) && !S_ISDIR(st.stx_mode))) return reject();
    const auto key = QStringLiteral("%1:%2:%3:%4:%5:%6").arg(st.stx_dev_major).arg(st.stx_dev_minor)
        .arg(st.stx_ino).arg(st.stx_mnt_id).arg(st.stx_btime.tv_sec).arg(st.stx_btime.tv_nsec);
    if (key != identity) return reject();
    selection = uri;
    target = fd;
    return true;
}
void OwnershipClient::start(const QString &uri, const QString &user, const QString &group, bool recursive) {
    if (busy()) return;
    successes = errors = omissions = total = 0;
    outcome.clear();
    const auto uid = user.toUInt(), gid = group.toUInt();
    if (selection != uri || !target.isValid() || !uid || !gid || uid == UINT_MAX || gid == UINT_MAX ||
        QString::number(uid) != user || QString::number(gid) != group) return finish("failed");
    // A dedicated sender prevents a second window from cancelling this job.
    connection = QUuid::createUuid().toString();
    auto bus = QDBusConnection::connectToBus(QDBusConnection::SystemBus, connection);
    stopping = false;
    auto *lookup = new QFutureWatcher<QString>(this);
    connect(lookup, &QFutureWatcher<QString>::finished, this, [this, lookup, uid, gid, recursive] {
        lookup->deleteLater();
        if (stopping) return finish("cancelled");
        destination = lookup->result();
        if (destination.isEmpty()) return finish("unavailable");
        send(uid, gid, recursive);
    });
    lookup->setFuture(QtConcurrent::run([bus]() -> QString {
        if (!bus.interface()) return {};
        const auto peer = bus.interface()->serviceOwner(ownership::service);
        if (!peer.isValid() || !peer.value().startsWith(':')) return {};
        const auto owner = bus.interface()->serviceUid(peer.value());
        if (!owner.isValid() || owner.value() != 0) return {};
        return peer.value();
    }));
    emit busyChanged();
}

void OwnershipClient::send(uint uid, uint gid, bool recursive) {
    auto bus = QDBusConnection(connection);
    auto request = QDBusMessage::createMethodCall(destination, ownership::path, ownership::interface, "Chown");
    request << QVariant::fromValue(target) << uid << gid << recursive;
    auto *watch = new QDBusPendingCallWatcher(bus.asyncCall(request, 480000), this);
    connect(watch, &QDBusPendingCallWatcher::finished, this, [this](QDBusPendingCallWatcher *w) {
        w->deleteLater();
        const auto result = w->reply();
        // Qt leaves service() empty on method returns. The request was
        // addressed to the verified unique name and is matched by serial.
        if (result.type() != QDBusMessage::ReplyMessage ||
            result.signature() != "suuuu") return finish("unavailable");
        const auto args = result.arguments();
        const auto status = args.at(0).toString();
        const auto changed = args.at(1).toUInt(), failed = args.at(2).toUInt();
        const auto skipped = args.at(3).toUInt(), count = args.at(4).toUInt();
        const bool valid = (status == "denied" && !count)
            || (status == "success" && count && !failed)
            || (status == "failed" && failed && !changed)
            || (status == "partial" && failed && changed)
            || status == "limit" || status == "cancelled";
        if (!valid || count > 100000 || quint64(changed) + failed + skipped != count)
            return finish("unavailable");
        total = count;
        omissions = skipped;
        successes = changed;
        errors = failed;
        finish(status);
    });
}

void OwnershipClient::cancel() {
    stopping = true;
    if (busy() && !destination.isEmpty())
        QDBusConnection(connection).send(QDBusMessage::createMethodCall(
            destination, ownership::path, ownership::interface, "Cancel"));
}
}
