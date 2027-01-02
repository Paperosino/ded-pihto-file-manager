// Each distinct texture requires a new material binding. Repeated draws
// of one opaque texture, by contrast, should merge into one indexed draw.
#include <QGuiApplication>
#include <QQuickItem>
#include <QQuickWindow>
#include <QSGSimpleTextureNode>
#include <QTimer>
#include <dlfcn.h>

class Fixture final : public QQuickItem {
public:
  Fixture(QQuickWindow &window, int count)
      : QQuickItem(window.contentItem()), pages(count) {
    setSize(window.size());
    setFlag(ItemHasContents);
  }

  QSGNode *updatePaintNode(QSGNode *old, UpdatePaintNodeData *) override {
    if (old)
      return old;
    auto *root = new QSGNode;
    for (int i = 0; i < pages; ++i) {
      QImage pixel(8, 8, QImage::Format_RGB32);
      pixel.fill(QColor::fromHsv(i * 42, 215, 210));
      auto *texture = window()->createTextureFromImage(pixel);
      if (!texture || texture->isAtlasTexture())
        qFatal("Fixture requires a separate texture per group");
      const int rows = pages == 1 ? 8 : 1;
      for (int j = 0; j < rows; ++j) {
        auto *node = new QSGSimpleTextureNode;
        node->setTexture(texture);
        node->setOwnsTexture(j == rows - 1);
        node->setRect(i * 24, j * 16, 20, 14);
        // A line strip cannot be merged by QSG. The fifth call must
        // arrive through draw(), so omitting it would falsely pass <=4.
        if (i == 4)
          node->geometry()->setDrawingMode(QSGGeometry::DrawLineStrip);
        root->appendChildNode(node);
      }
    }
    return root;
  }

private:
  int pages;
};

int main(int argc, char **argv) {
  QGuiApplication app(argc, argv);
  const int pages = app.arguments().value(1).toInt();
  auto start = reinterpret_cast<void (*)(QQuickWindow *)>(
      dlsym(RTLD_DEFAULT, "atlasStart"));
  auto finish = reinterpret_cast<int (*)()>(dlsym(RTLD_DEFAULT, "atlasFinish"));
  if (!start || !finish || (pages != 1 && pages != 4 && pages != 5))
    return 2;
  QQuickWindow window;
  window.resize(160, 144);
  Fixture item(window, pages);
  start(&window);
  int swaps = 0;
  QObject::connect(
      &window, &QQuickWindow::frameSwapped, &app,
      [&] {
        if (++swaps < 4) {
          window.update();
          return;
        }
        const int peak = finish();
        const auto api = window.rendererInterface()->graphicsApi();
        if (api == QSGRendererInterface::Software ||
            api == QSGRendererInterface::Null) {
          app.exit(peak < 0 ? 77 : 3);
          return;
        }
        qInfo("CONTROL groups=%d peak=%d api=%d", pages, peak, int(api));
        app.exit(peak == pages ? 0 : 4);
      },
      Qt::QueuedConnection);
  QTimer::singleShot(10000, &app, [&] { app.exit(5); });
  window.show();
  return app.exec();
}
