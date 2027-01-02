// Independent Qt Wayland process used only by the native interoperability gate.
// Public QClipboard reads here are a test oracle, never the application's async reader.
#include <QGuiApplication>
#include <QtGui/qguiapplication_platform.h>
#include <wayland-client-core.h>
#include <QClipboard>
#include <QFile>
#include <QJsonDocument>
#include <QJsonObject>
#include <QJsonArray>
#include <QMimeData>
#include <QSocketNotifier>
#include <QRasterWindow>
#include <QPainter>
#include <QPaintEvent>
#include <cstdio>
#include <unistd.h>

// Stock Qt may synthesize a document portal offer for a list of local
// QUrls. The bus-less raw-byte transport fixture has no transferable files.
// Leave formats() and data() intact for the Wayland producer. Suppress the
// hasUrls() shortcut only in the raw fixture. The protocol log must show
// both text/uri-list receives. Portal scenarios use the default QMimeData.
class WireMimeData final : public QMimeData {
public:
    bool hasFormat(const QString& type) const override {
        return type != QStringLiteral("text/uri-list") && QMimeData::hasFormat(type);
    }
};

static void reply(const QJsonObject& value) {
    const auto bytes = QJsonDocument(value).toJson(QJsonDocument::Compact);
    std::fwrite(bytes.constData(), 1, bytes.size(), stdout);
    std::fputc('\n', stdout);
    std::fflush(stdout);
}
class PeerWindow final : public QRasterWindow {
public:
    qint64 frameSequence = 0;
protected:
    bool event(QEvent* event) override {
        // Delivered by Qt's native Wayland pointer-enter path. Do not fabricate
        // protocol serials or publish merely because keyboard focus arrived.
        if (event->type() == QEvent::Enter) reply({{"pointerEntered", true}});
        return QRasterWindow::event(event);
    }
    void paintEvent(QPaintEvent*) override {
        QPainter painter(this);
        painter.fillRect(QRect(QPoint(), size()), QColor(36, 42, 54));
        painter.setPen(Qt::white);
        painter.drawText(QRect(QPoint(), size()), Qt::AlignCenter, QStringLiteral("Native clipboard peer"));
        reply({{"painted", true}, {"seq", ++frameSequence}});
    }
};
int main(int argc, char** argv) {
    QGuiApplication app(argc, argv);
    if (app.platformName() != QStringLiteral("wayland")) return 2;
    app.setQuitOnLastWindowClosed(false);
    PeerWindow window;
    window.setTitle(QStringLiteral("hics native clipboard peer"));
    window.resize(320, 160);
    QFile input;
    if (!input.open(STDIN_FILENO, QIODevice::ReadOnly, QFileDevice::DontCloseHandle)) return 3;
    QByteArray pending;
    QSocketNotifier notifier(STDIN_FILENO, QSocketNotifier::Read);
    QObject::connect(&notifier, &QSocketNotifier::activated, &app, [&] {
        char bytes[4096];
        const auto count = ::read(STDIN_FILENO, bytes, sizeof(bytes));
        if (count <= 0) { app.quit(); return; }
        pending.append(bytes, count);
        if (pending.size() > 1024 * 1024) { app.exit(4); return; }
        while (pending.contains('\n')) {
            const auto end = pending.indexOf('\n');
            QJsonParseError error;
            const auto document = QJsonDocument::fromJson(pending.left(end), &error);
            pending.remove(0, end + 1);
            if (error.error != QJsonParseError::NoError || !document.isObject()) {
                reply({{"error", "invalid command"}}); continue;
            }
            const auto command = document.object();
            const auto op = command.value("op").toString();
            reply({{"command", op}});
            const auto modeName = command.value("mode").toString("clipboard");
            const auto mode = modeName == "primary" ? QClipboard::Selection : QClipboard::Clipboard;
            if (modeName != "clipboard" && modeName != "primary") {
                reply({{"error", "invalid mode"}}); continue;
            }
            if (mode == QClipboard::Selection && !app.clipboard()->supportsSelection()) {
                reply({{"error", "primary unavailable"}}); continue;
            }
            if (op == "show") { if (command.value("fullscreen").toBool()) window.showFullScreen(); else window.show(); window.requestActivate(); reply({{"shown", true}, {"frame", window.frameSequence}}); window.update(); window.requestUpdate(); }
            else if (op == "sync") {
                // Fixture control only: acknowledge compositor processing of all
                // earlier requests on Qt's own display after painting/unmapping.
                // Driver's bounded wait kills this process if the server stalls.
                auto* native = app.nativeInterface<QNativeInterface::QWaylandApplication>();
                const int status = native && native->display() ? wl_display_roundtrip(native->display()) : -1;
                reply({{"synchronized", status >= 0}, {"syncStatus", status}, {"active", window.isActive()}, {"width", window.width()}, {"height", window.height()}, {"fullscreen", window.visibility() == QWindow::FullScreen}});
            }
            else if (op == "hide") { window.hide(); reply({{"hidden", true}}); }
            else if (op == "publishText") {
                const auto text = command.value("text");
                if (!text.isString() || text.toString().toUtf8().size() > 256 * 1024) {
                    reply({{"error", "text must be a string of at most 256 KiB UTF-8"}}); continue;
                }
                auto* mime = new QMimeData;
                mime->setData("text/plain;charset=utf-8", text.toString().toUtf8());
                mime->setData("text/plain", text.toString().toUtf8());
                app.clipboard()->setMimeData(mime, mode);
                reply({{"published", true}, {"mode", modeName}, {"utf8Bytes", text.toString().toUtf8().size()},
                    {"owns", mode == QClipboard::Selection ? app.clipboard()->ownsSelection() : app.clipboard()->ownsClipboard()}});
            }
            else if (op == "publish") {
                QMimeData* mime = qEnvironmentVariableIsSet("HICS_PEER_RAW_URI")
                    ? static_cast<QMimeData*>(new WireMimeData) : new QMimeData;
                const auto formats = command.value("formats").toObject();
                const auto profile = qEnvironmentVariable("HICS_TEST_OFFER_PROFILE");
                for (auto it = formats.begin(); it != formats.end(); ++it) {
                    if (profile == "dolphin" && it.key() == "x-special/gnome-copied-files") continue;
                    if ((profile == "nautilus" || profile == "thunar") && it.key() == "application/x-kde-cutselection") continue;
                    if (profile == "thunar" && it.key() == "text/uri-list") continue;
                    mime->setData(it.key(), QByteArray::fromBase64(it.value().toString().toLatin1()));
                }
                if (!profile.isEmpty()) {
                    reply({{"offerProfile", profile}, {"offered", QJsonArray::fromStringList(mime->formats())}});
                }
                app.clipboard()->setMimeData(mime, mode);
                reply({{"published", true}, {"mode", modeName}, {"owns", mode == QClipboard::Selection ? app.clipboard()->ownsSelection() : app.clipboard()->ownsClipboard()}});
            } else if (op == "read") {
                QJsonObject formats;
                const auto* mime = app.clipboard()->mimeData(mode);
                for (const auto& format : {"text/uri-list", "x-special/gnome-copied-files", "application/x-kde-cutselection", "text/plain"})
                    if (mime && mime->hasFormat(QString::fromLatin1(format)))
                        formats.insert(QString::fromLatin1(format), QString::fromLatin1(mime->data(QString::fromLatin1(format)).toBase64()));
                reply({{"formats", formats}});
            } else if (op == "clear") { app.clipboard()->clear(mode); reply({{"cleared", true}}); }
            else if (op == "quit") { reply({{"quitting", true}}); app.quit(); }
            else reply({{"error", "unknown command"}});
        }
    });
    QObject::connect(app.clipboard(), &QClipboard::dataChanged, &app, [&] {
        reply({{"changed", true}, {"owns", app.clipboard()->ownsClipboard()}});
    });
    QObject::connect(app.clipboard(), &QClipboard::selectionChanged, &app, [&] {
        reply({{"selectionChanged", true}, {"owns", app.clipboard()->ownsSelection()}});
    });
    QObject::connect(&window, &QWindow::activeChanged, &app, [&] { reply({{"active", window.isActive()}}); });
    reply({{"ready", true}, {"pid", static_cast<qint64>(::getpid())}, {"platform", app.platformName()},
        {"nativePointerEnterEvents", true}, {"supportsSelection", app.clipboard()->supportsSelection()},
        {"hicsClipboardExtension", QGuiApplication::platformFunction("hics_wayland_clipboard_receive_v1") != nullptr}});
    return app.exec();
}
