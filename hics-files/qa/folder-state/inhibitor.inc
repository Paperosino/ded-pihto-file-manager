#include <QDBusUnixFileDescriptor>
#include <QDBusVirtualObject>
#include <fcntl.h>
#include <poll.h>

// A separate connection forces real SCM_RIGHTS transport over the private bus.
// POLLHUP on the read end proves all copies of the delay fd were released.
class LoginPeer final : public QDBusVirtualObject {
public:
    QDBusConnection bus = QDBusConnection::connectToBus(QDBusConnection::SystemBus, "fixture-login");
    int count = 0;
    int reader = -1;
    ~LoginPeer() override { if (reader >= 0) ::close(reader); }
    bool start() {
        return bus.registerVirtualObject("/org/freedesktop/login1", this) &&
            bus.registerService("org.freedesktop.login1");
    }
    QString introspect(const QString &) const override { return {}; }
    bool held() const {
        pollfd fd{reader,POLLIN,0};
        return reader >= 0 && ::poll(&fd,1,0)==0;
    }
    bool handleMessage(const QDBusMessage &msg,const QDBusConnection &connection) override {
        if (msg.member()!="Inhibit") return false;
        const auto args=msg.arguments();
        if (msg.interface()!="org.freedesktop.login1.Manager" || args.size()!=4 ||
            args[0].toString()!="sleep" || args[1].toString()!="org.hics.Files" ||
            args[2].toString().isEmpty() || args[3].toString()!="delay" || held())
            std::_Exit(85);
        int pair[2];
        if (::pipe2(pair,O_NONBLOCK | O_CLOEXEC)!=0) std::_Exit(86);
        if (reader>=0) ::close(reader);
        reader=pair[0];
        QDBusUnixFileDescriptor lock;
        lock.giveFileDescriptor(pair[1]);
        ++count;
        return connection.send(msg.createReply(QVariant::fromValue(lock)));
    }
};

// Only inspect children of this fixture, including those launched by Tokio.
#include <QDir>
#include <QFile>
[[maybe_unused]] static bool indexChildRunning() {
    QDir threads("/proc/self/task");
    for (const auto &tid : threads.entryList(QDir::Dirs | QDir::NoDotAndDotDot)) {
        QFile children(threads.filePath(tid+"/children"));
        if (!children.open(QIODevice::ReadOnly)) continue;
        for (const auto &pid : children.readAll().simplified().split(' ')) {
            if (pid.isEmpty()) continue;
            QFile argv(QStringLiteral("/proc/%1/cmdline").arg(QString::fromLatin1(pid)));
            if (argv.open(QIODevice::ReadOnly) && argv.readAll().split('\0').contains("--hics-index-worker"))
                return true;
        }
    }
    return false;
}
