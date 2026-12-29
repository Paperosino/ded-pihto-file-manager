// REQ-KBD-131 / REQ-NET-163. No programmatic focus, dispatch or pointer events.
#include <QFile>
#include <QGuiApplication>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
#include <cstdio>
#include <cstdlib>

template<typename... Args>
[[noreturn]] static void fail(const char *format, Args... args) {
    std::fprintf(stderr, "FAIL keyboard DAV: ");
    if constexpr (sizeof...(args) == 0) std::fputs(format, stderr);
    else std::fprintf(stderr, format, args...);
    std::fputc('\n', stderr);
    std::fflush(stderr);
    std::_Exit(91);
}

// ListView delegates belong to the visual tree, not necessarily the QObject tree.
static QQuickItem *visibleItem(QQuickItem *root, const QString &name) {
    if (!root || !root->isVisible() || !root->isEnabled()) return nullptr;
    if (root->objectName() == name) return root;
    for (auto *child : root->childItems())
        if (auto *found = visibleItem(child, name)) return found;
    return nullptr;
}

static void exercise(QQuickWindow *w, QQuickItem *view) {
    auto item = [&](const char *name) { return visibleItem(w->contentItem(), name); };
    auto focused = [&](const char *name) {
        auto *i = item(name);
        return i && i->hasActiveFocus();
    };
    auto key = [&](Qt::Key code, Qt::KeyboardModifiers mods = Qt::NoModifier) {
        QTest::keyClick(w, code, mods);
        QCoreApplication::processEvents();
    };
    auto wait = [&](auto condition, const char *why) {
        if (QTest::qWaitFor(condition, 10000)) return;
        auto *service = w->findChild<QObject *>("storageModel");
        fail("DAV keyboard %s focus=%s busy=%d waiting=%d failure=%s", why,
             w->activeFocusItem() ? qPrintable(w->activeFocusItem()->objectName()) : "-",
             service && service->property("busy").toBool(),
             service && service->property("waiting").toBool(),
             service ? qPrintable(service->property("failure").toString()) : "-");
    };
    auto reach = [&](const char *name) {
        wait([&] { return item(name) != nullptr; }, name);
        for (int n = 0; n < 100 && !focused(name); ++n) key(Qt::Key_Tab);
        wait([&] { return focused(name); }, name);
    };
    // Forward Tab from placesSearch skips storageButton when the list is populated.
    auto *places = w->findChild<QObject *>("placesModel");
    wait([&] {
        auto *list = item("placesList");
        return places && places->property("ready").toBool() && !places->property("busy").toBool() &&
               view->hasActiveFocus() && list && list->property("count").toInt() > 0;
    }, "populated places");
    key(Qt::Key_F6);
    wait([&] { return focused("placesList"); }, "places focus");
    key(Qt::Key_Backtab, Qt::ShiftModifier);
    wait([&] { return focused("storageButton"); }, "storage button");
    key(Qt::Key_Space);
    // ensureStorageDialog activates the synchronous Loader on first use.
    auto *dialog = w->findChild<QObject *>("storageDialog");
    auto *model = w->findChild<QObject *>("storageModel");
    if (!dialog || !model) fail("Missing storage controls after keyboard activation");
    auto flag = [&](const char *name) { return model->property(name).toBool(); };
    wait([&] { return dialog->property("opened").toBool() && !flag("busy") && item("serverAddress"); },
         "open storage");
    reach("serverAddress");
    key(Qt::Key_A, Qt::ControlModifier);
    const auto url = qEnvironmentVariable("DAV_URL");
    for (char c : url.toLatin1()) QTest::keyClick(w, c);
    if (!focused("serverAddress") || item("serverAddress")->property("text").toString() != url)
        fail("DAV address input");
    reach("anonymousAccess");
    if (!item("anonymousAccess")->property("checked").toBool()) key(Qt::Key_Space);
    reach("serverConnect");
    key(Qt::Key_Space);
    wait([&] { return !flag("busy") && item("downloadRemote-0"); }, "DAV listing");
    reach("downloadRemote-0");
    key(Qt::Key_Space);
    // The server holds a partial response until the GUI event loop acknowledges it.
    wait([&] { return flag("busy") && QFile::exists("/work/partial"); }, "partial transfer");
    QFile channel("/work/events");
    if (!channel.open(QIODevice::WriteOnly | QIODevice::Unbuffered)) fail("DAV event channel");
    QTimer::singleShot(0, &channel, [&] {
        if (!flag("busy") || channel.write("U", 1) != 1) fail("No GUI event during transfer");
    });
    wait([&] { return flag("waiting") && !flag("busy") && item("transferWaiting") &&
                      focused("retryTransfer"); }, "automatic retry focus");
    if (QFile::exists("/work/home/remote.txt") || !w->grabWindow().save("/work/waiting.png"))
        fail("Premature publication or missing waiting frame");
    key(Qt::Key_Backtab, Qt::ShiftModifier);
    if (!focused("discardTransfer")) fail("Waiting queue keyboard traversal");
    reach("retryTransfer");
    if (!flag("waiting")) fail("Lost pending download");
    QTest::keyPress(w, Qt::Key_Space);
    if (channel.write("R", 1) != 1) fail("Missing keyboard event");
    QTest::keyRelease(w, Qt::Key_Space);
    wait([&] { return !flag("busy") && !flag("waiting") && !item("transferWaiting") &&
                      model->property("failure").toString().isEmpty() &&
                      model->property("notice").toString() == "download" &&
                      QFile::exists("/work/home/remote.txt"); }, "manual restart");
    if (!w->grabWindow().save("/work/download.png")) fail("Missing completion frame");
    key(Qt::Key_Escape);
    wait([&] { return !dialog->property("visible").toBool() && view->hasActiveFocus(); }, "return");
    fprintf(stderr, "keyboard DAV retry complete\n");
    qApp->quit();
}

static void setup() {
    qunsetenv("LD_PRELOAD");
    auto *timer = new QTimer(qApp);
    QObject::connect(timer, &QTimer::timeout, timer, [timer] {
        for (auto *window : QGuiApplication::allWindows()) {
            auto *w = qobject_cast<QQuickWindow *>(window);
            auto *view = w ? w->findChild<QQuickItem *>("folderView") : nullptr;
            if (!view || !view->hasActiveFocus()) continue;
            timer->stop();
            exercise(w, view);
            return;
        }
    });
    timer->start(50);
}
Q_COREAPP_STARTUP_FUNCTION(setup)
