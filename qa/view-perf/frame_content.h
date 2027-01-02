#pragma once
#include <QJsonObject>
#include <QScreen>
#include <QOpenGLContext>
#include <QOpenGLFunctions>
#include <QQuickItem>
#include <QQuickWindow>

// Called during sync, while the GUI thread is blocked.
namespace view_probe {
inline bool visibleRow(QQuickItem *view) {
    if (!view || !view->isVisible()) return false;
    const int expected = view->property("count").toInt();
    auto *content = view->property("contentItem").value<QQuickItem*>();
    if (!content) return false;
    for (auto *child : content->childItems()) {
        bool ok = false;
        const int index = child->property("index").toInt(&ok);
        if (ok && index >= 0 && index < expected && child->isVisible() && child->opacity() > 0
            && child->width() > 0 && child->height() > 0
            && child->mapRectToItem(view, child->boundingRect()).intersects(view->boundingRect()))
            return true;
    }
    return false;
}

inline bool content(QQuickWindow *window, QObject *folder, QQuickItem *view, int rows) {
    if (!folder || !window->isActive() || folder->property("busy").toBool()
        || folder->property("refreshing").toBool() || !folder->property("error").toString().isEmpty()
        || !folder->property("totalCount").isValid() || folder->property("totalCount").toInt() != rows)
        return false;
    if (!view || !view->isVisible() || view->property("count").toInt() != rows) return false;
    if (rows) return visibleRow(view);
    for (auto *empty : window->findChildren<QQuickItem*>("emptyState"))
        if (empty->property("owner").value<QObject*>() == folder && empty->isVisible()
            && empty->opacity() > 0 && !empty->boundingRect().isEmpty()) return true;
    return false;
}

// Record the actual output of the tested window, not the primary screen.
inline QJsonObject output(QQuickWindow *window) {
    auto *screen = window->screen();
    if (!screen) return {};
    return {{"width", screen->size().width()}, {"height", screen->size().height()},
            {"window_dpr", window->devicePixelRatio()},
            {"scale", screen->devicePixelRatio()}, {"hz", screen->refreshRate()},
            {"qt", QString::fromLatin1(qVersion())}};
}

inline QString renderer() {
    if (auto *context = QOpenGLContext::currentContext()) {
        auto *name = context->functions()->glGetString(GL_RENDERER);
        if (name) return QString::fromLatin1(reinterpret_cast<const char*>(name));
    }
    return {};
}
}
