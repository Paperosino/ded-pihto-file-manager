// Only drive the real focused Wayland window. Never activate it from the test.
#include <QFile>
#include <QQuickWindow>
#include <QQuickItem>
#include <QScreen>
#include <QTest>
#include <QTimer>

static QQuickItem *findItem(QQuickItem *root, const QString &name) {
    if (!root || !root->isVisible()) return nullptr;
    if (root->objectName() == name) return root;
    for (auto *child : root->childItems())
        if (auto *hit = findItem(child, name)) return hit;
    return nullptr;
}

static void driveParent() {
    auto *timer = new QTimer(qApp);
    QObject::connect(timer, &QTimer::timeout, timer, [] {
        auto *window = qobject_cast<QQuickWindow *>(QGuiApplication::focusWindow());
        if (!window || !window->isActive() || !window->isExposed()) {
            for (auto *candidate : QGuiApplication::allWindows())
                if (candidate->isVisible()) return;
            const auto base = qEnvironmentVariable("PROVIDER_OUT");
            if (QFile::exists(base + "/Exit.screen") && !QFile::exists(base + "/Exit.hidden")) {
                QFile hidden(base + "/Exit.hidden");
                if (!hidden.open(QIODevice::NewOnly | QIODevice::WriteOnly)) qFatal("hidden");
                hidden.write("closed");
            }
            return;
        }
        auto *title = findItem(window->contentItem(), "portalPickerTitle");
        if (!title) return;
        const QString tag = title->property("text").toString();
        if (tag != "First" && tag != "Second" && tag != "Alpha" && tag != "Beta" && tag != "Leave" && tag != "Exit" && tag != "Keyboard") qFatal("Unknown title");
        auto *button = findItem(window->contentItem(), "portalPickerConfirm");
        if (!button || !button->isEnabled()) return;
        const auto file = qEnvironmentVariable("PROVIDER_OUT") + "/" + tag;
        if (!QFile::exists(file + ".screen")) {
            if (!window->grabWindow().save(file + ".png")) qFatal("capture");
            QFile screen(file + ".screen");
            if (!screen.open(QIODevice::NewOnly | QIODevice::WriteOnly)) qFatal("screen");
            screen.write(window->screen()->name().toUtf8());
        }
        if (!QFile::remove(file + ".reply")) return;
        if (tag == "First" || tag == "Beta" || tag == "Keyboard") QTest::keyClick(window, Qt::Key_Escape);
        else QTest::mouseClick(window, Qt::LeftButton, Qt::NoModifier,
                              button->mapToScene(button->boundingRect().center()).toPoint());
    });
    timer->start(70);
}
Q_COREAPP_STARTUP_FUNCTION(driveParent)
