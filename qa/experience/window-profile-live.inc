  if (qgetenv("FOOTER_MODE") == "window-profiles-live") {
    auto *pane = item("folderView");
    auto *model = pane->property("activeDirectoryModel").value<QObject *>();
    auto host = qmlEngine(v)->newQObject(w);
    auto action = [&](const char *id) {
      QVariant result;
      check(QMetaObject::invokeMethod(registry, "dispatch", Q_RETURN_ARG(QVariant, result),
                                      Q_ARG(QVariant, QString(id))) && result.toBool(), id);
      frame();
    };
    auto open = [&] {
      action("windowProfiles");
      wait([&] { return ready() && panel->property("opened").toBool(); }, "profile dialog");
    };
    auto close = [&] {
      QTest::keyClick(w, Qt::Key_Escape);
      wait([&] { return !panel->property("visible").toBool(); }, "profile closed");
    };
    auto idle = [&] {
      wait([&] { return v->property("count").toInt() == 80 && !model->property("busy").toBool()
                        && !model->property("refreshing").toBool(); }, "folder listing");
    };
    idle();
    action("newTab");
    idle();
    const auto tabs = host.property("tabLocations").toVariant();
    check(host.property("tabLocations").property("length").toInt() == 2, "second tab");
    const auto tab = w->property("activeTab").toInt();
    auto *menu = w->findChild<QObject *>("folderPurposeMenu");
    QQuickItem *photos = nullptr;
    check(menu && QMetaObject::invokeMethod(menu, "itemAt", Q_RETURN_ARG(QQuickItem *, photos),
                                            Q_ARG(int, 1)) && photos &&
          QMetaObject::invokeMethod(photos, "click"), "photo folder");
    wait([&] { return pane->property("viewPurpose").toInt() == 1; }, "folder profile active");
    action("split");
    wait([&] { return w->property("splitOpen").toBool() && w->findChild<QQuickItem *>("folderViewSecondary"); },
         "split created");
    action("terminalPanel");
    auto *terminalPanel = item("terminalPanel");
    wait([&] { return terminalPanel->isVisible() && w->activeFocusItem() &&
                       terminalPanel->isAncestorOf(w->activeFocusItem()); }, "terminal focus");
    QPointer<QQuickItem> term = w->activeFocusItem();
    auto shell = [&](const QByteArray &name) {
      term->forceActiveFocus();
      for (char c : QByteArray("echo $$ > /work/") + name)
        QTest::keyClick(w, c);
      QTest::keyClick(w, Qt::Key_Return);
      QFile receipt("/work/" + name);
      wait([&] { return receipt.size() > 0; }, "shell receipt");
      check(receipt.open(QIODevice::ReadOnly), "shell pid");
      return receipt.readAll().trimmed().toInt();
    };
    const int pid = shell("before");
    check(pid > 1, "shell alive");
    pane->forceActiveFocus();
    idle();
    QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
    wait([&] { return pane->property("selectionCount").toInt() == 80; }, "selected all");
    check(QMetaObject::invokeMethod(v, "positionViewAtIndex", Q_ARG(int, 40), Q_ARG(int, 0)), "scroll");
    frame();
    auto first = [&] {
      auto *content = v->property("contentItem").value<QQuickItem *>();
      for (auto *row : content->childItems())
        if (row->property("name").isValid() &&
            rect(row).contains(QPointF(rect(v).center().x(), rect(v).top() + 3)))
          return row->property("index").toInt();
      return -1;
    };
    check(first() == 40, "initial anchor");
    auto *search = item("placesSearch");
    check(search->setProperty("text", "work"), "sidebar query");
    const auto active = w->property("secondaryActive");
    open();
    press("windowPreset2");
    press("applyWindowProfile");
    close();
    check(w->property("splitOpen").toBool() && active == w->property("secondaryActive") &&
          w->property("activeTab").toInt() == tab && tabs == host.property("tabLocations").toVariant(),
          "active pane and both tabs");
    check(pane->property("viewPurpose").toInt() == 1 && pane->property("selectionCount").toInt() == 80 &&
          search->property("text").toString() == "work" && first() == 40, "folder selection query anchor");
    check(term && term->isVisible() && shell("after") == pid, "same running shell");
    fprintf(stderr, "PASS footer profile switch tabs panes folder selection anchor input and shell pid=%d\n", pid);
    qApp->quit();
    return;
  }
