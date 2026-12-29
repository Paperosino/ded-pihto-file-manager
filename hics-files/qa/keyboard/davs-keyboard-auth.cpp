// REQ-KBD-131 §8.2. All interaction goes through the active window.
#include <QFile>
#include <QGuiApplication>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
#include <cstdio>
#include <cstdlib>

[[noreturn]] static void fail(const char *step) {
    std::fprintf(stderr, "FAIL DAVS-KEY %s\n", step);
    std::fflush(stderr);
    std::_Exit(91);
}

static QQuickItem *visible(QQuickItem *root, const char *name) {
    if (!root || !root->isVisible() || root->opacity() <= 0) return nullptr;
    if (root->objectName() == name) return root;
    for (auto *child : root->childItems())
        if (auto *found = visible(child, name)) return found;
    return nullptr;
}

static void exercise(QQuickWindow *window, QQuickItem *view) {
    QFile pipe;
    if (!pipe.open(stdin, QIODevice::ReadOnly)) fail("fixture pipe");
    const auto tokens = pipe.readAll();
    if (tokens.size() != 64) fail("fixture input");
    auto key = [&](Qt::Key code, Qt::KeyboardModifiers mods = Qt::NoModifier) {
        QTest::keyClick(window, code, mods);
        QCoreApplication::processEvents();
    };
    auto item = [&](const char *name) { return visible(window->contentItem(), name); };
    auto focused = [&](const char *name) {
        auto *field = item(name);
        return field && field->isEnabled() && field->hasActiveFocus();
    };
    auto reach = [&](const char *name) {
        for (int n = 0; n < 100 && !focused(name); ++n) key(Qt::Key_Tab);
        if (!focused(name)) fail(name);
        return item(name);
    };
    auto type = [&](const QByteArray &text) {
        key(Qt::Key_A, Qt::ControlModifier);
        for (char c : text) QTest::keyClick(window, c);
    };
    auto *places = window->findChild<QObject *>("placesModel");
    auto open = [&] {
        if (!QTest::qWaitFor([&] {
            auto *list = item("placesList");
            return view->hasActiveFocus() && list && list->property("count").toInt() > 0 &&
                   places && places->property("ready").toBool() && !places->property("busy").toBool();
        }, 8000)) fail("places");
        key(Qt::Key_F6);
        if (!QTest::qWaitFor([&] { return focused("placesList"); })) fail("places focus");
        key(Qt::Key_Backtab, Qt::ShiftModifier);
        if (!QTest::qWaitFor([&] { return focused("storageButton"); })) fail("network focus");
        key(Qt::Key_Space);
        if (!QTest::qWaitFor([&] {
            auto *address = item("serverAddress");
            auto *dialog = window->findChild<QObject *>("storageDialog");
            return dialog && dialog->property("opened").toBool() && address && address->isEnabled();
        }, 8000)) fail("dialog");
        auto *address = reach("serverAddress");
        if (!address->property("text").toString().isEmpty()) fail("stale address");
        const auto url = qgetenv("DAV_URL");
        type(url);
        if (address->property("text").toString().toLatin1() != url) fail("address");
        auto *user = reach("remoteUser");
        if (!user->property("text").toString().isEmpty()) fail("stale account");
        type("reader");
        key(Qt::Key_Return);
        if (!focused("remoteSecret")) fail("username Return");
    };
    open();
    auto *model = window->findChild<QObject *>("storageModel");
    auto *dialog = window->findChild<QObject *>("storageDialog");
    if (!model || !dialog) fail("missing native model");
    auto busy = [&] { return model->property("busy").toBool(); };
    auto empty = [&] {
        return model->property("remote").toString().isEmpty() &&
               model->property("preliminary").toString().isEmpty() &&
               !model->property("waiting").toBool() && !item("remoteRowName");
    };
    auto close = [&] {
        key(Qt::Key_Escape);
        if (!QTest::qWaitFor([&] {
            return !dialog->property("visible").toBool() && view->hasActiveFocus() && !busy() && empty();
        })) fail("Escape or focus restoration");
        for (const char *name : {"remoteSecret", "remoteUser", "serverAddress"}) {
            auto *field = window->findChild<QQuickItem *>(name);
            if (!field || !field->property("text").toString().isEmpty()) fail("retained field");
        }
    };
    auto submit = [&](bool correct) {
        if (!empty() || busy()) fail("unexpected previous session");
        auto *field = reach("remoteSecret");
        if (!field->property("text").toString().isEmpty() || field->property("echoMode").toInt() != 2)
            fail("unmasked or retained password");
        for (const char *name : {"anonymousAccess", "rememberPassword"}) {
            auto *control = item(name);
            if (!control || control->property("checked").toBool()) fail("credential mode");
        }
        const auto token = tokens.mid(correct ? 32 : 0, 32);
        type(token);
        if (field->property("text").toString().toLatin1() != token) fail("credential input");
        key(Qt::Key_Return);
        if (!field->property("text").toString().isEmpty()) fail("secret not cleared on submit");
    };
    auto held = [&](const char *path) {
        if (!QTest::qWaitFor([&] {
            auto *button = item("serverConnect");
            return busy() && empty() && button && button->isEnabled() &&
                   button->property("text").toString() == "Cancel" && QFile::exists(path);
        }, 6000)) fail("missing authenticated request");
    };
    auto capture = [&](const char *step) {
        if (!window->grabWindow().save(QString("/work/%1.png").arg(step))) fail("frame");
    };
    auto error = [&](const char *code, const char *message, int limit) {
        if (!QTest::qWaitFor([&] { return !busy() && item("storageError"); }, limit)) fail(code);
        if (!empty() || model->property("failure").toString() != code ||
            !item("storageError")->property("text").toString().contains(message)) fail("wrong error");
    };
    submit(false);
    error("signIn", "Check your username and password.", 8000);
    capture("denied");
    std::fprintf(stderr, "DAVS-KEY denied\n");
    submit(true);
    held("/work/held-1");
    QFile closing("/work/escape");
    if (!closing.open(QIODevice::WriteOnly | QIODevice::NewOnly)) fail("Escape marker");
    closing.close();
    close();
    if (!QTest::qWaitFor([] { return QFile::exists("/work/ended-1"); })) fail("socket not closed");
    std::fprintf(stderr, "DAVS-KEY closed\n");
    open();
    submit(true);
    held("/work/held-2");
    error("timeout", "The request timed out.", 36000);
    if (!QTest::qWaitFor([] { return QFile::exists("/work/ended-2"); })) fail("timeout socket");
    capture("timed-out");
    std::fprintf(stderr, "DAVS-KEY timed-out\n");
    submit(true);
    if (!QTest::qWaitFor([&] { return !busy() && item("remoteRowName"); }, 8000)) fail("retry");
    const auto listing = QJsonDocument::fromJson(model->property("remote").toString().toUtf8()).object();
    const auto rows = listing.value("items").toArray();
    if (listing.value("scheme").toString() != "https" || rows.size() != 1 ||
        rows.first().toObject().value("label").toString() != "private.txt" ||
        item("remoteRowName")->property("text").toString() != "private.txt" ||
        !model->property("failure").toString().isEmpty() || item("storageError") ||
        model->property("waiting").toBool()) fail("wrong listing");
    capture("listed");
    close();
    std::fprintf(stderr, "DAVS-KEY listed\n");
    qApp->quit();
}

static void setup() {
    qunsetenv("LD_PRELOAD");
    auto *timer = new QTimer(qApp);
    QObject::connect(timer, &QTimer::timeout, timer, [timer] {
        for (auto *candidate : QGuiApplication::allWindows()) {
            auto *window = qobject_cast<QQuickWindow *>(candidate);
            auto *view = window ? window->findChild<QQuickItem *>("folderView") : nullptr;
            if (!view || !view->hasActiveFocus()) continue;
            timer->stop();
            exercise(window, view);
            return;
        }
    });
    timer->start(50);
}
Q_COREAPP_STARTUP_FUNCTION(setup)
