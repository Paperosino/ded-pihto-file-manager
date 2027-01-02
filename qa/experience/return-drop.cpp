// Feed Qt drag events to the packaged receiver without moving the host pointer.
#include <QDragEnterEvent>
#include <QGuiApplication>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QMimeData>
#include <QQmlEngine>
#include <QQmlExpression>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
#include <fcntl.h>
#include <sys/stat.h>

static void probe(QQuickWindow *w, QQmlEngine *) {
  auto *model = w->findChild<QObject *>("folderModel");
  auto *area = w->findChild<QQuickItem *>("fileDropTarget");
  auto check = [](bool ok, const char *label) {
    if (!ok) {
      fprintf(stderr, "FAIL internal return %s\n", label);
      std::exit(1);
    }
  };
  check(model && area, "objects");
  check(QTest::qWaitFor([&] {
          return model->property("count").toInt() == 2 &&
                 !model->property("busy").toBool() &&
                 !model->property("refreshing").toBool() &&
                 !w->property("otherModalOpen").toBool() && area->isEnabled();
        }),
        "listing");
  auto eval = [&](const QString &code) {
    QQmlExpression expr(qmlContext(area), area, code);
    auto result = expr.evaluate();
    if (expr.hasError()) {
      fprintf(stderr, "%s\n", qPrintable(expr.error().toString()));
      std::exit(1);
    }
    return result;
  };
  const int serial = w->property("dropSerial").toInt();
  for (int scenario : {0, 1, 2}) {
    if (scenario == 1) {
      eval("host.draggingUris = null");
      QTest::keyClick(w, Qt::Key_E, Qt::ControlModifier | Qt::AltModifier);
      check(
          QTest::qWaitFor([&] {
            auto *other = w->findChild<QQuickItem *>("folderViewSecondary");
            if (!other || !other->hasActiveFocus())
              return false;
            area = other->findChild<QQuickItem *>("fileDropTarget");
            return area && area->isEnabled() &&
                   eval(
                       "folder.count===2 && !folder.busy && !folder.refreshing")
                       .toBool();
          }),
          "second pane");
    }
    for (const auto &rows :
         {QString("[0]"), QString("[1]"), QString("[0,1]")}) {
      QString snapshot;
      check(QMetaObject::invokeMethod(model, "sourcesSnapshotForRows",
                                      Q_RETURN_ARG(QString, snapshot),
                                      Q_ARG(QString, rows)) &&
                !snapshot.isEmpty(),
            "capture");
      if (scenario == 2) {
        QJsonArray mapped;
        for (const auto &value :
             QJsonDocument::fromJson(snapshot.toUtf8()).array()) {
          auto record = value.toObject();
          auto id = record["identity"].toObject();
          const auto uri =
              record["uri"].toString().replace("/work/home/", "/work/alias/");
          struct statx info{};
          check(statx(AT_FDCWD, QUrl(uri).toLocalFile().toUtf8(),
                      AT_SYMLINK_NOFOLLOW, STATX_INO | STATX_MNT_ID_UNIQUE,
                      &info) == 0 &&
                    info.stx_ino == id["inode"].toString().toULongLong() &&
                    info.stx_mnt_id != id["mount"].toString().toULongLong(),
                "distinct bind alias");
          id["mount"] = QString::number(info.stx_mnt_id);
          record["identity"] = id;
          record["uri"] = uri;
          mapped.append(record);
        }
        snapshot = QString::fromUtf8(
            QJsonDocument(mapped).toJson(QJsonDocument::Compact));
      }
      w->setProperty("dragWriteOwner", QVariant::fromValue(model));
      w->setProperty("dragWriteLocation", model->property("location"));
      w->setProperty("dragSnapshot", snapshot);
      eval("host.draggingUris = new Set(JSON.parse(host.dragSnapshot).map(x => "
           "x.uri))");
      QMimeData mime;
      QList<QUrl> urls;
      for (auto entry :
           QJsonDocument::fromJson(snapshot.toUtf8()).toVariant().toList())
        urls.append(QUrl(entry.toMap().value("uri").toString()));
      mime.setUrls(urls);
      check(!urls.isEmpty(), "offer");
      for (bool fast : {true, false}) {
        for (int row : {-1, rows == "[1]" ? 1 : 0}) {
          if (scenario == 2 && row >= 0)
            continue;
          QPoint pos(area->width() / 2, area->height() - 20);
          if (row >= 0) {
            pos =
                eval(QString("viewport.itemAtIndex(%1).mapToItem(null, 40, 12)")
                         .arg(row))
                    .toPoint();
          }
          if (row < 0)
            pos = area->mapToScene(pos).toPoint();
          QDragEnterEvent enter(pos, Qt::CopyAction, &mime, Qt::LeftButton,
                                Qt::NoModifier);
          QCoreApplication::sendEvent(w, &enter);
          QDragMoveEvent move(pos, Qt::CopyAction, &mime, Qt::LeftButton,
                              Qt::NoModifier);
          QCoreApplication::sendEvent(w, &move);
          if (!fast) {
            check(QTest::qWaitFor(
                      [&] { return !area->property("pending").toBool(); }),
                  "inspection");
            fprintf(
                stderr, "row=%d at=%d,%d state=%s\n", row, pos.x(), pos.y(),
                qPrintable(
                    eval("JSON.stringify([host.otherModalOpen,folder.busy,"
                         "folder.refreshing,rowIndex,ordinaryDrag,returning,"
                         "reason,destination,host.dragCopyOnly])")
                        .toString()));
            check(area->property("returning").toBool() &&
                      area->property("rowIndex").toInt() == row,
                  "hit");
          } else {
            check(area->property("pending").toBool() &&
                      area->property("rowIndex").toInt() == row,
                  "release precedes callback");
          }
          QDropEvent drop(pos, Qt::CopyAction, &mime, Qt::LeftButton,
                          Qt::NoModifier);
          QCoreApplication::sendEvent(w, &drop);
          if (fast) {
            check(area->property("releasedUri").toString().size() > 0,
                  "retain inspection");
            check(QTest::qWaitFor([&] {
                    return area->property("releasedUri").toString().isEmpty();
                  }),
                  "finish released inspection");
          }
          check(!drop.isAccepted() &&
                    w->property("dropSerial").toInt() == serial &&
                    area->property("lastReason").toString().isEmpty() &&
                    area->property("destination").toString().isEmpty() &&
                    !area->property("returning").toBool(),
                "no job or feedback");
        }
      }
    }
  }
  // Navigate the second pane away, then hover over a namesake, a folder
  // and the background using a real source snapshot from the first pane.
  eval("host.draggingUris = null");
  check(eval("folder.openDirectory('/work/other')").toBool(),
        "open foreign pane");
  check(QTest::qWaitFor([&] {
          return eval("folder.count===9 && !folder.busy && !folder.refreshing "
                      "&& !!viewport.itemAtIndex(1)")
              .toBool();
        }),
        "foreign pane listing");
  QString frozen;
  check(QMetaObject::invokeMethod(model, "sourcesSnapshotForRows",
                                  Q_RETURN_ARG(QString, frozen),
                                  Q_ARG(QString, QString("[1]"))) &&
            frozen.contains("file:///work/home/file"),
        "original pane still supplies file");
  w->setProperty("dragSnapshot", frozen);
  eval("host.draggingUris = new Set(['file:///work/home/file'])");
  QMimeData mime;
  mime.setUrls({QUrl("file:///work/home/file")});
  auto rowPoint = [&](int n) {
    return eval(
               QString("viewport.itemAtIndex(%1).mapToItem(null,40,12)").arg(n))
        .toPoint();
  };
  QDragEnterEvent enter(rowPoint(1), Qt::CopyAction, &mime, Qt::LeftButton,
                        Qt::NoModifier);
  QCoreApplication::sendEvent(w, &enter);
  for (int row : {1, 0, -1}) {
    const auto pt =
        row < 0 ? area->mapToScene(QPointF(64, area->height() - 10)).toPoint()
                : rowPoint(row);
    QDragMoveEvent move(pt, Qt::CopyAction, &mime, Qt::LeftButton,
                        Qt::NoModifier);
    QCoreApplication::sendEvent(w, &move);
    check(QTest::qWaitFor([&] { return !area->property("pending").toBool(); }),
          "foreign inspection");
    if (row == 1) {
      check(eval("folder.rowUri(1)==='file:///work/other/file' && !!reason && "
                 "!destination && !returning")
                .toBool(),
            "foreign file unavailable before release");
    } else {
      const auto expected =
          row < 0 ? "file:///work/other" : "file:///work/other/nested";
      check(area->property("destination").toString() == expected &&
                eval("!reason && !returning && mode==='move' && !!capture && "
                     "!!observed")
                    .toBool(),
            "folder and background preview move");
    }
  }
  QDragLeaveEvent leave;
  QCoreApplication::sendEvent(w, &leave);
  check(eval("!destination && !reason && !lastReason && !containsDrag")
                .toBool() &&
            w->property("dropSerial").toInt() == serial,
        "leave without mutation");
  fprintf(stderr, "PASS peer namesake, nested folder, background, leave\n");
  fprintf(stderr,
          "PASS internal return split alias single file, folder, group on "
          "background and own row\n");
  qApp->quit();
}
static void setup() {
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    for (auto *window : QGuiApplication::allWindows()) {
      auto *w = qobject_cast<QQuickWindow *>(window);
      if (!w || !w->isVisible())
        continue;
      auto *view = w->findChild<QQuickItem *>("folderView");
      if (view && view->hasActiveFocus() && qmlEngine(view)) {
        timer->stop();
        probe(w, qmlEngine(view));
        return;
      }
    }
  });
  timer->start(100);
}
Q_COREAPP_STARTUP_FUNCTION(setup)
