#include "portal_client.h"
#include <QCoreApplication>
#include <QDBusContext>
#include <QDBusMessage>
#include <QDBusPendingCall>
#include <QDBusObjectPath>
#include <QDBusUnixFileDescriptor>
#include <QFile>
#include <QProcess>
#include <QTemporaryFile>
#include <cstdio>

static const QString service = QStringLiteral("org.freedesktop.portal.Desktop");
class MockRequest : public QObject {
    Q_OBJECT
    Q_CLASSINFO("D-Bus Interface", "org.freedesktop.portal.Request")
public:
    MockRequest(QString path, int number, QObject* parent) : QObject(parent), path(std::move(path)), number(number) {}
    QString path;
    int number;
public slots:
    void Reply(uint response) {
        auto message = QDBusMessage::createSignal(path,"org.freedesktop.portal.Request","Response");
        message << response << QVariantMap{};
        QDBusConnection::sessionBus().send(message);
    }
    void Close() {
        std::printf("CLOSE %d\n",number); std::fflush(stdout);
        if (number == 3) Reply(0); // Deliberately late response after cancellation.
    }
};
class MockPortal : public QObject, protected QDBusContext {
    Q_OBJECT
    Q_CLASSINFO("D-Bus Interface", "org.freedesktop.portal.OpenURI")
    int calls = 0;
    Q_PROPERTY(uint version READ version CONSTANT)
public:
    uint version() const { return calls >= 6 ? 2 : 4; }
public slots:
    QDBusObjectPath OpenFile(const QString& parent, const QDBusUnixFileDescriptor& descriptor, const QVariantMap& options) {
        ++calls;
        QFile file;
        if (!parent.isEmpty() || !descriptor.isValid() || !options.value("writable").toBool()
            || !file.open(descriptor.fileDescriptor(),QIODevice::ReadOnly,QFileDevice::DontCloseHandle)
            || file.readAll() != "document" || options.value("ask").toBool() != (calls == 2)) {
            sendErrorReply("org.freedesktop.portal.Error.InvalidArgument","invalid fd/options");
            return QDBusObjectPath("/");
        }
        if (calls == 6) {
            sendErrorReply("org.freedesktop.portal.Error.NotAllowed","denied");
            return QDBusObjectPath("/");
        }
        auto sender = message().service(); sender.remove(':'); sender.replace('.','_');
        const auto token = options.value("handle_token").toString();
        if (!token.startsWith("hics_files_")) { sendErrorReply("org.freedesktop.portal.Error.InvalidArgument","token"); return QDBusObjectPath("/"); }
        auto path = QStringLiteral("/org/freedesktop/portal/desktop/request/")+sender+'/'+token;
        if (calls == 5) path += "_legacy";
        auto* request = new MockRequest(path,calls,this);
        if (!connection().registerObject(path,request,QDBusConnection::ExportAllSlots)) {
            sendErrorReply("org.freedesktop.portal.Error.Failed","registration"); return QDBusObjectPath("/");
        }
        if (calls == 1) request->Reply(0); // Response deliberately precedes the method reply.
        if (calls == 2) request->Reply(1);
        if (calls == 4) request->Reply(2);
        return QDBusObjectPath(path);
    }
};
class Runner : public QObject {
    Q_OBJECT
public:
    QProcess mock;
    QTemporaryFile file;
    hics::PortalClient* client = nullptr;
    int stage = 0;
    bool ready = false;
    QByteArray output;
    explicit Runner(QObject* parent=nullptr) : QObject(parent) {
        client = new hics::PortalClient(this);
        connectClient();
        connect(&mock,&QProcess::readyReadStandardOutput,this,[this] {
            output += mock.readAllStandardOutput();
            if (!ready && output.contains("READY\n")) { ready=true; next(); }
            if (stage == 7 && output.contains("CLOSE 7\n")) { stage=8; mock.terminate(); }
        });
        connect(&mock,&QProcess::finished,this,[this](int, QProcess::ExitStatus) {
            if (stage != 8) { QCoreApplication::exit(20); return; }
            client = new hics::PortalClient(this);
            connectClient(); next();
        });
        mock.setProcessChannelMode(QProcess::SeparateChannels);
        mock.start(QCoreApplication::applicationFilePath(),{"--mock"});
        QTimer::singleShot(10000,this,[this] { std::fprintf(stderr,"portal test timeout stage=%d\n",stage); QCoreApplication::exit(21); });
    }
    ~Runner() override { if (mock.state()!=QProcess::NotRunning) mock.kill(); }
    void connectClient() {
        connect(client,&hics::PortalClient::portalRequestReady,this,[this](const QString& path) {
            if (stage == 2) { client->cancel_portal(); if (client->portalBusy()) { QCoreApplication::exit(22); return; } ++stage; QTimer::singleShot(0,this,&Runner::next); }
            else if (stage == 4) {
                if (!path.endsWith("_legacy")) { QCoreApplication::exit(23); return; }
                auto message = QDBusMessage::createMethodCall(service,path,"org.freedesktop.portal.Request","Reply");
                message << uint(0); QDBusConnection::sessionBus().asyncCall(message);
            } else if (stage == 7) {
                QTimer::singleShot(0,this,[this] { delete client; client=nullptr; });
            }
        });
        connect(client,&hics::PortalClient::portalFinished,this,[this](uint response) {
            const bool success = (stage==0 || stage==4) && response==0 && client->portalError().isEmpty();
            const bool cancelled = stage==1 && response==1 && client->portalError().isEmpty();
            const bool failed = (stage==3 || stage==5 || stage==6 || stage==8) && response==2 && !client->portalError().isEmpty();
            if (client->portalBusy() || !(success || cancelled || failed)) {
                std::fprintf(stderr,"portal failure stage=%d response=%u error=%s\n",stage,response,qPrintable(client->portalError()));
                QCoreApplication::exit(24); return;
            }
            if (stage == 6 && !client->portalError().contains("application selection")) { QCoreApplication::exit(27); return; }
            if (stage == 8) { std::puts("PASS: FD transfer, early response, cancellation, late response, legacy handle, capability version, method error, owner destruction and missing service"); QCoreApplication::exit(0); return; }
            ++stage; QTimer::singleShot(0,this,&Runner::next);
        });
    }
public slots:
    void next() {
        if (!file.isOpen() && !file.open()) { QCoreApplication::exit(25); return; }
        file.seek(0); file.write("document"); file.flush(); file.seek(0);
        if (!client->start_portal(file.handle(),(stage==1 || stage==6),true,false)) { QCoreApplication::exit(26); return; }
        file.close(); // The client and peer must own independent descriptor references.
    }
};
#include <sys/prctl.h>
int main(int argc,char** argv) {
    if (argc == 3 && QByteArray(argv[1]) == "--portal-worker") {
        const auto flags = QByteArray(argv[2]).toInt();
        return hics::portal_worker(flags & 1, flags & 2);
    }
    if (qEnvironmentVariableIsSet("HICS_TEST_PROTECTED") && prctl(PR_SET_DUMPABLE, 0)) return 31;
    QCoreApplication app(argc,argv);
    if (app.arguments().contains("--mock")) {
        MockPortal portal;
        auto bus = QDBusConnection::sessionBus();
        if (!bus.registerObject("/org/freedesktop/portal/desktop",&portal,QDBusConnection::ExportAllSlots | QDBusConnection::ExportAllProperties)
            || !bus.registerService(service)) return 30;
        std::puts("READY"); std::fflush(stdout);
        return app.exec();
    }
    Runner runner;
    return app.exec();
}
#include "portal.moc"
