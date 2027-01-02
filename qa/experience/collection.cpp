#include <QGuiApplication>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QQuickItem>
#include <QQuickWindow>
#include <QRegularExpression>
#include <QSignalSpy>
#include <QTest>
#include <QTimer>

static QQuickItem *find(QQuickItem *root, const QString &name) {
  if (!root || !root->isVisible())
    return nullptr;
  if (root->objectName() == name)
    return root;
  for (auto *child : root->childItems())
    if (auto *item = find(child, name))
      return item;
  return nullptr;
}

#include <QClipboard>
#include <QDragEnterEvent>
#include <QDropEvent>
#include <QFile>
#include <QMimeData>
static void exercise(QQuickWindow *w) {
  const auto d = qEnvironmentVariable("D");
  const auto a = d + "/a/report.txt";
  const auto b = d + "/b/report.txt";
  const auto c = d + "/a/single.txt";
  auto get = [&](QString name) { return find(w->contentItem(), name); };
  auto wait = [&](auto fn, QString name) {
    if (!QTest::qWaitFor(fn, 7000)) {
      w->grabWindow().save(d + "/failure.png");
      fprintf(stderr, "FAIL collection %s\n", qPrintable(name));
      std::exit(1);
    }
  };
  auto point = [&](QString name) {
    wait(
        [&] {
          return get(name) && get(name)->isEnabled() && get(name)->width() > 0;
        },
        name);
    QSignalSpy frame(w, &QQuickWindow::frameSwapped);
    w->update();
    wait([&] { return !frame.isEmpty(); }, "frame");
    auto *item = get(name);
    if (!item)
      std::exit(1);
    return item->mapToScene(item->boundingRect().center()).toPoint();
  };
  auto hit = [&](QString name) {
    QTest::mouseClick(w, Qt::LeftButton, Qt::NoModifier, point(name));
  };
  auto drop = [&](QString path, int n) {
    const auto pos = point("collectionButton");
    QMimeData mime;
    mime.setUrls({QUrl::fromLocalFile(path)});
    QDragEnterEvent enter(QPointF(pos), Qt::CopyAction, &mime, Qt::LeftButton,
                          Qt::NoModifier);
    QCoreApplication::sendEvent(w, &enter);
    QDragMoveEvent move(QPointF(pos), Qt::CopyAction, &mime, Qt::LeftButton,
                        Qt::NoModifier);
    QCoreApplication::sendEvent(w, &move);
    QDropEvent event(pos, Qt::CopyAction, &mime, Qt::LeftButton,
                     Qt::NoModifier);
    QCoreApplication::sendEvent(w, &event);
    if (!event.isAccepted() || event.dropAction() != Qt::CopyAction)
      qFatal("drop rejected");
    wait(
        [&] {
          return get("collectionButton")
              ->property("text")
              .toString()
              .contains(QString("(%1)").arg(n));
        },
        "count");
  };
  auto label = [&](int i) {
    auto *item = get("collectionPath" + QString::number(i));
    return item ? item->property("text").toString().remove(QRegularExpression(
                      QStringLiteral("[\\x{2066}-\\x{2069}]")))
                : QString();
  };
  wait([&] { return get("folderView") && get("folderView")->hasActiveFocus(); },
       "ready");
  // Expose the collection and split commands outside overflow.
  w->resize(2560, 900);
  if (qEnvironmentVariableIsSet("SEND_TEST")) {
    hit("splitPanelButton");
    wait([&] { return w->property("secondaryActive").toBool(); },
         "second pane");
    QTest::keyClick(w, Qt::Key_L, Qt::ControlModifier);
    wait(
        [&] {
          return get("addressField") && get("addressField")->hasActiveFocus();
        },
        "address");
    get("addressField")->setProperty("text", d + "/a");
    QTest::keyClick(w, Qt::Key_Return);
    wait(
        [&] {
          auto *model = w->property("activeFolder").value<QObject *>();
          return model && model->property("location") == d + "/a" &&
                 !model->property("busy").toBool();
        },
        "source pane");
    drop(c, 1);
    hit("collectionButton");
    hit("collectionSend");
    wait(
        [&] {
          return get("copyDestinationPath") && get("copyDestinationPath")
                                                   ->property("text")
                                                   .toString()
                                                   .endsWith("/home");
        },
        "destination pane");
    hit("copyStart");
    wait([&] { return QFile::exists(d + "/home/single.txt"); }, "sent");
    fprintf(stderr, "PASS send collection to other pane\n");
    qApp->quit();
    return;
  }
  drop(a, 1);
  drop(b, 2);
  hit("collectionButton");
  wait(
      [&] {
        return label(0).contains("/a/report.txt") &&
               label(1).contains("/b/report.txt");
      },
      "distinct labels");
  hit("collectionClipboard");
  wait(
      [&] {
        auto *data = QGuiApplication::clipboard()->mimeData();
        return data && data->urls() == QList<QUrl>{QUrl::fromLocalFile(a),
                                                   QUrl::fromLocalFile(b)};
      },
      "clipboard");
  hit("collectionButton");
  hit("collectionArchive");
  hit("tarConfirm");
  wait([&] { return QFile::exists(d + "/home/Collection.tar"); }, "archive");
  hit("collectionButton");
  hit("collectionRemove0");
  wait(
      [&] {
        return label(0).contains("/b/report.txt") && label(1).isEmpty() &&
               QFile::exists(a);
      },
      "remove reference");
  hit("collectionClose");
  if (!QFile::rename(b, b + ".old"))
    qFatal("rename");
  hit("collectionButton");
  wait(
      [&] {
        return label(0).contains("Недоступно") && get("collectionCopy") &&
               !get("collectionCopy")->isEnabled();
      },
      "missing");
  auto *records = get("collectionList");
  if (!records || !get("collectionReveal0") || get("collectionReveal0")->isEnabled())
    qFatal("missing item must not be actionable");
  records->forceActiveFocus();
  QTest::keyClick(w, Qt::Key_Return);
  if (!get("collectionClose") || !label(0).contains("Недоступно"))
    qFatal("Enter on missing reference");
  hit("collectionClose");
  QFile other(b);
  if (!other.open(QFile::WriteOnly) || other.write("replacement") != 11)
    qFatal("replace");
  other.close();
  hit("collectionButton");
  wait(
      [&] {
        return label(0).contains("Недоступно") && get("collectionArchive") &&
               !get("collectionArchive")->isEnabled() &&
               !get("collectionCopy")->isEnabled();
      },
      "replacement blocked");
  if (!w->grabWindow().save(d + "/missing.png"))
    std::exit(1);
  hit("collectionRemove0");
  hit("collectionClose");
  drop(a, 1);
  drop(c, 2);
  hit("collectionButton");
  wait(
      [&] {
        return get("collectionCopy") && get("collectionCopy")->isEnabled();
      },
      "copy ready");
  if (!w->grabWindow().save(d + "/ready.png"))
    std::exit(1);
  hit("collectionCopy");
  hit("copyStart");
  wait(
      [&] {
        return QFile::exists(d + "/home/report.txt") &&
               QFile::exists(d + "/home/single.txt");
      },
      "copy");
  fprintf(
      stderr,
      "PASS collection drop references clipboard archive replacement copy\n");
  qApp->quit();
}
static void start() {
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    for (auto *window : QGuiApplication::allWindows()) {
      auto *w = qobject_cast<QQuickWindow *>(window);
      if (!w || !w->isVisible() || !w->findChild<QObject *>("folderModel"))
        continue;
      timer->stop();
      exercise(w);
      return;
    }
  });
  timer->start(100);
}
Q_COREAPP_STARTUP_FUNCTION(start)
