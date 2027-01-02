// Test process only. No animation driver, frame requests or synthetic timers.
#include "presentation.h"
#include <QEvent>
#include <QGuiApplication>
#include <QOpenGLContext>
#include <QOpenGLFunctions>
#include <QQuickWindow>
#include <QScreen>
#include <QtGui/qpa/qplatformwindow_p.h>
#include <wayland-client.h>

namespace {
wp_presentation *presentation = nullptr;
qint64 now() {
  timespec t{};
  clock_gettime(CLOCK_MONOTONIC, &t);
  return qint64(t.tv_sec) * 1000000000 + t.tv_nsec;
}
void global(void *, wl_registry *r, uint32_t name, const char *iface,
            uint32_t) {
  if (!strcmp(iface, "wp_presentation"))
    presentation = static_cast<wp_presentation *>(
        wl_registry_bind(r, name, &wp_presentation_interface, 1));
}
void presented(void *id, struct wp_presentation_feedback *f, uint32_t hi,
               uint32_t lo, uint32_t ns, uint32_t period, uint32_t, uint32_t,
               uint32_t flags) {
  fprintf(stderr, "UX shown %llu %zu %u %u\n",
          ((quint64(hi) << 32) | lo) * 1000000000 + ns, quintptr(id), period,
          flags);
  wp_presentation_feedback_destroy(f);
}
const wp_presentation_feedback_listener listener{
    [](void *, struct wp_presentation_feedback *, wl_output *) {}, presented,
    [](void *id, struct wp_presentation_feedback *f) {
      fprintf(stderr, "UX discarded %lld %zu\n", now(), quintptr(id));
      wp_presentation_feedback_destroy(f);
    }};
class Observer final : public QObject {
  bool attached = false;
  quintptr frame = 0;
  bool eventFilter(QObject *obj, QEvent *e) override {
    auto *w = qobject_cast<QQuickWindow *>(obj);
    if (!w)
      return false;
    if (e->type() == QEvent::KeyPress ||
        e->type() == QEvent::MouseButtonPress || e->type() == QEvent::Wheel)
      fprintf(stderr, "UX input %lld %d\n", now(), int(e->type()));
    if (attached || e->type() != QEvent::Show || w->transientParent())
      return false;
    attached = true;
    auto *native =
        w->nativeInterface<QNativeInterface::Private::QWaylandWindow>();
    auto *app =
        qGuiApp->nativeInterface<QNativeInterface::QWaylandApplication>();
    if (!app || !native)
      qFatal("Expected Qt Wayland");
    auto *d = app->display();
    auto *reg = wl_display_get_registry(d);
    static const wl_registry_listener globals{
        global, [](void *, wl_registry *, uint32_t) {}};
    wl_registry_add_listener(reg, &globals, nullptr);
    wl_display_roundtrip(d);
    wl_registry_destroy(reg);
    if (presentation) {
      static const wp_presentation_listener clock{
          [](void *, wp_presentation *, uint32_t id) {
            fprintf(stderr, "UX clock %u\n", id);
          }};
      wp_presentation_add_listener(presentation, &clock, nullptr);
    }
    qInfo() << "UX screen" << w->screen()->name() << w->screen()->refreshRate()
            << w->devicePixelRatio() << qVersion();
    connect(
        w, &QQuickWindow::beforeRendering, w,
        [this, native] {
          ++frame;
          if (frame == 1) {
            auto *gl = QOpenGLContext::currentContext();
            if (!gl)
              qFatal("No GL context");
            qInfo() << "UX renderer"
                    << reinterpret_cast<const char *>(
                           gl->functions()->glGetString(GL_RENDERER));
          }
          fprintf(stderr, "UX render %lld %zu\n", now(), frame);
          if (presentation && native->surface()) {
            auto *f = wp_presentation_feedback(presentation, native->surface());
            wp_presentation_feedback_add_listener(
                f, &listener, reinterpret_cast<void *>(frame));
          }
        },
        Qt::DirectConnection);
    connect(
        w, &QQuickWindow::frameSwapped, w,
        [this] { fprintf(stderr, "UX swap %lld %zu\n", now(), frame); },
        Qt::DirectConnection);
    return false;
  }
};
void attach() {
  auto *observer = new Observer;
  observer->setParent(qApp);
  qApp->installEventFilter(observer);
}
} // namespace
Q_COREAPP_STARTUP_FUNCTION(attach)
