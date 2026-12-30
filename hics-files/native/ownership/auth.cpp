#include "auth.h"
#include <QDBusArgument>
#include <QDBusConnection>
#include <QDBusMessage>
#include <QDBusObjectPath>
#include <QDBusPendingCallWatcher>
#include <QDBusReply>
#include <QDBusUnixFileDescriptor>
#include <QEventLoop>
#include <QTimer>
#include <QUuid>
#include <grp.h>
#include <poll.h>
#include <pwd.h>

namespace ownership {
namespace {
std::optional<detail::Accounts> accounts(quint32 uid, quint32 gid)
{
    // Reject oversized NSS records rather than allocating unbounded memory.
    QByteArray buffer(65536, '\0');
    passwd user{};
    passwd *u = nullptr;
    if (getpwuid_r(uid, &user, buffer.data(), buffer.size(), &u) != 0 ||
        !u || u->pw_uid != uid || !u->pw_name || !*u->pw_name)
        return std::nullopt;
    const QByteArray name(u->pw_name);
    group entry{};
    group *g = nullptr;
    if (getgrgid_r(gid, &entry, buffer.data(), buffer.size(), &g) != 0 ||
        !g || g->gr_gid != gid || !g->gr_name || !*g->gr_name)
        return std::nullopt;
    return detail::Accounts{name, QByteArray(g->gr_name)};
}

QDBusMessage authority(const QString &method)
{
    return QDBusMessage::createMethodCall(QStringLiteral("org.freedesktop.PolicyKit1"),
        QStringLiteral("/org/freedesktop/PolicyKit1/Authority"),
        QStringLiteral("org.freedesktop.PolicyKit1.Authority"), method);
}

} // namespace

static bool ask(const QString &sender, const QString &action, const QMap<QString, QString> &fields,
                const std::atomic_bool &cancelled);

bool detail::challenge(const QString &sender, quint32 uid, quint32 gid, const std::atomic_bool &cancelled, bool recursive)
{
    return ask(sender, QStringLiteral("org.hics.files.chown"),
               {{"uid", QString::number(uid)}, {"gid", QString::number(gid)},
                {"recursive", QString::number(recursive ? 1 : 0)}}, cancelled);
}

bool authorizePublish(const QString &sender, const QString &target, const QString &digest,
                      qsizetype size, const std::atomic_bool &stop) {
    return ask(sender, QStringLiteral("org.hics.files.publish"),
               {{"target", target}, {"sha256", digest}, {"bytes", QString::number(size)}}, stop);
}

static bool ask(const QString &sender, const QString &action, const QMap<QString, QString> &fields,
                const std::atomic_bool &cancelled) {
    QDBusArgument subject;
    subject.beginStructure();
    subject << QStringLiteral("system-bus-name") << QVariantMap{{QStringLiteral("name"), sender}};
    subject.endStructure();
    QDBusArgument details;
    details << fields;
    const auto token = QUuid::createUuid().toString(QUuid::WithoutBraces);
    auto request = authority(QStringLiteral("CheckAuthorization"));
    request << QVariant::fromValue(subject) << action
            << QVariant::fromValue(details) << quint32(1) << token; // AllowUserInteraction
    const auto bus = QDBusConnection::systemBus();
    QDBusPendingCallWatcher pending(bus.asyncCall(request, 120000));
    QEventLoop loop;
    QTimer timer;
    QObject::connect(&pending, &QDBusPendingCallWatcher::finished, &loop, &QEventLoop::quit);
    QObject::connect(&timer, &QTimer::timeout, &loop, [&] {
        if (cancelled || pending.isFinished())
            loop.quit();
    });
    timer.start(100);
    if (!pending.isFinished() && !cancelled)
        loop.exec();
    if (cancelled || !pending.isFinished() || pending.isError()) {
        auto cancel = authority(QStringLiteral("CancelCheckAuthorization"));
        cancel << token;
        bus.send(cancel);
        return false;
    }
    const auto reply = pending.reply();
    if (reply.type() != QDBusMessage::ReplyMessage || reply.signature() != QStringLiteral("(bba{ss})"))
        return false;
    const auto result = reply.arguments().first().value<QDBusArgument>();
    bool granted = false;
    bool needsChallenge = true;
    QMap<QString, QString> annotations;
    result.beginStructure();
    result >> granted >> needsChallenge >> annotations;
    result.endStructure();
    return granted && !needsChallenge;
}

bool active(const QString &sender)
{
    if (!sender.startsWith(u':') || sender.size() < 2)
        return false;
    const auto bus = QDBusConnection::systemBus();
    auto request = QDBusMessage::createMethodCall(QStringLiteral("org.freedesktop.DBus"),
        QStringLiteral("/org/freedesktop/DBus"), QStringLiteral("org.freedesktop.DBus"),
        QStringLiteral("GetConnectionCredentials"));
    request << sender;
    const QDBusReply<QVariantMap> credentials = bus.call(request, QDBus::Block, 3000);
    if (!credentials.isValid())
        return false;
    const auto data = credentials.value();
    const auto pid = data.value(QStringLiteral("ProcessID"));
    const auto uid = data.value(QStringLiteral("UnixUserID"));
    const auto fd = data.value(QStringLiteral("ProcessFD")).value<QDBusUnixFileDescriptor>();
    if (!fd.isValid() || pid.typeId() != QMetaType::UInt || !pid.toUInt() ||
        uid.typeId() != QMetaType::UInt || !detail::validId(uid.toUInt()))
        return false;

    const auto login = QStringLiteral("org.freedesktop.login1");
    auto find = QDBusMessage::createMethodCall(login, QStringLiteral("/org/freedesktop/login1"),
        QStringLiteral("org.freedesktop.login1.Manager"), QStringLiteral("GetSessionByPID"));
    find << pid;
    const QDBusReply<QDBusObjectPath> path = bus.call(find, QDBus::Block, 3000);
    if (!path.isValid())
        return false;
    auto read = QDBusMessage::createMethodCall(login, path.value().path(),
        QStringLiteral("org.freedesktop.DBus.Properties"), QStringLiteral("GetAll"));
    read << QStringLiteral("org.freedesktop.login1.Session");
    const QDBusReply<QVariantMap> properties = bus.call(read, QDBus::Block, 3000);
    if (!properties.isValid())
        return false;
    const auto session = properties.value();
    const auto user = session.value(QStringLiteral("User"));
    if (user.metaType() != QMetaType::fromType<QDBusArgument>())
        return false;
    const auto owner = user.value<QDBusArgument>();
    if (owner.currentSignature() != QStringLiteral("(uo)"))
        return false;
    quint32 sessionUid = 0;
    QDBusObjectPath userPath;
    owner.beginStructure();
    owner >> sessionUid >> userPath;
    owner.endStructure();
    const auto enabled = session.value(QStringLiteral("Active"));
    const auto remote = session.value(QStringLiteral("Remote"));
    const auto locked = session.value(QStringLiteral("LockedHint"));
    // A pidfd from the bus, not pidfd_open on a potentially recycled PID.
    pollfd process{fd.fileDescriptor(), POLLIN, 0};
    return locked.typeId() == QMetaType::Bool && !locked.toBool() &&
           sessionUid == uid.toUInt() && enabled.typeId() == QMetaType::Bool && enabled.toBool() &&
           remote.typeId() == QMetaType::Bool && !remote.toBool() && poll(&process, 1, 0) == 0;
}

bool authorize(const QString &sender, quint32 uid, quint32 gid, const std::atomic_bool &cancelled, bool recursive)
{
    return detail::check(sender, uid, gid, cancelled, active, accounts,
                         [recursive](const QString &name, quint32 user, quint32 group, const std::atomic_bool &stop) {
                             return detail::challenge(name, user, group, stop, recursive);
                         });
}
} // namespace ownership
