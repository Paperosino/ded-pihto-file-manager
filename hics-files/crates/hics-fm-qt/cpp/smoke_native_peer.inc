// Namespace-level include. Called by SmokeProbe before the own-publication probe.
// Returns true while the independent-process gate is pending.
#include <QProcess>
#include <QJsonDocument>
#include <QJsonObject>
#include <QTimer>
#include <functional>
namespace {
bool nativeClipboardPeerSmoke(QQuickWindow* window, hics::WaylandClipboardReader* reader, std::function<void()> resume) {
    if (!qEnvironmentVariableIsSet("HICS_FM_NATIVE_CLIPBOARD_PEER")) return false;
    if (window->property("nativePeerPassed").toBool()) return false;
    if (window->property("nativePeerStarted").toBool()) return true;
    if (!window->isActive() || !reader) return true;
    window->setProperty("nativePeerStarted", true);
    auto* peer = new QProcess(window);
    auto* deadline = new QTimer(peer);
    deadline->setSingleShot(true);
    auto terminal = std::make_shared<int>(-1);
    const auto finish = [peer, deadline, terminal](int code) {
        if (*terminal != -1) return;
        *terminal = code;
        deadline->stop();
        if (peer->state() == QProcess::NotRunning) { QCoreApplication::exit(code); return; }
        // Observe QProcess::finished before exiting the test's event loop. Never use
        // waitForFinished in the GUI thread or leave a running child to its destructor.
        peer->write("{\"op\":\"quit\"}\n");
        QTimer::singleShot(500, peer, [peer] { if (peer->state() != QProcess::NotRunning) peer->kill(); });
        QTimer::singleShot(1500, peer, [terminal] {
            qWarning("FAIL: native clipboard peer did not terminate after kill");
            QCoreApplication::exit(*terminal ? *terminal : 258);
        });
    };
    QObject::connect(deadline, &QTimer::timeout, peer, [finish] {
        qWarning("FAIL: independent native clipboard peer timed out"); finish(250);
    });
    deadline->start(8000);
    const auto send = [peer](QJsonObject command) {
        peer->write(QJsonDocument(command).toJson(QJsonDocument::Compact) + '\n');
    };
    auto buffer = std::make_shared<QByteArray>();
    auto published = std::make_shared<bool>(false);
    auto reading = std::make_shared<bool>(false);
    const QString rawUri = QStringLiteral("file:///tmp/hics-native%20peer%25%FF.txt");
    QObject::connect(peer, &QProcess::readyReadStandardOutput, peer, [=] {
        buffer->append(peer->readAllStandardOutput());
        if (buffer->size() > 65536) { finish(251); return; }
        while (buffer->contains('\n')) {
            auto end = buffer->indexOf('\n');
            const auto line = buffer->left(end);
            qInfo().noquote() << "native clipboard peer event:" << line;
            auto event = QJsonDocument::fromJson(line).object();
            buffer->remove(0, end + 1);
            if (event.value("ready").toBool()) {
                if (event.value("platform").toString() != "wayland" || event.value("pid").toInteger() == QCoreApplication::applicationPid()) {
                    finish(252); return;
                }
                send({{"op", "show"}});
            }
            if (event.value("active").toBool() && !*published) {
                *published = true;
                const auto encoded = [](QByteArray bytes) { return QString::fromLatin1(bytes.toBase64()); };
                send({{"op", "publish"}, {"formats", QJsonObject{
                    {"text/uri-list", encoded(rawUri.toUtf8() + "\r\n")},
                    {"x-special/gnome-copied-files", encoded("cut\n" + rawUri.toUtf8() + "\n")},
                    {"application/x-kde-cutselection", encoded("1")}}}});
            }
            if (event.value("published").toBool()) send({{"op", "hide"}});
        }
    });
    QObject::connect(window, &QWindow::activeChanged, peer, [=] {
        if (!window->isActive() || !*published || *reading) return;
        *reading = true;
        qInfo("native clipboard peer: app focused, starting foreign FD read");
        if (!reader->read()) finish(253);
    });
    QObject::connect(reader, &hics::WaylandClipboardReader::failed, peer, [finish](const QString& error) {
        qWarning() << "FAIL: independent native clipboard foreign receive:" << error;
        finish(254);
    });
    QObject::connect(reader, &hics::WaylandClipboardReader::ready, peer, [=](const QStringList& uris, bool cut) {
        if (uris != QStringList{rawUri} || !cut) { finish(255); return; }
        finish(0);
    });
    QObject::connect(peer, &QProcess::readyReadStandardError, peer, [peer] {
        qWarning().noquote() << "native clipboard peer stderr:" << peer->readAllStandardError();
    });
    QObject::connect(peer, &QProcess::errorOccurred, peer, [finish, terminal](QProcess::ProcessError error) {
        if (*terminal != -1) return;
        qWarning() << "FAIL: native clipboard peer process:" << error; finish(256);
    });
    QObject::connect(peer, &QProcess::finished, peer, [window, peer, terminal, finish, resume](int status, QProcess::ExitStatus exit) {
        qInfo() << "native clipboard peer terminal:" << status << exit;
        if (*terminal == -1) { finish(257); return; }
        if (*terminal) { QCoreApplication::exit(*terminal); return; }
        if (status || exit != QProcess::NormalExit) { QCoreApplication::exit(257); return; }
        window->setProperty("nativePeerPassed", true);
        std::fprintf(stderr, "PASS: independent native Wayland peer -> exact raw URI cut receive\n");
        QMetaObject::invokeMethod(window, resume, Qt::QueuedConnection);
        peer->deleteLater();
    });
    peer->setProgram(qEnvironmentVariable("HICS_FM_NATIVE_CLIPBOARD_PEER"));
    peer->start();
    return true;
}
}
