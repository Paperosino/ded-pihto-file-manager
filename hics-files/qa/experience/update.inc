if (qgetenv("CHECK_MODE").startsWith("update")) {
  w->resize(1160, 960);
  frame();
  auto item = [&](QString name) { return visibleItem(w->contentItem(), name); };
  auto summary = [&] { return dialog->property("summary").value<QJSValue>(); };
  auto data = [&](QString path) {
    QFile f("/work/right/" + path);
    return f.open(QIODevice::ReadOnly) ? f.readAll() : QByteArray();
  };
  auto untouched = [&] {
    return data("untouched") == "keep" && data("skip") == "stay";
  };
  const auto incomingSize = QFile("/work/home/change").size();
  const auto original = data("change");
  const bool interrupted = qgetenv("CHECK_MODE") == "update-interrupted";
  const bool ten = interrupted || qgetenv("CHECK_MODE") == "update-ten";
  click("updateRight");
  frame();
  require(summary().property("missing").toInt() == (ten ? 11 : 3) &&
              summary().property("excluded").toInt() == 2 &&
              summary().property("bytes").toString() == (ten ? "15" : "7") &&
              summary().property("updates").toInt() == 0,
          "only missing by default");
  click("chooseUpdate1");
  frame();
  require(summary().property("updates").toInt() == 1 &&
              summary().property("bytes").toString() ==
                  QString::number((ten ? 15 : 7) + incomingSize) &&
              summary().property("excluded").toInt() == 1,
          "one selected replacement");
  require(w->grabWindow().save("/work/plan.png"), "plan image");
  auto alter = [&] {
    QFile f("/work/right/change");
    require(f.open(QIODevice::WriteOnly) && f.write("external") == 8,
            "concurrent change");
  };
  if (qgetenv("CHECK_MODE") == "update-stale") {
    alter();
    click("updateRight");
    wait([&] { return model->property("phase").toInt() == 6; },
         "changed plan blocked");
    require(untouched() && data("change") == "external" &&
                !QFile::exists("/work/right/added"),
            "no stale writes");
    fprintf(stderr, "PASS compare update stale before apply\n");
    qApp->quit();
    return;
  }
  click("updateRight");
  auto job = w->findChild<QObject *>("copyJob");
  auto snapshot = [&] {
    return QJsonDocument::fromJson(job->property("snapshot").toByteArray())
        .object();
  };
  wait([&] { return item("copyCompare") != nullptr; }, "fresh conflict");
  require(job && !job->property("updateGuard").toString().isEmpty() &&
              data("change") == original && untouched(),
          "waiting for decision");
  click("copyCompare");
  wait(
      [&] {
        auto button = item("copyReplace");
        return button && button->isEnabled();
      },
      "replace decision");
  frame();
#include "differences.inc"
  if (qgetenv("CHECK_MODE") == "update-late")
    alter();
  if (interrupted) {
    QFile f("/work/home/z4/item");
    require(f.open(QIODevice::WriteOnly) && f.write("changed") == 7, "alter next source");
  }
  auto *copy = w->findChild<QObject *>("copyDialog");
  require(copy, "copy report");
  QSignalSpy closures(copy, SIGNAL(closed()));
  click("copyReplace");
  wait([&] {
    return !job->property("busy").toBool() &&
           (copy->property("updateStopped").toBool() ||
            copy->property("updateDone").toInt() == (ten ? 10 : 2));
  }, "automatic groups");
  wait([&] { return copy->property("opened").toBool(); }, "report finished opening");
  require(closures.isValid() && closures.isEmpty() && copy->property("opened").toBool(),
          "single report without closing");
  if (ten) {
    auto history = copy->property("updateHistory").value<QJSValue>();
    require(history.property("length").toInt() == 10, "ten results");
    QSet<QString> paths;
    const auto notStarted = QCoreApplication::translate("HicsFileManager", "Not started");
    for (int n = 0; n < 10; ++n) {
      auto row = history.property(n);
      paths.insert(row.property("path").toString());
      auto result = row.property("result").toString();
      require(!result.isEmpty() && (result == notStarted) == (interrupted && n > 5),
              "group execution status");
    }
    require(paths.size() == 10, "all target paths");
    click("copyCompletedReport");
    auto *details = w->findChild<QObject *>("folderUpdateReport");
    wait([&] { return details && details->property("opened").toBool(); }, "open group summary");
    auto *groups = item("folderUpdateGroups");
    require(groups && groups->property("count").toInt() == 10, "details for each group");
    frame();
    require(w->grabWindow().save("/work/groups.png"), "group report");
    QTest::keyClick(w, Qt::Key_Escape);
    wait([&] { return !details->property("visible").toBool(); }, "dismiss details");
    require(closures.isEmpty() && copy->property("opened").toBool(), "preserve parent report");
  }
  if (interrupted) {
    require(copy->property("updateStopped").toBool() && copy->property("updateDone").toInt() == 5 &&
            data("z3/item") == "x" && !QFile::exists("/work/right/z4/item") &&
            !QFile::exists("/work/right/z8/item") && untouched(), "stop on changed source");
    fprintf(stderr, "PASS compare update stopped before changed group and remaining groups\n");
    qApp->quit();
    return;
  }
  if (qgetenv("CHECK_MODE") == "update-late") {
    require(snapshot()["phase"].toInt() == 5 && data("change") == "external" &&
                untouched() && !QFile::exists("/work/right/added"),
            "late guard");
    fprintf(stderr, "PASS compare update late before copy\n");
    qApp->quit();
    return;
  }
  require(snapshot()["phase"].toInt() == 3 && data("added/item") == "new" &&
              data("change") == "updated" && untouched(),
          "first group on disk");
  frame();
  require(data("nested/child") == "more" && item("updateTotals") &&
          item("updateTotals")->property("text").toString().contains(ten ? "10/10" : "2/2"),
          "combined result");
  if (ten)
    for (int n = 1; n <= 8; ++n)
      require(data(QString("z%1/item").arg(n)) == "x", "nested group copied");
  require(w->grabWindow().save("/work/complete.png"), "capture update report");
  require(untouched(), "no unrelated writes");
  fprintf(stderr,
          "PASS compare update selected replacement and nested groups\n");
  qApp->quit();
  return;
}
