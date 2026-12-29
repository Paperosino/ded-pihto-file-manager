// Keyboard table #118. Read actual rendered pixels, not the provider cache key.
#include "../../crates/hics-fm-qt/cpp/smoke_result.h"
#include <QFile>
#include <QGuiApplication>
#include <QQuickItem>
#include <QQuickWindow>
#include <QSignalSpy>
#include <QTest>
#include <QTimer>
#include <cstring>
#include <sys/stat.h>

namespace {
bool samples(QQuickItem *root, const QImage &frame, const QColor &first,
             QSet<QString> &seen) {
  if (!root->isVisible())
    return true;
  if (root->objectName() == "listCachedThumbnail" ||
      root->objectName() == "gridCachedThumbnail") {
    const auto path = root->property("entryId").toUrl().toLocalFile();
    if (path != qEnvironmentVariable("HOME") + "/a.png" &&
        path != qEnvironmentVariable("HOME") + "/b.png")
      return true;
    if (!root->property("ready").toBool() || root->opacity() != 1 ||
        seen.contains(path))
      return false;
    const QColor expected = path.endsWith("/a.png") ? first : QColor(Qt::blue);
    const auto center = root->mapToScene(root->boundingRect().center());
    const auto pixel = (center * frame.devicePixelRatio()).toPoint();
    for (int dy : {-2, 0, 2}) {
      for (int dx : {-2, 0, 2}) {
        const auto point = pixel + QPoint(dx, dy);
        if (!frame.valid(point))
          return false;
        const auto got = frame.pixelColor(point);
        if (got.alpha() != 255 || qAbs(got.red() - expected.red()) > 1 ||
            qAbs(got.green() - expected.green()) > 1 ||
            qAbs(got.blue() - expected.blue()) > 1)
          return false;
      }
    }
    seen.insert(path);
  }
  for (auto *child : root->childItems())
    if (!samples(child, frame, first, seen))
      return false;
  return true;
}

int exercise(QQuickWindow *window, QQuickItem *view) {
  const auto base = qEnvironmentVariable("TMPDIR");
  auto frame = [&](Qt::GlobalColor color, const QString &name) {
    const auto image = window->grabWindow();
    QSet<QString> seen;
    return !image.isNull() && samples(view, image, QColor(color), seen) &&
           seen.size() == 2 && image.save(base + "/" + name + ".png");
  };
  if (!QTest::qWaitFor([&] { return frame(Qt::red, "before"); }, 12000))
    return smokeResult(11);
  QTest::keyClick(window, Qt::Key_Home);
  // Keep the old rename shortcut eligible so a conflict cannot be masked by an
  // empty selection.
  if (!view->property("selectionCount").toInt())
    QTest::keyClick(window, Qt::Key_A, Qt::ControlModifier);
  auto *batch = window->findChild<QObject *>("batchRenameDialog");
  auto clean = [&] {
    return batch && !batch->property("visible").toBool() &&
           !view->property("renamingEntry").toBool() &&
           !view->property("newFolderEditing").toBool() &&
           view->hasActiveFocus() && window->isActive();
  };
  if (!clean() || view->property("selectionCount").toInt() < 1)
    return smokeResult(12);
  QSignalSpy rename(view, SIGNAL(renamingEntryChanged()));
  QSignalSpy opened(batch, SIGNAL(opened()));
  if (!rename.isValid() || !opened.isValid())
    return smokeResult(13);

  QFile source(qEnvironmentVariable("HOME") + "/a.png"),
      replacement(base + "/next.png");
  if (!source.open(QIODevice::ReadWrite) ||
      !replacement.open(QIODevice::ReadOnly))
    return smokeResult(14);
  const auto bytes = replacement.readAll();
  struct stat before{};
  if (fstat(source.handle(), &before) || bytes.size() != before.st_size ||
      bytes.isEmpty())
    return smokeResult(15);
  // A shared mapping avoids a rename or a close-write notification before the
  // key.
  auto *mapping = source.map(0, bytes.size());
  if (!mapping)
    return smokeResult(16);
  std::memcpy(mapping, bytes.constData(), bytes.size());
  const timespec times[] = {{0, UTIME_OMIT}, before.st_mtim};
  if (futimens(source.handle(), times))
    return smokeResult(17);
  auto intact = [&] {
    struct stat now{};
    return !stat(QFile::encodeName(source.fileName()).constData(), &now) &&
           now.st_dev == before.st_dev && now.st_ino == before.st_ino &&
           now.st_size == before.st_size &&
           now.st_mtim.tv_sec == before.st_mtim.tv_sec &&
           now.st_mtim.tv_nsec == before.st_mtim.tv_nsec && source.seek(0) &&
           source.readAll() == bytes;
  };
  if (!intact() || !frame(Qt::red, "stale") || !clean() ||
      view->property("selectionCount").toInt() < 1)
    return smokeResult(18);
  QSignalSpy refresh(view, SIGNAL(refreshVisibleThumbnails()));
  if (!refresh.isValid())
    return smokeResult(19);
  QTest::keyClick(window, Qt::Key_R, Qt::ControlModifier | Qt::AltModifier);
  const bool result = QTest::qWaitFor(
      [&] {
        return !rename.isEmpty() || !opened.isEmpty() ||
               (!refresh.isEmpty() && frame(Qt::green, "after"));
      },
      12000);
  fprintf(stderr, "refresh=%lld rename=%lld batch=%lld bytes=%lld\n",
          static_cast<long long>(refresh.size()),
          static_cast<long long>(rename.size()),
          static_cast<long long>(opened.size()),
          static_cast<long long>(bytes.size()));
  if (!result || refresh.size() != 1 || !rename.isEmpty() ||
      !opened.isEmpty() || !clean() || !intact())
    return smokeResult(20);
  fprintf(stderr,
          "PASS Ctrl+Alt+R pixels=18 same-inode-size-mtime no-rename\n");
  return 0;
}

void setup() {
  if (qgetenv("HICS_REFRESH_PROBE") != "1")
    return;
  qunsetenv("LD_PRELOAD");
  qunsetenv("HICS_REFRESH_PROBE");
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    for (auto *top : QGuiApplication::topLevelWindows()) {
      auto *window = qobject_cast<QQuickWindow *>(top);
      if (!window || !window->isVisible())
        continue;
      auto *view = window->findChild<QQuickItem *>("folderView");
      if (!view || !view->hasActiveFocus())
        continue;
      timer->stop();
      finishSmoke(exercise(window, view));
      return;
    }
  });
  timer->start(100);
}
} // namespace
Q_COREAPP_STARTUP_FUNCTION(setup)
