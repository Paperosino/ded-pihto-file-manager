#include <QGuiApplication>
#include <QPalette>
#include <QQuickWindow>
#include <QTest>
#include <QSignalSpy>
#include <QTimer>

namespace {
void exercise(QQuickWindow *window, QObject *theme) {
    const bool shell = qgetenv("XDG_CURRENT_DESKTOP") == "HICS:Hyprland";
    const auto matches = [&](QColor surface, QColor primary) {
        return theme->property("qtAppearance").toBool() == !shell &&
               theme->property("surface").value<QColor>() == surface &&
               theme->property("primary").value<QColor>() == primary &&
               window->color() == surface;
    };
    const QColor surface(qEnvironmentVariable("EXPECTED_SURFACE"));
    const QColor primary(qEnvironmentVariable("EXPECTED_PRIMARY"));
    auto palette = QGuiApplication::palette();
    if (!QTest::qWaitFor([&] {
            return shell ? matches(surface, primary) :
                           matches(palette.window().color(), palette.highlight().color());
        }))
        qFatal("initial appearance mismatch: %s %s", qPrintable(window->color().name()),
               qPrintable(theme->property("primary").toString()));
    palette.setColor(QPalette::Window, QColor("#172535"));
    palette.setColor(QPalette::WindowText, QColor("#f0f3ff"));
    palette.setColor(QPalette::Text, QColor("#f0f3ff"));
    palette.setColor(QPalette::ButtonText, QColor("#f0f3ff"));
    palette.setColor(QPalette::Base, QColor("#122030"));
    palette.setColor(QPalette::AlternateBase, QColor("#253648"));
    palette.setColor(QPalette::Button, QColor("#2e4155"));
    palette.setColor(QPalette::HighlightedText, QColor("#122030"));
    palette.setColor(QPalette::Highlight, QColor("#ffba46"));
    QGuiApplication::setPalette(palette);
    if (!QTest::qWaitFor([&] {
            return shell ? matches(surface, primary) :
                           matches(palette.window().color(), palette.highlight().color());
        }))
        qFatal("live palette mismatch");
    QSignalSpy presented(window, &QQuickWindow::frameSwapped);
    window->update();
    if (!QTest::qWaitFor([&] { return !presented.isEmpty(); }))
        qFatal("no updated frame");
    if (!window->grabWindow().save("/work/theme.png"))
        qFatal("missing window");
    fprintf(stderr, "PASS %s %s %s\n", qgetenv("XDG_CURRENT_DESKTOP").constData(),
            qPrintable(window->color().name()), qPrintable(theme->property("primary").toString()));
    qApp->quit();
}
void start() {
    auto *timer = new QTimer(qApp);
    QObject::connect(timer, &QTimer::timeout, timer, [timer] {
        for (auto *w : QGuiApplication::allWindows()) {
            auto *window = qobject_cast<QQuickWindow *>(w);
            if (!window || !window->isVisible()) continue;
            if (auto *theme = window->property("themeTokens").value<QObject *>()) {
                timer->stop();
                exercise(window, theme);
                return;
            }
        }
    });
    timer->start(100);
}
}
Q_COREAPP_STARTUP_FUNCTION(start)
