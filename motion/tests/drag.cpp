#include "drag.h"
#include "host.h"
#include <QGuiApplication>
#include <QMouseEvent>
#include <QQuickWindow>
#include <cmath>

class Host : public MotionHost {
public:
    using MotionHost::componentComplete;
    Time now{};
    Time readTime() const override { return now; }
};

int main(int argc, char **argv) {
    QGuiApplication app(argc, argv);
    QQuickWindow window;
    window.resize(320, 80);
    window.show();
    Host host;
    host.setParentItem(window.contentItem());
    host.componentComplete();
    MotionScalar channel;
    MotionDragArea drag(window.contentItem());
    drag.setSize({300, 70});
    drag.setTravel(200);
    drag.setChannel(&channel);
    if (!host.track(&channel))
        return 1;
    app.processEvents();
    int proposals = 0;
    double velocity = 0;
    QObject::connect(&drag, &MotionDragArea::proposed, [&](bool endpoint, double speed) {
        ++proposals;
        velocity = speed;
        drag.setSelected(endpoint);
    });
    const auto down = QEvent::MouseButtonPress, move = QEvent::MouseMove, up = QEvent::MouseButtonRelease;
    auto input = [&](QEvent::Type type, int ms, double x) {
        const QPointF point(x, 20);
        QMouseEvent event(type, point, point, point, type == move ? Qt::NoButton : Qt::LeftButton,
                          type == up ? Qt::NoButton : Qt::LeftButton, Qt::NoModifier);
        event.setTimestamp(ms);
        QCoreApplication::sendEvent(&window, &event);
    };
    auto finish = [&](bool endpoint) {
        host.now += std::chrono::seconds(1);
        return QMetaObject::invokeMethod(&window, "afterAnimating", Qt::DirectConnection)
            && !channel.active() && !drag.driven() && drag.position() == double(endpoint)
            && channel.velocity() == 0;
    };
    input(down, 100, 15);
    input(move, 170, 95);
    input(up, 251, 95);
    if (proposals != 1 || velocity != 0 || drag.selected() || !finish(false))
        return 2;
    input(down, 300, 10);
    input(move, 320, 20);
    input(move, 320, 60);
    input(up, 320, 60);
    if (proposals != 2 || velocity != 4 || !drag.selected() || channel.velocity() != 4
        || channel.value() != 0.25 || !finish(true))
        return 3;
    input(down, 400, 213);
    input(move, 420, 53);
    if (!drag.driven() || std::abs(drag.position() - 0.2) > 1e-10)
        return 4;
    drag.ungrabMouse();
    input(up, 430, 53);
    if (proposals != 2 || channel.velocity() != 0 || !finish(true))
        return 5;
    drag.setSpeedLimit(3);
    input(down, 500, 217);
    input(move, 530, 37);
    input(move, 540, 77);
    input(up, 550, 87);
    if (proposals != 3 || velocity != 3 || !drag.selected() || !finish(true))
        return 6;
    input(down, 600, 211);
    input(move, 610, 161);
    input(up, 620, 161);
    if (proposals != 4 || velocity != -3 || drag.selected() || !finish(false))
        return 7;
    input(down, 700, 11);
    input(move, 720, 71);
    drag.setSelected(true);
    drag.cancelGesture();
    input(up, 730, 41);
    if (proposals != 4 || !finish(true))
        return 8;
    qInfo() << "PASS slow fling ungrab reversal duplicate limit model";
}
