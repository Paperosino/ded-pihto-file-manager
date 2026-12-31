if (qgetenv("CHECK_MODE").startsWith("table")) {
  w->resize(1160, 960);
  frame();
  QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
  auto press = [&](QString name) {
    QQuickItem *button = nullptr;
    wait(
        [&] {
          button = visibleItem(w->contentItem(), name);
          return button && button->isEnabled();
        },
        qPrintable(name));
    button->forceActiveFocus();
    QTest::keyClick(w, Qt::Key_Space);
  };
  press("copyToButton");
  auto field = w->findChild<QQuickItem *>("copyDestinationPath");
  auto job = w->findChild<QObject *>("copyJob");
  auto table = w->findChild<QObject *>("conflictTable");
  require(job && field && table, "copy controls");
  field->forceActiveFocus();
  QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
  QInputMethodEvent ime;
  ime.setCommitString("/work/right");
  QCoreApplication::sendEvent(field, &ime);
  QTest::keyClick(w, Qt::Key_Return);
  auto data = [](const QString &name) {
    QFile file("/work/right/" + name);
    return file.open(QIODevice::ReadOnly) ? file.readAll() : QByteArray();
  };
  auto clean = [&] {
    return data("alpha.txt") == "old" && data("beta.txt") == "old" &&
           data("group/keep") == "preserved" &&
           !QFile::exists("/work/right/group/add") &&
           !QFile::exists("/work/right/late");
  };
  auto prop = [&](const char *name) {
    return table->property(name).value<QJSValue>();
  };
  auto open = [&] {
    press("reviewConflicts");
    wait([&] { return prop("rows").property("length").toInt() == 3; },
         "all three conflicts");
    frame();
  };
  open();
  click("markAll");
  click("assign_replace");
  if (qgetenv("CHECK_MODE") == "table-late")
    QTest::keyClick(w, Qt::Key_Escape);
  else
    click("cancelTable");
  wait([&] { return !table->property("visible").toBool(); },
       "cancel decisions");
  require(clean(), "no changes on cancel");
  open();
  require(table->property("assigned").toInt() == 0, "no decisions retained");
  auto rows = prop("rows");
  auto index = [&](const QString &name) {
    for (int i = 0; i < 3; i++)
      if (rows.property(i).property("name").toString() == name)
        return rows.property(i).property("index").toInt();
    return -1;
  };
  int a = index("alpha.txt"), b = index("beta.txt"), d = index("group");
  require(a >= 0 && b >= 0 && d >= 0, "indexed rows");
  click("markFiles");
  click("assign_both");
  click("markConflict" + QString::number(a));
  click("assign_replace");
  auto choices = prop("choices");
  require(choices.property(a).toString() == "replace" &&
              choices.property(b).toString() == "both" &&
              choices.property(d).isUndefined(),
          "independent files");
  click("markFolders");
  click("assign_merge");
  require(prop("choices").property(d).toString() == "merge", "folder decision");
  click("reviewTable");
  w->resize(640, 480);
  frame();
  require(w->grabWindow().save("/work/plan.png") && clean(),
          "read only review");
  bool late = qgetenv("CHECK_MODE") == "table-late";
  if (late) {
    QFile file("/work/right/late");
    require(file.open(QIODevice::WriteOnly | QIODevice::NewOnly) &&
                file.write("external") == 8,
            "late target");
  }
  click("submitTable");
  auto state = [&] {
    return QJsonDocument::fromJson(job->property("snapshot").toByteArray())
        .object();
  };
  wait(
      [&] {
        return !job->property("busy").toBool() && state()["phase"].toInt() >= 3;
      },
      "batch done");
  require(data("alpha.txt") == "new" && data("alpha (2).txt") == "old",
          "replace backup");
  require(data("beta.txt") == "old" && data("beta (2).txt") == "new",
          "keep both");
  require(data("group/add") == "added" && data("group/keep") == "preserved",
          "merge");
  require(data("late") == (late ? "external" : "fresh") &&
              !QFile::exists("/work/right/late (2)"),
          "new conflict gets no decision");
  fprintf(stderr, "PASS compare table mixed late=%d\n", int(late));
  qApp->quit();
  return;
}
