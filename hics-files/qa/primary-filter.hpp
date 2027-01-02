#pragma once
#include <QQuickItem>
#include <QQuickWindow>

// File pickers have their own FilterBar instances, including hidden ones.
inline auto primaryFilterControls(QQuickWindow *window) {
  auto *bar = window->findChild<QQuickItem *>("filterBar");
  if (!bar)
    qFatal("Missing primary filter bar");
  return [bar](const char *id) {
    auto *control = bar->findChild<QQuickItem *>(id);
    if (!control)
      qFatal("Missing primary filter control %s", id);
    return control;
  };
}
