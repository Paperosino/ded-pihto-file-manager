// REQ-KBD-131 §8.2.4. Exercise credentials without sending them to any server.
#include <QGuiApplication>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
#include <cstdlib>

[[noreturn]] static void fail(const char *reason) {
    fprintf(stderr, "FAIL storage keyboard: %s\n", reason);
    std::_Exit(91);
}

static void exercise(QQuickWindow *window, QQuickItem *view) {
    auto key = [window](Qt::Key code, Qt::KeyboardModifiers mods = Qt::NoModifier) {
        QTest::keyClick(window, code, mods);
        QCoreApplication::processEvents();
    };
    auto item = [window](const char *name) {
        for (auto *candidate : window->findChildren<QQuickItem *>(QString::fromLatin1(name)))
            if (candidate->isVisible()) return candidate;
        return static_cast<QQuickItem *>(nullptr);
    };
    auto reach = [&](const char *name) {
        fprintf(stderr, "Seeking %s\n", name);
        for (int step = 0; step < 100; ++step) {
            auto *target = item(name);
            if (target && target->hasActiveFocus() && target->isVisible() && target->isEnabled())
                return target;
            key(Qt::Key_Tab);
        }
        fprintf(stderr, "Tab target=%s active=%s\n", name,
                window->activeFocusItem() ? qPrintable(window->activeFocusItem()->objectName()) : "-");
        fail("unreachable control");
    };
    auto type = [&](const char *text) {
        key(Qt::Key_A, Qt::ControlModifier);
        for (char c : QByteArray(text))
            QTest::keyClick(window, c);
    };
    reach("placesSearch");
    key(Qt::Key_Tab);
    key(Qt::Key_Backtab, Qt::ShiftModifier);
    reach("storageButton");
    key(Qt::Key_Space);
    if (!QTest::qWaitFor([&] {
        auto *field = item("serverAddress");
        return field && field->isVisible() && field->isEnabled();
    })) fail("Network and drives unavailable");
    auto address = [&](const char *url) {
        auto *field = reach("serverAddress");
        type(url);
        if (field->property("text").toString() != QString::fromLatin1(url))
            fail("Unexpected keyboard address");
        auto *hint = item("serverExample");
        const auto scheme = QString::fromLatin1(url).section(':', 0, 0);
        if (!hint || !hint->isVisible() ||
            !hint->property("text").toString().contains(scheme + "://server/files/"))
            fail("Missing protocol-specific example");
    };
    address("ftp://example.invalid");
    auto *user = reach("remoteUser");
    type("fixture");
    key(Qt::Key_Return);
    auto *secret = item("remoteSecret");
    if (!secret || !secret->hasActiveFocus() || !secret->isVisible())
        fail("Username did not transfer focus to secret");
    type("temporary");
    if (user->property("text").toString() != "fixture" || secret->property("text").toString().size() != 9)
        fail("Input fixture missing");
    auto *anonymous = reach("anonymousAccess");
    key(Qt::Key_Space);
    if (!anonymous->property("checked").toBool() || user->isEnabled() || secret->isVisible()
        || !user->property("text").toString().isEmpty() || !secret->property("text").toString().isEmpty())
        fail("Anonymous mode retained credentials");
    fprintf(stderr, "PASS keyboard FTP anonymous clears credentials\n");
    address("ftps://example.invalid:990");
    auto *implicit = item("implicitMode");
    if (!implicit || !implicit->isVisible() || implicit->isEnabled() || !implicit->property("checked").toBool())
        fail("Port 990 must enforce implicit TLS");
    address("ftps://example.invalid");
    reach("implicitMode");
    key(Qt::Key_Space);
    if (!implicit->property("checked").toBool()) fail("Cannot select implicit TLS");
    fprintf(stderr, "PASS keyboard FTPS automatic and manual mode\n");
    address("sftp://example.invalid");
    auto *agent = reach("sshAgent");
    if (agent->property("checked").toBool()) key(Qt::Key_Space);
    reach("remoteSecret");
    type("temporary");
    if (secret->property("text").toString().size() != 9) fail("Missing SFTP fixture");
    reach("sshAgent");
    key(Qt::Key_Space);
    if (!agent->property("checked").toBool() || secret->isVisible()
        || !secret->property("text").toString().isEmpty())
        fail("SSH agent retained password");
    fprintf(stderr, "PASS keyboard SSH agent clears password\n");
    reach("remoteUser");
    type("fixture");
    key(Qt::Key_Return);
    auto *connect = item("serverConnect");
    if (!connect || !connect->isEnabled() || !connect->hasActiveFocus()) fail("Agent username should focus Connect");
    fprintf(stderr, "PASS keyboard SSH agent focus Connect\n");
    reach("sshAgent");
    key(Qt::Key_Space);
    reach("remoteSecret");
    type("temporary");
    auto *remember = reach("rememberPassword");
    if (!remember->property("checked").toBool()) key(Qt::Key_Space);
    reach("forgetPassword");
    key(Qt::Key_Space);
    if (!secret->property("text").toString().isEmpty())
        fail("Forget retained the typed secret");
    reach("remoteSecret");
    type("temporary");
    auto *system = reach("systemMode");
    key(Qt::Key_Space);
    if (!system->property("checked").toBool() || agent->property("checked").toBool()
        || remember->property("checked").toBool() || !secret->property("text").toString().isEmpty())
        fail("System route retained native credentials");
    key(Qt::Key_Escape);
    if (!QTest::qWaitFor([&] { return view->hasActiveFocus() && !user->isVisible(); }))
        fail("Escape did not restore file focus");
    fprintf(stderr, "PASS keyboard storage focus restored\n");
    qApp->quit();
}

static void start() {
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    for (auto *w : QGuiApplication::allWindows()) {
      auto *window = qobject_cast<QQuickWindow *>(w);
      if (!window || !window->isVisible())
        continue;
      auto *view = window->findChild<QQuickItem *>("folderView");
      if (view && view->hasActiveFocus()) {
        timer->stop();
        exercise(window, view);
        return;
      }
    }
  });
  timer->start(100);
}
Q_COREAPP_STARTUP_FUNCTION(start)
