if (qgetenv("FOOTER_MODE").startsWith("project-")) {
  const bool rename = qgetenv("FOOTER_MODE") == "project-rename";
  auto *folder = w->findChild<QObject *>("folderModel");
  auto *dialog = w->findChild<QObject *>("projectFiles");
  auto *registry = w->findChild<QObject *>("actionRegistry");
  auto require = [&](bool ok, const char *why) {
    if (!ok) {
      w->grabWindow().save("/work/failure.png");
      qWarning() << why << folder->property("count") << folder->property("selectedCount")
                 << dialog->property("stale");
    }
    check(ok,why);
  };
  require(folder && registry && dialog, "project objects");
  if (qgetenv("FOOTER_MODE") == "project-limit") {
    require(QTest::qWaitFor([&] { return folder->property("count").toInt() == 10001 &&
        !folder->property("busy").toBool() && !folder->property("refreshing").toBool() &&
        w->isActive(); }, 20000), "full listing");
    QVariant result;
    require(QMetaObject::invokeMethod(registry, "dispatch", Q_RETURN_ARG(QVariant,result),
        Q_ARG(QVariant,QVariant("projectFiles"))) && result.toBool(), "limit action");
    require(QTest::qWaitFor([&] { return dialog->property("opened").toBool() &&
        dialog->property("stale").toBool(); }), "limit warning");
    frame();
    click(item("projectFilter"));
    auto *needle = primaryFilterControls(w)("filterNeedle");
    require(QTest::qWaitFor([&] { return needle->hasActiveFocus() &&
        !dialog->property("visible").toBool(); }), "filter focused");
    QTest::keyClick(w, Qt::Key_N);
    QTest::keyClick(w, Qt::Key_E);
    QTest::keyClick(w, Qt::Key_F);
    require(QTest::qWaitFor([&] { return folder->property("count").toInt() == 1; }),
            "filtered to NEF");
    fprintf(stderr, "PASS footer project filter 10001 to one\n");
    qApp->quit();
    return;
  }
  require(QTest::qWaitFor([&] { return folder->property("count").toInt() == 9 &&
      !folder->property("busy").toBool() && !folder->property("refreshing").toBool() &&
      w->isActive(); }), "folder ready");
  QTest::keyClick(w,Qt::Key_A,Qt::ControlModifier);
  require(QTest::qWaitFor([&] {return folder->property("selectedCount").toInt()==9;}), "selection");
  QVariant ok;
  require(QMetaObject::invokeMethod(registry,"dispatch",Q_RETURN_ARG(QVariant,ok),
            Q_ARG(QVariant,QVariant("projectFiles"))) && ok.toBool(), "project action");
  auto *list = item("projectGroups");
  require(QTest::qWaitFor([&] { return dialog->property("opened").toBool() &&
            list->property("count").toInt()==1; }), "only one real group");
  frame();
  auto *card = list->property("currentItem").value<QQuickItem *>();
  require(card, "card");
  auto *head = card->findChild<QQuickItem *>("projectHeading0");
  auto *members = card->findChild<QQuickItem *>("projectMembers0");
  auto *action = card->findChild<QQuickItem *>(rename ? "projectRename0" : "projectCopy0");
  require(head && members && action && !members->isVisible() && !action->isVisible(), "folded");
  click(head);
  const QStringList expected{"set.01.NEF","set.01.jpg","set.01.XmP"};
  auto labels = members->property("text").toString().split('\n');
  require(members->isVisible() && labels.size()==3 && action->isVisible() && action->isEnabled(),
          "physical rows");
  for (const auto &name: expected) require(labels.contains(name), "group member");
  click(head);
  require(!action->isVisible(), "fold again");
  click(head);
  QTest::keyClick(w,Qt::Key_Delete);
  frame();
  require(folder->property("selectedCount").toInt()==9 && dialog->property("opened").toBool(),
          "no implicit delete");
  w->grabWindow().save("/work/group.png");
  click(action);
  auto *batch = w->findChild<QObject *>("batchRenameModel");
  require(QTest::qWaitFor([&] {
    auto *dest = w->findChild<QObject *>(rename ? "batchRenameDialog" : "copyDialog");
    if (!dest || !dest->property("visible").toBool()) return false;
    auto snapshot = rename ? batch->property("previewJson").toString() :
                             dest->property("sourcesJson").toString();
    for (const auto &name: expected) if (!snapshot.contains(name)) return false;
    return !snapshot.contains("other.") && !snapshot.contains("SET.01") &&
           !snapshot.contains(".txt") && !snapshot.contains(".raw") && !snapshot.contains(".dng");
  },8000), "exact handoff");
  frame();
  w->grabWindow().save("/work/next.png");
  require(folder->property("selectedCount").toInt()==9, "selection retained");
  fprintf(stderr,"PASS footer project disclosure delete guard snapshot rename=%d\n", rename);
  qApp->quit();
  return;
}
