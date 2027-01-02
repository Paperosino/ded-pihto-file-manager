// REQ-KBD-131 §8.2.5. Observe the actual controls and pixels across restarts.
#include <QAbstractItemModel>
#include <QClipboard>
#include <QContextMenuEvent>
#include <QGuiApplication>
#include <QMimeData>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
#include <cstdio>

static bool chips(QQuickWindow *window, const QString &name, const QString &tone,
                  const QByteArray &stage) {
  auto *flow = window->findChild<QQuickItem *>("propertiesTagFlow");
  if (!flow || !flow->isVisible())
    return false;
  QStringList labels;
  QPoint center;
  for (auto *chip : flow->childItems()) {
    if (!chip->isVisible() || !chip->property("modelData").isValid())
      continue;
    const auto tag = chip->property("modelData").toString();
    const auto color = tag == name ? tone : QString();
    if (chip->property("tone").toString() != color)
      return false;
    for (auto *child : chip->childItems()) {
      if (!child->isVisible() || child->boundingRect().isEmpty())
        continue;
      if (child->property("text").toString() == tag)
        labels.append(tag);
      else if (!color.isEmpty() && child->property("color").value<QColor>() == QColor(color))
        center = child->mapToScene(child->boundingRect().center()).toPoint();
    }
  }
  QStringList expected{"keep"};
  if (!name.isEmpty())
    expected.append(name);
  if (labels != expected)
    return false;
  const auto image = window->grabWindow();
  if (image.isNull() || image.size() != window->size())
    return false;
  if (!tone.isEmpty()) {
    // Software compositing can quantize blue to #0000fe. The QML colour
    // above is exact. Check the entire opaque core, away from the border.
    const QColor expectedPixel(tone);
    const QRect core(center - QPoint(1, 1), QSize(3, 3));
    if (center.isNull() || !image.rect().contains(core))
      return false;
    for (int y = core.top(); y <= core.bottom(); ++y)
      for (int x = core.left(); x <= core.right(); ++x) {
        const auto pixel = image.pixelColor(x, y);
        if (pixel.alpha() != 255 || qAbs(pixel.red() - expectedPixel.red()) > 1 ||
            qAbs(pixel.green() - expectedPixel.green()) > 1 ||
            qAbs(pixel.blue() - expectedPixel.blue()) > 1)
          return false;
      }
  }
  return image.save("/work/" + QString::fromLatin1(stage) + ".png");
}

