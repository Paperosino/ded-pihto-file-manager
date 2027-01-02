// Component acceptance endpoint: real foreign offer -> actual async policy.
// The driver supplies native pointer focus; commands are not GUI reachability proof.
#include "filename_paste_policy.h"
#include "filename_clipboard_reader.h"
#include <QGuiApplication>
#include <QtGui/qguiapplication_platform.h>
#include <wayland-client-core.h>
#include <QClipboard>
#include <QJsonDocument>
#include <QJsonObject>
#include <QQuickWindow>
#include <QSocketNotifier>
#include <QTimer>
#include <atomic>
#include <cstdio>
#include <unistd.h>

static void reply(QJsonObject object) {
    const auto bytes = QJsonDocument(object).toJson(QJsonDocument::Compact);
    std::fwrite(bytes.constData(), 1, bytes.size(), stdout);
    std::fputc('\n', stdout); std::fflush(stdout);
}
class Window : public QQuickWindow {
    bool event(QEvent* e) override {
        if (e->type() == QEvent::Enter) reply({{"pointerEntered", true}});
        return QQuickWindow::event(e);
    }
};
int main(int argc, char** argv) {
    QGuiApplication app(argc, argv);
    if (app.platformName() != "wayland") return 2;
    app.setQuitOnLastWindowClosed(false);
    std::atomic<qint64> frameSequence{0};
    Window window;
    window.setTitle("hics filename policy native probe");
    window.resize(480, 200); window.setColor(QColor(36,42,54));
    QQuickTextInput field(window.contentItem());
    field.setWidth(450); field.setHeight(100); field.setColor(Qt::white);
    hics::FilenamePastePolicy policy;
    policy.setTarget(&field);
    QString before, expected, error;
    bool awaiting = false, adjusted = false, rejected = false;
    auto snapshot = [&] {
        return QJsonObject{{"text", field.text()}, {"cursor", field.cursorPosition()},
            {"start", field.selectionStart()}, {"end", field.selectionEnd()},
            {"undo", field.canUndo()}, {"busy", policy.busy()},
            {"confirmationBlocked", policy.confirmationBlocked()}, {"error", error},
            {"adjusted", adjusted}, {"rejected", rejected}, {"active", window.isActive()}};
    };
    QTimer settle, deadline;
    settle.setSingleShot(true); deadline.setSingleShot(true); deadline.setInterval(7000);
    QObject::connect(&policy, &hics::FilenamePastePolicy::readFailed, &app, [&](const QString& value) { error=value; });
    QObject::connect(&policy, &hics::FilenamePastePolicy::adjusted, &app, [&](bool) { adjusted=true; });
    QObject::connect(&policy, &hics::FilenamePastePolicy::rejected, &app, [&] { rejected=true; });
    QObject::connect(&policy, &hics::FilenamePastePolicy::busyChanged, &app, [&] {
        if (awaiting && !policy.busy()) settle.start(0); // callback applies after busyChanged
    });
    QObject::connect(&settle, &QTimer::timeout, &app, [&] {
        if (!awaiting || policy.busy()) return;
        awaiting=false; deadline.stop();
        auto result=snapshot(); result.insert("completed", true);
        result.insert("exact", field.text()==expected); reply(result);
    });
    QObject::connect(&deadline, &QTimer::timeout, &app, [&] {
        reply({{"fatal", "policy did not settle within fixture deadline"}}); app.exit(5);
    });
    QObject::connect(&window, &QQuickWindow::frameSwapped, &app, [&] {
        // Count at emission, including threaded renderers; report on the GUI
        // thread so queued old reports cannot cross the show acknowledgement.
        const qint64 seq = ++frameSequence;
        QMetaObject::invokeMethod(&app, [seq] { reply({{"painted", true}, {"seq", seq}}); }, Qt::QueuedConnection);
    }, Qt::DirectConnection);
    QObject::connect(&window, &QWindow::activeChanged, &app, [&] { reply({{"active", window.isActive()}}); });
    QByteArray pending;
    QSocketNotifier input(STDIN_FILENO, QSocketNotifier::Read);
    QObject::connect(&input, &QSocketNotifier::activated, &app, [&] {
        char bytes[4096]; const auto n=::read(STDIN_FILENO, bytes, sizeof(bytes));
        if (n<=0) { app.quit(); return; }
        pending.append(bytes,n);
        if (pending.size()>1024*1024) { app.exit(4); return; }
        while (pending.contains('\n')) {
            const auto end=pending.indexOf('\n'); QJsonParseError parse;
            const auto doc=QJsonDocument::fromJson(pending.left(end), &parse); pending.remove(0,end+1);
            if (parse.error!=QJsonParseError::NoError || !doc.isObject()) { reply({{"error","invalid command"}}); continue; }
            const auto c=doc.object(); const auto op=c.value("op").toString();
            if (op=="show") { if (c.value("fullscreen").toBool()) window.showFullScreen(); else window.show(); window.requestActivate(); window.update(); reply({{"shown",true},{"frame",frameSequence.load()}}); }
            else if (op == "sync") {
                // Fixture control only: acknowledge compositor processing of all
                // earlier requests on Qt's own display after painting/unmapping.
                // Driver's bounded wait kills this process if the server stalls.
                auto* native = app.nativeInterface<QNativeInterface::QWaylandApplication>();
                const int status = native && native->display() ? wl_display_roundtrip(native->display()) : -1;
                reply({{"synchronized", status >= 0}, {"syncStatus", status}, {"active", window.isActive()}, {"width", window.width()}, {"height", window.height()}, {"fullscreen", window.visibility() == QWindow::FullScreen}});
            }
            else if (op=="hide") { window.hide(); reply({{"hidden",true}}); }
            else if (op=="prepare") {
                if (awaiting) { reply({{"error","request pending"}}); continue; }
                policy.invalidateScope(); field.deselect(); before=c.value("text").toString(); field.setText(before);
                policy.setEscaped(c.value("escaped").toBool());
                field.setCursorPosition(c.value("cursor").toInt(before.size()));
                if(c.contains("start")) field.select(c.value("start").toInt(), c.value("end").toInt());
                field.forceActiveFocus(); error.clear(); adjusted=false; rejected=false;
                auto state=snapshot(); state.insert("prepared",true); reply(state);
            } else if(op=="publishText") {
                const auto mode=c.value("mode");
                if (!c.value("text").isString() || !mode.isString()
                        || (mode.toString()!="clipboard" && mode.toString()!="primary")) {
                    reply({{"error","publishText requires string text and clipboard or primary mode"}}); continue;
                }
                const bool primary=mode.toString()=="primary";
                auto* clipboard=app.clipboard();
                if (primary && !clipboard->supportsSelection()) {
                    reply({{"error","PRIMARY unsupported"}}); continue;
                }
                // Fixture control deliberately remains available during a read:
                // replace its foreign owner without changing editor focus/state.
                hics::FilenameClipboardReader::publishText(c.value("text").toString(), primary);
                auto state=snapshot(); state.insert("localPublished",true);
                state.insert("owns",primary ? clipboard->ownsSelection() : clipboard->ownsClipboard());
                reply(state);
            } else if(op=="paste") {
                if(awaiting || !c.value("expected").isString()) { reply({{"error","pending or missing expected text"}}); continue; }
                const auto mode=c.value("mode").toString("clipboard");
                if(mode!="clipboard" && mode!="primary") { reply({{"error","invalid mode"}}); continue; }
                expected=c.value("expected").toString(); awaiting=true; error.clear(); deadline.start();
                policy.paste(mode=="primary");
                reply({{"admitted",true},{"busy",policy.busy()}});
                if(!policy.busy()) settle.start(0);
            } else if(op=="undo") {
                field.undo(); auto state=snapshot(); state.insert("undone",true);
                state.insert("exact",field.text()==before); reply(state);
            } else if(op=="observe") { auto state=snapshot(); state.insert("observed",true); reply(state); }
            else if(op=="invalidate") { policy.invalidateScope(); reply({{"invalidated",true}}); }
            else if(op=="quit") { reply({{"quitting",true}}); app.quit(); }
            else reply({{"error","unknown command"}});
        }
    });
    reply({{"ready",true},{"pid",qint64(::getpid())},{"sdk",QT_VERSION_STR},{"runtime",qVersion()},
        {"supportsSelection",app.clipboard()->supportsSelection()},
        {"nativeV2",QGuiApplication::platformFunction("hics_wayland_clipboard_receive_v2")!=nullptr}});
    return app.exec();
}
