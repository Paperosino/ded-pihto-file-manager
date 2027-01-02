#include "ownership_client.h"
#include "../../../native/ownership/protocol.h"
#include <QDBusConnectionInterface>
#include <QDBusPendingCallWatcher>
#include <QUuid>
#include <QFile>
#include <QSet>
#include <QFutureWatcher>
#include <QtConcurrentRun>
#include <fcntl.h>
#include <linux/openat2.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <unistd.h>

namespace hics {
// Local suggestions only. Never copy password fields or membership lists to QML.
// The privileged service still validates both numeric IDs on application.
static QVariantList localEntries(const QString &path) {
    QFile file(path);
    if (!file.open(QIODevice::ReadOnly)) return {};
    constexpr int limit = 1024 * 1024;
    const auto data = file.read(limit + 1);
    if (data.size() > limit || file.error() != QFileDevice::NoError) return {};
    QVariantList entries;
    QSet<uint> seen;
    for (const auto &record : data.split('\n')) {
        const QByteArrayView line(record);
        const auto first = line.indexOf(':');
        if (first < 1 || first > 256) continue;
        const auto second = line.indexOf(':', first + 1);
        if (second < 0) continue;
        const auto third = line.indexOf(':', second + 1);
        if (third <= second + 1) continue;
        const auto number = line.sliced(second + 1, third - second - 1);
        const uint id = number.toUInt();
        if (!id || id == UINT32_MAX || QByteArray::number(id) != number || seen.contains(id)) continue;
        const auto raw = line.first(first);
        if (!raw.isValidUtf8()) continue;
        const auto name = QString::fromUtf8(raw);
        if (name.contains(QChar::Null) || !name.isValidUtf16()) continue;
        seen.insert(id);
        entries.append(QVariantMap{{"name", name}, {"id", QString::number(id)}});
        if (entries.size() == 4096) break;
    }
    return entries;
}

void OwnershipClient::refreshAccounts() {
    if (readingAccounts) return;
    readingAccounts = true;
    localAccounts.clear();
    emit accountsChanged();
    auto *reader = new QFutureWatcher<QVariantMap>(this);
    connect(reader, &QFutureWatcher<QVariantMap>::finished, this, [this, reader] {
        readingAccounts = false;
        localAccounts = reader->result();
        reader->deleteLater();
        emit accountsChanged();
    });
    reader->setFuture(QtConcurrent::run([] {
        return QVariantMap{{"users", localEntries(QStringLiteral("/etc/passwd"))},
                           {"groups", localEntries(QStringLiteral("/etc/group"))}};
    }));
}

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
    refreshAccounts();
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
