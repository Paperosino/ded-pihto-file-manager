// HM-DPF-004. Start both changes within the synchronous part of a real sort.
#include <QAbstractItemModel>
#include <QGuiApplication>
#include <QQmlEngine>
#include <QQmlExpression>
#include <QQuickItem>
#include <QQuickWindow>
#include <QSignalSpy>
#include <QTest>
#include <QTimer>

static void run(QQuickWindow *w, QAbstractItemModel *) {
  auto *v = w->findChild<QQuickItem *>("folderView");
  if (!v)
    qFatal("no view");
  auto eval = [&](QString code) {
    QQmlExpression e(QQmlEngine::contextForObject(v), v, code);
    auto result = e.evaluate();
    if (e.hasError())
      qFatal("%s", qPrintable(e.error().toString()));
    return result;
  };
  auto uri = [&] {
    return eval("readyTreeItem ? readyTreeItem.currentUri : readyColumnsItem ? "
                "readyColumnsItem.currentUri : "
                "activeDirectoryModel.rowUri(currentIndex)")
        .toString();
  };
  auto ready = [&] {
    return v->hasActiveFocus() &&
           eval("outgoingViewTexture < 0 && !switching && "
                "!activeDirectoryModel.busy && "
                "!activeDirectoryModel.refreshing && "
                "!activeDirectoryModel.sorting && activeDirectoryModel.count "
                "=== 4")
               .toBool();
  };
  auto wait = [&](auto condition, QString label) {
    if (!QTest::qWaitFor(condition, 4000)) {
      qCritical() << label << uri() << w->activeFocusItem()
                  << eval(
                         "[mode, "
                         "currentIndex,zoomLevel,activeDirectoryModel."
                         "sortDescending,activeDirectoryModel.selectionLeadUri,"
                         "representationCursorUri].join('|')");
      w->grabWindow().save("/work/error.png");
      std::exit(1);
    }
  };
  wait(ready, "initial");
  QTest::keyClick(w, Qt::Key_Home);
  QTest::keyClick(w, Qt::Key_Down);
  const QString target = "file:///work/home/b.txt";
  auto anchored = [&] { return ready() && uri() == target; };
  wait(anchored, "home");
  auto keys = [&] {
    QMap<QString, QString> result;
    for (int i = 0; i < 4; i++) {
      const QString name =
          eval(QString("activeDirectoryModel.rowUri(%1)").arg(i)).toString();
      const QString id =
          eval(QString("activeDirectoryModel.rowIdentity(%1)").arg(i))
              .toString();
      if (name.isEmpty() || id.isEmpty() || result.contains(name) ||
          result.values().contains(id))
        qFatal("non-unique key");
      result.insert(name, id);
    }
    return result;
  };
  const auto original = keys();
  const auto watch = QObject::connect(w, &QQuickWindow::afterAnimating, v, [&] {
    const auto focused = uri();
    if (v->hasActiveFocus() && !focused.isEmpty() && focused != target) {
      qCritical() << v->property("mode") << focused;
      qFatal("focus moved during frame");
    }
  });
  for (QString mode : {"icons", "tree", "gallery", "columns", "list"}) {
    for (int change : {1, 0}) {
      const auto first = eval("activeDirectoryModel.rowUri(0)").toString();
      const auto level = v->property("zoomLevel").toInt();
      auto command = QString("activeDirectoryModel.sortBy(0,!"
                             "activeDirectoryModel.sortDescending); "
                             "if(activeDirectoryModel.sorting){setZoom(%1);"
                             "setMode('%2');true}else{false}")
                         .arg(level + (change ? 1 : -1))
                         .arg(mode);
      if (!eval(command).toBool())
        qFatal("no pending sort");
      wait(
          [&] {
            return anchored() && v->property("mode").toString() == mode &&
                   v->property("zoomLevel").toInt() != level;
          },
          mode);
      for (int frame = 0; frame < 3; ++frame) {
        QSignalSpy spy(w, &QQuickWindow::frameSwapped);
        w->update();
        if (!spy.wait(2000))
          qFatal("no frame");
      }
      wait(anchored, "settled " + mode);
      if (!change && eval("activeDirectoryModel.rowUri(0)").toString() == first)
        qFatal("unchanged order");
      if (keys() != original) {
        qCritical() << mode << original << keys();
        qFatal("keys changed");
      }
      if (!w->grabWindow().save("/work/" + mode + QString::number(change) +
                                ".png"))
        qFatal("frame");
      qInfo() << mode << change << uri()
              << eval("activeDirectoryModel.rowUri(0)")
              << eval("activeDirectoryModel.sortDescending");
    }
  }
  QObject::disconnect(watch);
  fprintf(stderr, "PASS views motion five projections sorting zoom focus\n");
  qApp->quit();
}
static void start() {
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    for (auto *window : QGuiApplication::allWindows()) {
      auto *w = qobject_cast<QQuickWindow *>(window);
      if (!w || !w->isVisible())
        continue;
      auto *m = w->findChild<QAbstractItemModel *>("folderModel");
      if (!m || m->property("busy").toBool() || !m->rowCount())
        continue;
      timer->stop();
      run(w, m);
      return;
    }
  });
  timer->start(100);
}
Q_COREAPP_STARTUP_FUNCTION(start)
