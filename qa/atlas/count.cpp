// Linux Qt 6.12 QA only. Interpose calls recorded by Qt Quick, not log lines
// or graphics driver submissions. One measurement interval per process.
#include <QQuickWindow>
#include <atomic>
#include <cstdio>
#include <cstdlib>
#include <dlfcn.h>
#include <rhi/qrhi.h>

namespace {
struct Frame {
  bool recording = false;
  int plain = 0;
  int indexed = 0;
};
thread_local Frame frame;
std::atomic<bool> started{false}, armed{false}, broken{false};
std::atomic<int> maximum{0}, frames{0};

template <typename F> F original(const char *name) {
  auto ptr = reinterpret_cast<F>(dlsym(RTLD_NEXT, name));
  if (!ptr) {
    std::fprintf(stderr, "atlas: missing QRhi symbol %s\n", name);
    std::_Exit(91);
  }
  return ptr;
}
} // namespace

void QRhiCommandBuffer::draw(quint32 n, quint32 instances, quint32 first,
                             quint32 base) {
  using Call =
      void (*)(QRhiCommandBuffer *, quint32, quint32, quint32, quint32);
  static const auto invoke = original<Call>("_ZN17QRhiCommandBuffer4drawEjjjj");
  if (frame.recording)
    ++frame.plain;
  invoke(this, n, instances, first, base);
}

void QRhiCommandBuffer::drawIndexed(quint32 n, quint32 instances, quint32 first,
                                    qint32 offset, quint32 base) {
  using Call =
      void (*)(QRhiCommandBuffer *, quint32, quint32, quint32, qint32, quint32);
  static const auto invoke =
      original<Call>("_ZN17QRhiCommandBuffer11drawIndexedEjjjij");
  if (frame.recording)
    ++frame.indexed;
  invoke(this, n, instances, first, offset, base);
}

extern "C" void atlasStart(QQuickWindow *window) {
  if (!window || started.exchange(true)) {
    broken = true;
    return;
  }
  QObject::connect(
      window, &QQuickWindow::beforeRenderPassRecording, window,
      [window] {
        if (!armed)
          return;
        const auto api = window->rendererInterface()->graphicsApi();
        if (frame.recording || (api != QSGRendererInterface::OpenGL &&
                                api != QSGRendererInterface::Vulkan)) {
          broken = true;
          return;
        }
        frame = {true, 0, 0};
      },
      Qt::DirectConnection);
  QObject::connect(
      window, &QQuickWindow::afterRenderPassRecording, window,
      [] {
        if (!armed || !frame.recording)
          return;
        frame.recording = false;
        const int total = frame.plain + frame.indexed;
        if (!total)
          broken = true;
        if (total > maximum)
          maximum = total;
        std::fprintf(stderr, "ATLAS frame=%d draw=%d indexed=%d total=%d\n",
                     ++frames, frame.plain, frame.indexed, total);
      },
      Qt::DirectConnection);
  armed = true;
}

// Call from the GUI thread after the last requested frame has been swapped.
extern "C" int atlasFinish() {
  if (!armed.exchange(false) || broken || !frames || maximum <= 0) {
    std::fprintf(stderr, "ATLAS refused: no valid OpenGL/Vulkan pass "
                         "(software/null are not evidence)\n");
    return -1;
  }
  return maximum;
}
