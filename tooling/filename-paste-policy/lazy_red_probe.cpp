// Harmless RED-first lazy-clipboard regression. This file intentionally uses
// only the pre-lifetime-fix policy API, so its commit can run against old code.
#include "filename_paste_policy.h"
#include <QClipboard>
#include <QGuiApplication>
#include <QMimeData>
#include <QQuickWindow>
#include <cstdio>
#include <functional>
class LazyMimeData : public QMimeData {
public:
    explicit LazyMimeData(std::function<void()> callback) : hook(std::move(callback)) {}
    QStringList formats() const override { return {QStringLiteral("text/plain")}; }
    mutable bool armed = false;
    mutable bool fired = false;
protected:
    QVariant retrieveData(const QString& mimeType, QMetaType) const override {
        if (!mimeType.startsWith("text/plain")) return {};
        if (armed && !fired) { fired = true; hook(); }
        return QStringLiteral("injected");
    }
private:
    std::function<void()> hook;
};
int main(int argc, char** argv) {
    QGuiApplication app(argc, argv);
    std::printf("SDK=%s runtime=%s platform=%s\n", QT_VERSION_STR, qVersion(), qPrintable(QGuiApplication::platformName()));
    QQuickWindow window;
    QQuickTextInput field(window.contentItem());
    field.setText("stable"); field.select(1, 3);
    hics::FilenamePastePolicy policy;
    policy.setTarget(&field);
    auto* data = new LazyMimeData([&] { field.setReadOnly(true); });
    QGuiApplication::clipboard()->setMimeData(data);
    data->armed = true;
    policy.paste();
    if (policy.metaObject()->indexOfProperty("busy") >= 0) {
        QCoreApplication::processEvents();
        if (data->fired || field.text() != "stable" || field.isReadOnly() || policy.property("busy").toBool()) {
            std::fprintf(stderr, "FAIL async policy invoked untrusted lazy retrieval or remained busy\n");
            return 1;
        }
        std::puts("PASS async policy never invokes untrusted lazy retrieval");
        return 0;
    }
    if (!data->fired) { std::fprintf(stderr, "FAIL lazy callback did not execute; not a valid reentrancy run\n"); return 2; }
    if (field.text() != "stable") {
        std::fprintf(stderr, "FAIL lazy readOnly transition allowed stale paste (harmless RED oracle)\n");
        return 1;
    }
    std::puts("PASS lazy readOnly transition discarded stale clipboard return");
}