static void exercise(QQuickWindow *w, QQuickItem *view, QAbstractItemModel *model) {
  const auto stage = qgetenv("STAGE");
  const bool seed = stage == "seed";
  const bool create = seed || stage == "create", conflict = stage == "conflict";
  const bool remove = stage == "remove", reopen = stage == "reopen";
  if (!create && !conflict && !remove && !reopen && stage != "rename")
    qFatal("unknown tag stage");
  auto focus = [&] {
    return w->activeFocusItem() ? w->activeFocusItem()->objectName() : QString();
  };
  auto opened = [&](const char *name) {
    auto *dialog = w->findChild<QObject *>(name);
    return dialog && dialog->property("opened").toBool();
  };
  auto wait = [&](auto condition, const char *why) {
    if (!QTest::qWaitFor(condition, 8000)) {
      w->grabWindow().save("/work/" + QString::fromLatin1(stage) + "-failure.png");
      if (auto *flow = w->findChild<QQuickItem *>("propertiesTagFlow"))
        for (auto *chip : flow->childItems())
          qWarning() << chip->property("modelData") << chip->property("tone") << chip->isVisible();
      qFatal("tag-cycle %s: %s focus=%s", stage.constData(), why, qPrintable(focus()));
    }
  };
  auto key = [&](Qt::Key k, Qt::KeyboardModifiers m = Qt::NoModifier) {
    QTest::keyClick(w, k, m);
  };
  auto seek = [&](const QString &target, Qt::Key direction = Qt::Key_Tab) {
    for (int n = 0; n < 80; ++n) {
      if (focus() == target && w->activeFocusItem()->isEnabled() &&
          w->activeFocusItem()->isVisible())
        return;
      key(direction);
    }
    qFatal("tag-cycle unreachable %s", qPrintable(target));
  };
  auto type = [&](const QByteArray &text) {
    for (char c : text)
      QTest::keyClick(w, c);
    if (!w->activeFocusItem() ||
        w->activeFocusItem()->property("text").toString() != QString::fromLatin1(text))
      qFatal("tag-cycle input mismatch");
  };
  wait([&] { return model->rowCount() == 2 && !model->property("busy").toBool()
                    && !model->property("refreshing").toBool() && view->hasActiveFocus(); }, "files");
  key(Qt::Key_Home);
  wait([&] { return view->property("selectionCount").toInt() == 1
                    && view->property("currentIndex").toInt() == 0; }, "selection");
  // Include the tag chips below the new size and allocation rows in the pixel capture.
  w->resize(1280, 1200);
  key(Qt::Key_Return, Qt::AltModifier);
  wait([&] {
    auto *edit = w->findChild<QQuickItem *>("editMetadata");
    auto *meta = w->findChild<QObject *>("propertiesModel");
    return opened("propertiesDialog") && meta && meta->property("displayName").toString() == "a.txt"
           && edit && edit->isVisible() && edit->isEnabled();
  }, "editable file");
  const bool single = create || reopen;
  if (!seed)
    wait([&] { return chips(w, single ? "" : remove ? "ocean" : "ember",
                          single ? "" : remove ? "blue" : "red", stage); }, "tag labels and pixels");
  if (!reopen) {
    seek("editMetadata");
    key(Qt::Key_Space);
    wait([&] { return opened("annotationEditor") && focus() == "annotationFirst"; }, "editor");
    if (!create) {
      seek(remove ? "annotationAction1" : "annotationAction2", Qt::Key_Backtab);
      key(Qt::Key_Space);
      seek("annotationFirst");
    }
    auto *editor = w->findChild<QObject *>("annotationEditor");
    const auto action = create ? "tag-add" : remove ? "tag-remove" : "tag-move";
    if (!editor || editor->property("action").toString() != action)
      qFatal("tag-cycle wrong editor action");
    type(seed ? "keep" : remove ? "ocean" : "ember");
    if (!create && !remove) {
      key(Qt::Key_Return);
      wait([&] { return focus() == "annotationSecond"; }, "second name");
      type(conflict ? "keep" : "ocean");
    }
    seek("annotationSave");
    key(Qt::Key_Space);
    if (conflict) {
      wait([&] {
        auto *issue = w->findChild<QQuickItem *>("annotationIssue");
        auto *meta = w->findChild<QObject *>("propertiesModel");
        return opened("annotationEditor") && meta && meta->property("annotationStatus").toInt() == 3
               && issue && issue->isVisible() && !issue->property("text").toString().isEmpty();
      }, "destination exists");
      seek("annotationIssue");
      const auto message = w->activeFocusItem()->property("text").toString();
      auto *clipboard = QGuiApplication::clipboard();
      auto copied = [&] {
        auto *data = clipboard->mimeData();
        return data && data->text() == message && !data->hasUrls() && !data->hasHtml();
      };
      clipboard->clear();
      key(Qt::Key_C, Qt::ControlModifier);
      wait(copied, "plain diagnostic by Ctrl+C");
      clipboard->clear();
      const auto point = w->activeFocusItem()->mapToScene(
          w->activeFocusItem()->boundingRect().center()).toPoint();
      QContextMenuEvent menu(QContextMenuEvent::Keyboard, point, w->mapToGlobal(point));
      QCoreApplication::sendEvent(w, &menu);
      wait([&] { return focus() != "annotationIssue"; }, "diagnostic menu");
      key(Qt::Key_Home);
      key(Qt::Key_Return);
      wait(copied, "plain diagnostic by context menu");
      wait([&] { return focus() == "annotationIssue"; }, "diagnostic focus");
      key(Qt::Key_Escape);
    }
    wait([&] { return !opened("annotationEditor") && opened("propertiesDialog")
                      && focus() == "editMetadata"; }, "return from editor");
  }
  key(Qt::Key_Escape);
  wait([&] { return !opened("propertiesDialog") && view->hasActiveFocus(); }, "list focus");
  std::fprintf(stderr, "PASS keyboard tag-cycle %s\n", stage.constData());
  qApp->quit();
}
static void setup() {
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    for (auto *surface : QGuiApplication::allWindows()) {
      auto *w = qobject_cast<QQuickWindow *>(surface);
      if (!w || !w->isVisible())
        continue;
      auto *view = w->findChild<QQuickItem *>("folderView");
      auto *model = w->findChild<QAbstractItemModel *>("folderModel");
      if (view && model && view->hasActiveFocus()) {
        timer->stop();
        exercise(w, view, model);
        return;
      }
    }
  });
  timer->start(100);
}
Q_COREAPP_STARTUP_FUNCTION(setup)
