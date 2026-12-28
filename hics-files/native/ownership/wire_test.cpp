#include "helper.h"
#include "../../crates/hics-fm-qt/cpp/ownership_client.h"
#include <QTemporaryDir>
#include <QFile>
#include <QProcess>
#include <QEventLoop>
#include <QDBusArgument>

#include <fcntl.h>
#include <sys/stat.h>

// Link no mutation code into this process. A denied call must never reach walk.
namespace ownership {
int simulateChange(int, uid_t, gid_t) { qFatal("unexpected change"); }
Result walk(int, uid_t, uid_t, gid_t, bool, const std::function<bool()>&) {
    qFatal("unexpected mutation");
}
}

#define CHECK(expr) do { if (!(expr)) qFatal("failed: %s", #expr); } while (false)

// Only on the disposable bus. The fake authority can only deny.
class DenyAuthority final : public QDBusVirtualObject {
public:
    bool observed = false;
    QString introspect(const QString &) const override { return {}; }
    bool handleMessage(const QDBusMessage &m, const QDBusConnection &bus) override {
        CHECK(m.interface() == "org.freedesktop.PolicyKit1.Authority");
        CHECK(m.member() == "CheckAuthorization");
        CHECK(m.signature() == "(sa{sv})sa{ss}us");
        const auto args = m.arguments();
        const auto subject = args.at(0).value<QDBusArgument>();
        QString kind;
        QVariantMap values;
        subject.beginStructure();
        subject >> kind >> values;
        subject.endStructure();
        CHECK(kind == "system-bus-name" && values.size() == 1 && values.value("name") == m.service());
        CHECK(args.at(1).toString() == "org.hics.files.chown");
        QMap<QString, QString> details;
        args.at(2).value<QDBusArgument>() >> details;
        CHECK(details.value("uid") == "42" && details.value("gid") == "43" && details.value("recursive") == "1");
        CHECK(args.at(3).toUInt() == 1 && !args.at(4).toString().isEmpty());
        observed = true;
        QDBusArgument result;
        result.beginStructure();
        result << false << false << QMap<QString, QString>{};
        result.endStructure();
        return bus.send(m.createReply(QVariant::fromValue(result)));
    }
};

int main(int argc, char **argv) {
    CHECK(getuid() && getuid() == geteuid());
    CHECK(qgetenv("TMPDIR").startsWith("/var/tmp/"));
    const auto address = qgetenv("DBUS_SESSION_BUS_ADDRESS");
    CHECK(address.startsWith("unix:path=" + qgetenv("TMPDIR") + "/bus-") && !address.contains(';') && qputenv("DBUS_SYSTEM_BUS_ADDRESS", address));
    QCoreApplication app(argc, argv);
    if (argc == 1) {
        auto server = QDBusConnection::systemBus();
        ownership::Helper helper;
        CHECK(server.isConnected() && server.registerVirtualObject(ownership::path, &helper));
        DenyAuthority authority;
        CHECK(server.registerVirtualObject("/org/freedesktop/PolicyKit1/Authority", &authority));
        CHECK(server.registerService("org.freedesktop.PolicyKit1"));
        QProcess child;
        child.setProcessChannelMode(QProcess::ForwardedChannels);
        QObject::connect(&child, &QProcess::finished, &app, [](int code, QProcess::ExitStatus status) {
            QCoreApplication::exit(status == QProcess::NormalExit ? code : 1);
        });
        child.start(app.applicationFilePath(), {server.baseService()});
        CHECK(child.waitForStarted(2000));
        const int result = app.exec();
        CHECK(authority.observed);
        return result;
    }
    CHECK(argc == 2 && app.arguments().last().startsWith(':'));
    QTemporaryDir dir;
    CHECK(dir.isValid());
    const auto name = dir.filePath("fixture");
    QFile file(name);
    CHECK(file.open(QIODevice::NewOnly | QIODevice::WriteOnly));
    file.close();
    const auto uri = "file://" + name;
    struct statx st{};
    CHECK(!statx(AT_FDCWD, QFile::encodeName(name), 0, STATX_BASIC_STATS | STATX_MNT_ID_UNIQUE | STATX_BTIME, &st));
    const auto key = QStringLiteral("%1:%2:%3:%4:%5:%6").arg(st.stx_dev_major).arg(st.stx_dev_minor)
        .arg(st.stx_ino).arg(st.stx_mnt_id).arg(st.stx_btime.tv_sec).arg(st.stx_btime.tv_nsec);
    hics::OwnershipClient client;
    CHECK(!client.prepare(uri, "stale"));
    CHECK(!client.prepare("sftp://example.invalid/a", key));
    CHECK(client.prepare(uri, key));
    client.start(uri, "0", "42", false);
    CHECK(client.status() == "failed");
    client.start(uri, "42", "43", false);
    QEventLoop wait;
    QObject::connect(&client, &hics::OwnershipClient::busyChanged, &wait, [&] {
        if (!client.busy()) wait.quit();
    });
    if (client.busy()) wait.exec();
    CHECK(client.status() == "unavailable");
    client.start(uri, "42", "43", true);
    client.cancel();
    if (client.busy()) wait.exec();
    CHECK(client.status() == "cancelled");
    CHECK(file.rename(dir.filePath("moved")));
    CHECK(QFile::link(file.fileName(), name));
    CHECK(!client.prepare(uri, key));

    auto peer = QDBusConnection::systemBus();
    CHECK(peer.isConnected());
    const std::atomic_bool cancelled{false};
    CHECK(!ownership::detail::challenge(peer.baseService(), 42, 43, cancelled, true));
    auto call = [&](QString method, QVariant arg) {
        auto m = QDBusMessage::createMethodCall(app.arguments().last(), ownership::path, ownership::interface, method);
        m << arg << uint(42) << uint(43) << false;
        return peer.call(m, QDBus::Block, 5000);
    };
    CHECK(call("Chown", name).errorName() == "org.freedesktop.DBus.Error.UnknownMethod");
    QDBusUnixFileDescriptor fd;
    fd.giveFileDescriptor(open(QFile::encodeName(file.fileName()), O_PATH | O_CLOEXEC));
    CHECK(fd.isValid());
    const auto arg = QVariant::fromValue(fd);
    CHECK(call("Run", arg).errorName() == "org.freedesktop.DBus.Error.UnknownMethod");
    auto denied = call("Chown", arg);
    CHECK(denied.signature() == "suuuu" && denied.arguments().first().toString() == "denied");
    CHECK(denied.arguments().at(1).toUInt() == 0);
    return 0;
}
