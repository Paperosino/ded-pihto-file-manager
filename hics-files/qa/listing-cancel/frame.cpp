// Validate the very objects sampled by observeCancelFrame, synchronously
// before it timestamps readiness. Never search for a replacement on a later tick.
#include <QCoreApplication>
#include <QDynamicPropertyChangeEvent>
#include <QQuickItem>
#include <QQuickWindow>
#include <cstdio>

namespace {
QQuickItem *unique(QQuickItem *view, const char *name) {
    QQuickItem *found = nullptr;
    for (auto *item : view->findChildren<QQuickItem *>(QString::fromLatin1(name))) {
        if (!item->isVisible()) continue;
        if (found) qFatal("duplicate visible listing control %s", name);
        found = item;
    }
    if (!found) qFatal("missing listing control %s", name);
    return found;
}

QRectF shown(QQuickItem *view, QQuickItem *item) {
    const auto rect = item->mapRectToScene(item->boundingRect());
    if (item->window() != view->window() || rect.isEmpty() || !item->isEnabled()
        || !view->isAncestorOf(item) || !view->mapRectToScene(view->boundingRect()).contains(rect)
        || !view->window()->contentItem()->boundingRect().contains(rect))
        qFatal("listing control outside active view: %s", qPrintable(item->objectName()));
    for (auto *parent = item; parent; parent = parent->parentItem()) {
        if (!parent->isVisible() || parent->opacity() <= 0 ||
            (parent->clip() && !parent->mapRectToScene(parent->clipRect()).contains(rect)))
            qFatal("hidden or clipped listing control: %s", qPrintable(item->objectName()));
    }
    return rect;
}

class FrameGuard final : public QObject {
public:
    using QObject::QObject;

    bool eventFilter(QObject *target, QEvent *event) override {
        if (event->type() != QEvent::DynamicPropertyChange ||
            static_cast<QDynamicPropertyChangeEvent *>(event)->propertyName() != "_cancelFrameArmed")
            return false;
        const int scenario = qEnvironmentVariableIntValue("HICS_FM_SMOKE_LISTING_CANCEL");
        const int side = scenario / 10;
        const bool manual = scenario % 10 >= 3;
        auto *view = qobject_cast<QQuickItem *>(target);
        auto *window = view ? view->window() : nullptr;
        if (!window || !window->isExposed() || !view->property("_cancelFrameArmed").toBool()
            || view->objectName() != (side == 2 ? "folderViewSecondary" : "folderView")
            || window->property("splitOpen").toBool() != (side != 0)
            || (side && window->property("secondaryActive").toBool() != (side == 2)))
            qFatal("listing frame armed on wrong pane");
        auto *panel = unique(view, "listingProgress");
        auto *label = unique(view, "listingProgressText");
        auto *button = unique(view, "cancelListingButton");
        auto *owner = view->property("activeDirectoryModel").value<QObject *>();
        if (!owner || owner->objectName() != (side == 2 ? "folderModelSecondary" : "folderModel")
            || panel->property("owner").value<QObject *>() != owner
            || !owner->property("listingFeedbackDue").toBool()
            || owner->property("manualRefreshActive").toBool() != manual
            || owner->property("refreshing").toBool() != manual
            || owner->property("listingActive").toBool() == manual
            || owner->property("busy").toBool() == manual)
            qFatal("listing frame does not belong to active operation");
        const auto expected = manual ? QStringLiteral("Refreshing folder…")
                                     : QStringLiteral("Loading folder · 0");
        if (label->parentItem() != panel || button->parentItem() != panel
            || label->property("text").toString() != expected
            || button->property("text").toString() != QStringLiteral("Cancel folder loading (Esc)")
            || shown(view, label).intersects(shown(view, button)))
            qFatal("wrong listing label, button or progress panel");
        std::fprintf(stderr, "LISTING_ARMED mode=%d pane=%d operation=%s\n",
                     scenario, side, manual ? "refresh" : "listing");
        return false;
    }
};
void setup() {
    auto *app = QCoreApplication::instance();
    app->installEventFilter(new FrameGuard(app));
}
}
Q_COREAPP_STARTUP_FUNCTION(setup)
