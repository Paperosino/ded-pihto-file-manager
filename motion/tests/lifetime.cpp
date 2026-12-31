#include "reply.h"
#include <QTimer>
#include <QEventLoop>
#include <QGuiApplication>
#include <QQuickItemGrabResult>
#include <QQuickWindow>
#include <memory>

static bool snapshot(bool destroy) {
    auto window = std::make_unique<QQuickWindow>();
    window->resize(100, 100);
    window->show();
    QPointer<QQuickItem> target = window->contentItem();
    MotionReply reply;
    const auto ticket = reply.begin(target);
    if (ticket.isEmpty())
        return false;
    auto image = target->grabToImage(QSize(32, 32));
    if (!image)
        return false;
    QEventLoop loop;
    bool arrived = false, consumed = false, delayed = false;
    QObject::connect(&reply, &MotionReply::due, &loop, [&](QString) { delayed = true; });
    // Queue teardown before delivery but after Qt has rendered the real image.
    QObject::connect(image.data(), &QQuickItemGrabResult::ready, &loop, [&] {
        if (destroy) {
            if (!reply.defer(ticket, 0))
                return loop.exit(2);
            window.reset();
        }
    }, Qt::QueuedConnection);
    QObject::connect(image.data(), &QQuickItemGrabResult::ready, &loop, [&] {
        arrived = !image->image().isNull();
        consumed = reply.accept(ticket);
        if (reply.accept(ticket))
            return loop.exit(3);
        loop.quit();
    }, Qt::QueuedConnection);
    QTimer::singleShot(3000, &loop, [&] { loop.exit(4); });
    if (loop.exec() != 0)
        return false;
    QCoreApplication::processEvents();
    return arrived && consumed == !destroy && target.isNull() == destroy && !delayed;
}

int main(int argc, char **argv) {
    QGuiApplication app(argc, argv);
    app.setQuitOnLastWindowClosed(false);
    if (!snapshot(false) || !snapshot(true))
        return 1;
    QQuickWindow a, b;
    a.show();
    b.show();
    MotionReply reply;
    auto item = std::make_unique<QQuickItem>(a.contentItem());
    const auto old = reply.begin(item.get());
    if (!reply.defer(old, 0))
        return 2;
    const auto current = reply.begin(b.contentItem());
    item.reset();
    if (reply.accept(old) || reply.defer(old, 0) || !reply.accept(current))
        return 3;
    item = std::make_unique<QQuickItem>(a.contentItem());
    const auto moved = reply.begin(item.get());
    item->setParentItem(b.contentItem());
    item->setParentItem(a.contentItem());
    if (moved.isEmpty() || reply.accept(moved))
        return 4;
    const auto hidden = reply.begin(item.get());
    item->setVisible(false);
    item->setVisible(true);
    if (hidden.isEmpty() || reply.accept(hidden))
        return 5;
    int fired = 0;
    QEventLoop loop;
    QObject::connect(&reply, &MotionReply::due, &loop, [&](QString) { ++fired; });
    const auto deleted = reply.begin(item.get());
    if (!reply.defer(deleted, 0))
        return 6;
    item.reset();
    MotionReply control;
    const auto live = control.begin(b.contentItem());
    QObject::connect(&control, &MotionReply::due, &loop, [&](QString ticket) {
        loop.exit(control.accept(ticket) && ticket == live ? 0 : 7);
    });
    QTimer::singleShot(1000, &loop, [&] { loop.exit(8); });
    if (!control.defer(live, 10) || loop.exec() || fired || reply.accept(deleted))
        return 9;
    qInfo() << "PASS real grab live/deleted, stale ticket, detach, hide, timer cancellation";
}
