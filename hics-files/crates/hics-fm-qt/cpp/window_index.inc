// Live session discovery only. No path or command is accepted from another process.
#include <QDBusServiceWatcher>
#include <unistd.h>

class WindowIndex final : public QDBusVirtualObject {
    const QString prefix = QStringLiteral("org.hics.Files.Window.p");
    const QString path = QStringLiteral("/org/hics/Files/Window");
    const QString iface = QStringLiteral("org.hics.Files.Window1");
    QDBusConnection bus = QDBusConnection::sessionBus();
    FormatHelper *host;
    QPointer<QObject> picker;
    QDBusServiceWatcher watch;
    quint64 generation = 0;
    int pending = 0;
    const QString name = prefix + QString::number(QCoreApplication::applicationPid());

    void query(const QDBusMessage& msg, std::function<void(QDBusPendingCallWatcher*)> done) {
        auto *job = new QDBusPendingCallWatcher(bus.asyncCall(msg, 2000), this);
        connect(job, &QDBusPendingCallWatcher::finished, this, [done](auto *reply) {
            reply->deleteLater();
            done(reply);
        });
    }
    QDBusMessage daemon(const QString& method) const {
        return QDBusMessage::createMethodCall(QStringLiteral("org.freedesktop.DBus"),
            QStringLiteral("/org/freedesktop/DBus"), QStringLiteral("org.freedesktop.DBus"), method);
    }
    void verify(const QString& unique, std::function<void(uint)> done) {
        // A session peer is trusted at the Unix user boundary, not by its
        // claimed PID. Require the exact unique connection to own its name.
        // Never disable PR_SET_DUMPABLE to inspect another process.
        auto user = daemon(QStringLiteral("GetConnectionUnixUser"));
        user << unique;
        query(user, [this, unique, done](auto *job) {
            QDBusPendingReply<uint> uid = *job;
            if (!uid.isValid() || uid.value() != ::geteuid()) return done(0);
            auto request = daemon(QStringLiteral("GetConnectionUnixProcessID"));
            request << unique;
            query(request, [this, unique, done](auto *pidJob) {
                QDBusPendingReply<uint> reply = *pidJob;
                if (!reply.isValid()) return done(0);
                const auto pid = reply.value();
                auto resolve = daemon(QStringLiteral("GetNameOwner"));
                resolve << prefix + QString::number(pid);
                query(resolve, [unique, pid, done](auto *owner) {
                    QDBusPendingReply<QString> id = *owner;
                    done(id.isValid() && id.value() == unique ? pid : 0U);
                });
            });
        });
    }
    QHash<QString, QString> peers;
public:
    WindowIndex(FormatHelper *parent, QObject *object)
        : QDBusVirtualObject(parent), host(parent), picker(object) {
        if (!bus.isConnected() || !bus.registerVirtualObject(path, this)) return;
        watch.setConnection(bus);
        watch.setWatchMode(QDBusServiceWatcher::WatchForOwnerChange);
        connect(&watch, &QDBusServiceWatcher::serviceOwnerChanged, this,
                [this](const QString& service, const QString&, const QString&) {
            peers.remove(service);
            emit host->windowRows(service, QString());
        });
        auto call = daemon(QStringLiteral("RequestName"));
        call << name << uint(4);
        bus.asyncCall(call, 2000);
    }
    QString introspect(const QString&) const override { return {}; }
    bool handleMessage(const QDBusMessage& msg, const QDBusConnection&) override {
        const bool reading = msg.member() == QStringLiteral("Rows") && msg.arguments().isEmpty();
        if (msg.interface() != iface || pending >= 32 || (!reading &&
            (msg.member() != QStringLiteral("Select") || msg.signature() != QStringLiteral("s")
             || msg.arguments().first().toString().size() > 96))) return false;
        ++pending;
        msg.setDelayedReply(true);
        verify(msg.service(), [this, msg, reading](uint pid) {
            --pending;
            QVariant result;
            if (pid && picker) {
                if (reading)
                    QMetaObject::invokeMethod(picker, "snapshotRows", Q_RETURN_ARG(QVariant, result));
                else
                    QMetaObject::invokeMethod(picker, "chooseToken", Q_RETURN_ARG(QVariant, result),
                                              Q_ARG(QVariant, msg.arguments().first()));
            }
            if (reading && result.toString().size() > 512 * 1024) result.clear();
            bus.send(msg.createReply(reading ? QVariant(result.toString()) : QVariant(result.toBool())));
        });
        return true;
    }
    void scan(bool active) {
        const auto turn = ++generation;
        peers.clear();
        watch.setWatchedServices({});
        if (!active || !bus.isConnected()) return;
        query(daemon(QStringLiteral("ListNames")), [this, turn](auto *names) {
            QDBusPendingReply<QStringList> reply = *names;
            if (!reply.isValid() || turn != generation) return;
            for (const auto& service : reply.value()) {
                if (!service.startsWith(prefix) || service == name || peers.size() >= 128) continue;
                watch.addWatchedService(service);
                peers.insert(service, QString());
                auto resolve = daemon(QStringLiteral("GetNameOwner"));
                resolve << service;
                query(resolve, [this, turn, service](auto *owner) {
                    QDBusPendingReply<QString> id = *owner;
                    if (!id.isValid() || turn != generation || !peers.contains(service)) return;
                    const auto unique = id.value();
                    verify(unique, [this, turn, service, unique](uint pid) {
                        if (!pid || service != prefix + QString::number(pid) ||
                            turn != generation || !peers.contains(service)) return;
                        peers[service] = unique;
                        query(QDBusMessage::createMethodCall(unique, path, iface, QStringLiteral("Rows")),
                              [this, service, unique, turn](auto *job) {
                            QDBusPendingReply<QString> rows = *job;
                            if (rows.isValid() && generation == turn && peers.value(service) == unique)
                                emit host->windowRows(service, rows.value());
                        });
                    });
                });
            }
        });
    }
    void select(const QString& owner, const QString& token) {
        const auto unique = peers.value(owner);
        if (unique.isEmpty()) return emit host->selectionResult(false);
        auto msg = QDBusMessage::createMethodCall(unique, path, iface, QStringLiteral("Select"));
        msg << token;
        query(msg, [this, turn = generation](auto *job) {
            QDBusPendingReply<bool> reply = *job;
            if (generation == turn) emit host->selectionResult(reply.isValid() && reply.value());
        });
    }
};
void FormatHelper::registerWindowIndex(QObject* picker) {
    if (!m_index && picker) m_index = new WindowIndex(this, picker);
}
void FormatHelper::scanWindows(bool active) {
    if (m_index) m_index->scan(active);
}
void FormatHelper::selectWindowTab(const QString& owner, const QString& token) {
    if (m_index) m_index->select(owner, token);
}
