if (qgetenv("FOOTER_MODE").startsWith("purpose")) {
  const bool restart = qgetenv("FOOTER_MODE") == "purpose-restart";
  auto *view = item("folderView");
  auto *model = view->property("activeDirectoryModel").value<QObject *>();
  auto *menu = w->findChild<QObject *>("folderPurposeMenu");
  check(model && menu, "purpose controls");
  w->resize(1366, 768);
  frame();
  auto idle = [&] {
    check(QTest::qWaitFor([&] {
      return !model->property("busy").toBool() && !model->property("refreshing").toBool()
             && v->property("count").toInt() == 80;
    }), "listed");
  };
  idle();
  auto profile = [&](int id, int width, int sort, bool apply = true) {
    QQuickItem *entry = nullptr;
    check(QMetaObject::invokeMethod(menu, "itemAt", Q_RETURN_ARG(QQuickItem *, entry),
                                    Q_ARG(int, id)) && entry &&
              entry->objectName() == QString("folderPurpose%1").arg(id), "profile entry");
    if (apply) check(QMetaObject::invokeMethod(entry, "click"), "choose profile");
    frame();
    idle();
    const int thumbnails[] = {0, 64, 32, 0, 48};
    fprintf(stderr, "profile=%d width=%d sort=%d desc=%d thumb=%d height=%d\n",
            view->property("viewPurpose").toInt(), view->property("sizeColumnWidth").toInt(),
            model->property("sortField").toInt(), model->property("sortDescending").toBool(),
            view->property("listThumbnailSize").toInt(), view->property("rowHeight").toInt());
    check(entry->property("checked").toBool() && view->property("viewPurpose").toInt() == id,
          "active profile");
    check(view->property("sizeColumnWidth").toInt() == width, "width");
    check(model->property("sortField").toInt() == sort &&
              model->property("sortDescending").toBool() == (sort == 2), "sort");
    check(view->property("listThumbnailSize").toInt() == thumbnails[id] &&
              view->property("compactProfile").toBool() == (id == 2 || id == 3), "density");
    check(w->grabWindow().save(QString("/work/profile%1-%2.png").arg(id).arg(restart)),
          "capture");
  };
  if (!restart) {
    profile(1, 100, 2);
    profile(2, 124, 2);
    profile(3, 84, 0);
    profile(4, 96, 0);
    auto from = rect(item("sizeResizeHandle")).center().toPoint();
    QTest::mousePress(w, Qt::LeftButton, Qt::NoModifier, from);
    QTest::mouseMove(w, from + QPoint(10, 0));
    frame();
    QTest::mouseMove(w, from + QPoint(20, 0));
    QTest::mouseRelease(w, Qt::LeftButton, Qt::NoModifier, from + QPoint(20, 0));
    frame();
    check(QMetaObject::invokeMethod(model, "sortBy", Q_ARG(int, 1), Q_ARG(bool, false)),
          "manual sort");
    frame();
    idle();
  }
  profile(1, 116, 1, !restart);
  if (restart) {
    profile(3, 116, 1);
    profile(0, 116, 1);
  }
  fprintf(stderr, "PASS footer purpose restart=%d\n", restart);
  qApp->quit();
  return;
}
