// Namespace-level include. Called by SmokeProbe before the own-publication probe.
// Returns true while the independent-process gate is pending.
#include <QProcess>
#include <QProcessEnvironment>
#include <QJsonDocument>
#include <QJsonObject>
#include <QTimer>
#include <functional>
namespace {
class NativeClipboardEnterObserver final : public QObject {
public:
    explicit NativeClipboardEnterObserver(QObject* parent) : QObject(parent) {}
    std::function<void()> entered;
protected:
    bool eventFilter(QObject*, QEvent* event) override {
        if (event->type() == QEvent::Enter) {
            QMetaObject::invokeMethod(this, [this] { if (entered) entered(); }, Qt::QueuedConnection);
        }
        return false;
    }
};
bool nativeClipboardPeerSmoke(QQuickWindow* window, hics::WaylandClipboardReader* reader, std::function<void()> resume) {
    if (!qEnvironmentVariableIsSet("HICS_FM_NATIVE_CLIPBOARD_PEER")) return false;
    if (window->property("nativePeerPassed").toBool()) return false;
    if (window->property("nativePeerStarted").toBool()) return true;
    if (!window->isActive() || !reader) return true;
    window->setProperty("nativePeerStarted", true);
    auto* peer = new QProcess(window);
    auto peerEnvironment = QProcessEnvironment::systemEnvironment();
    if (qEnvironmentVariableIsSet("HICS_FM_NATIVE_PEER_LD_LIBRARY_PATH"))
        peerEnvironment.insert(QStringLiteral("LD_LIBRARY_PATH"), qEnvironmentVariable("HICS_FM_NATIVE_PEER_LD_LIBRARY_PATH"));
    peerEnvironment.remove(QStringLiteral("HICS_FM_NATIVE_PEER_LD_LIBRARY_PATH"));
    peerEnvironment.remove(QStringLiteral("QT_QPA_PLATFORM_PLUGIN_PATH"));
    peerEnvironment.remove(QStringLiteral("QT_PLUGIN_PATH"));
    peer->setProcessEnvironment(peerEnvironment);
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
    auto peerActive = std::make_shared<bool>(false);
    auto pointerEntered = std::make_shared<bool>(false);
    auto mainHidden = std::make_shared<bool>(false);
    auto appPointerReady = std::make_shared<bool>(false);
    auto ownCopyStarted = std::make_shared<bool>(false);
    auto reading = std::make_shared<bool>(false);
    // Foreign1 -> actual FolderModel Copy/own snapshot -> foreign2, same app/peer.
    auto stage = std::make_shared<int>(0);
    auto ownExpected = std::make_shared<QStringList>();
    auto ownReceipt = std::make_shared<std::shared_ptr<const hics::ClipboardIntent>>();
    const QString secondUri = QStringLiteral("file:///tmp/hics-native%20second%25%FE.txt");
    const QString rawUri = QStringLiteral("file:///tmp/hics-native%20peer%25%FF.txt");
    const auto publishIfReady = [=] {
        if (*published || !*peerActive || !*pointerEntered || *stage == 1) return;
        *published = true;
        const auto uri = *stage == 2 ? secondUri : rawUri;
        const bool cut = *stage == 0;
        const auto encoded = [](QByteArray bytes) { return QString::fromLatin1(bytes.toBase64()); };
        send({{"op", "publish"}, {"formats", QJsonObject{
            {"text/uri-list", encoded(uri.toUtf8() + "\r\n")},
            {"x-special/gnome-copied-files", encoded((cut ? "cut\n" : "copy\n") + uri.toUtf8() + "\n")},
            {"application/x-kde-cutselection", encoded(cut ? "1" : "0")}}}});
    };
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
                if (event.value("hicsClipboardExtension").toBool(true)) {
                    qWarning("FAIL: independent peer must use stock Qt without the HICS receive extension");
                    finish(259); return;
                }
                send({{"op", "show"}});
            }
            if (event.contains("active")) {
                *peerActive = event.value("active").toBool();
                if (*peerActive && !*published && !*mainHidden) {
                    // The fake seat's stationary pointer may still focus the app
                    // below the new toplevel. Unmapping that surface lets stock
                    // Weston repick and send a genuine pointer.enter to the peer.
                    *mainHidden = true;
                    *appPointerReady = false;
                    window->hide();
                }
            }
            if (event.value("pointerEntered").toBool()) *pointerEntered = true;
            publishIfReady();
            if (event.value("published").toBool()) send({{"op", "hide"}});
            if (event.value("hidden").toBool()) {
                *mainHidden = false;
                window->show();window->requestActivate();
            }
        }
    });
    const auto tryForeignRead = [=] {
        if (!window->isActive() || !*published || *reading || (*stage != 0 && *stage != 2)) return;
        if (*stage == 2 && (!*ownReceipt || (*ownReceipt)->status != hics::ClipboardIntent::Failed)) return;
        *reading = true;
        qInfo() << "native clipboard peer: app focused, starting foreign FD read cycle" << (*stage == 2 ? 2 : 1);
        if (!reader->read()) finish(253);
    };
    const auto startOwnCopy = [=] {
        if (*stage != 1 || *ownCopyStarted || !*appPointerReady || !window->isActive()) return;
        *ownCopyStarted = true;
        auto* model = window->findChild<QObject*>("folderModel");
        if (!model) { finish(262);return; }
        qInfo("native clipboard peer: actual own Copy after native app pointer Enter");
        QMetaObject::invokeMethod(model, "selectAll");
        QMetaObject::invokeMethod(model, "copySelectionFiles");
        *ownReceipt = hics::ClipboardIntentTracker::instance().pending();
        if (!*ownReceipt || !model->property("clipboardBusy").toBool() || !reader->read()) {
            qWarning("FAIL: peer-cycle actual FolderModel pending Copy did not start");finish(263);
        }
    };
    const auto finishAfterAppEnter = [=] {
        if (*stage == 3 && *appPointerReady && window->isActive()) finish(0);
    };
    auto* appEnterObserver = new NativeClipboardEnterObserver(peer);
    appEnterObserver->entered = [=] {
        *appPointerReady = true;
        qInfo("native clipboard peer: app received native pointer Enter");
        startOwnCopy();finishAfterAppEnter();
    };
    window->installEventFilter(appEnterObserver);
    QObject::connect(window, &QWindow::activeChanged, peer, startOwnCopy);
    QObject::connect(window, &QWindow::activeChanged, peer, finishAfterAppEnter);
    QObject::connect(window, &QWindow::activeChanged, peer, tryForeignRead);
    QObject::connect(&hics::ClipboardIntentTracker::instance(), &hics::ClipboardIntentTracker::changed, peer, tryForeignRead);
    QObject::connect(reader, &hics::WaylandClipboardReader::failed, peer, [finish](const QString& error) {
        qWarning() << "FAIL: independent native clipboard foreign receive:" << error;
        finish(254);
    });
    QObject::connect(reader, &hics::WaylandClipboardReader::ready, peer, [=](const QStringList& uris, bool cut) {
        if (*stage == 1) {
            if (uris != *ownExpected || cut || !hics::ClipboardIntentTracker::instance().ownsPublished(*ownReceipt)) {
                qWarning("FAIL: peer-cycle actual own Copy/snapshot mismatch");finish(260);return;
            }
            std::fprintf(stderr, "PASS: native peer-cycle actual FolderModel Copy -> owned snapshot\n");
            *stage = 2;*published = false;*reading = false;*peerActive = false;*pointerEntered = false;
            send({{"op", "show"}});
            return;
        }
        const auto expected = *stage == 2 ? secondUri : rawUri;
        if (uris != QStringList{expected} || cut != (*stage != 2)) { finish(255); return; }
        if (*stage == 2) {
            if (!*ownReceipt || (*ownReceipt)->status != hics::ClipboardIntent::Failed) { finish(261);return; }
            std::fprintf(stderr, "PASS: independent stock Wayland peer -> second exact raw URI copy after own publication lost\n");
            *stage = 3;finishAfterAppEnter();return;
        }
        auto* model = window->findChild<QObject*>("folderModel");
        auto* projection = qobject_cast<QAbstractItemModel*>(model);
        if (!model || !projection || projection->rowCount() < 1) { finish(262);return; }
        for (int i = 0; i < projection->rowCount(); ++i)
            ownExpected->append(projection->data(projection->index(i, 0), hics::FolderModelShim::UriRole).toString());
        *stage = 1;startOwnCopy();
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
        std::fprintf(stderr, "PASS: independent native Wayland peer -> exact raw URI cut/copy receive cycles\n");
        QMetaObject::invokeMethod(window, resume, Qt::QueuedConnection);
        peer->deleteLater();
    });
    peer->setProgram(qEnvironmentVariable("HICS_FM_NATIVE_CLIPBOARD_PEER"));
    peer->start();
    return true;
}
}
