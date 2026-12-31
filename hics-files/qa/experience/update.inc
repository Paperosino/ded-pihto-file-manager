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
  click("updateRight");
  frame();
  require(summary().property("missing").toInt() == 3 &&
              summary().property("bytes").toString() == "7" &&
              summary().property("updates").toInt() == 0,
          "only missing by default");
  click("chooseUpdate1");
  frame();
  require(summary().property("updates").toInt() == 1 &&
              summary().property("bytes").toString() ==
                  QString::number(7 + incomingSize),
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
  click("copyReplace");
  wait(
      [&] {
        return !job->property("busy").toBool() &&
               snapshot()["phase"].toInt() >= 3;
      },
      "completed first group");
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
  click("copyCancel");
  wait(
      [&] {
        return data("nested/child") == "more" &&
               !job->property("busy").toBool() &&
               snapshot()["phase"].toInt() == 3;
      },
      "next folder");
  require(untouched(), "no unrelated writes");
  fprintf(stderr,
          "PASS compare update selected replacement and nested groups\n");
  qApp->quit();
  return;
}
