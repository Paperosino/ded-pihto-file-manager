if (qgetenv("FOOTER_MODE") == "names") {
  w->resize(1024, 760);
  check(QTest::qWaitFor([&] { return v->property("count").toInt() == 5; }),
        "fixture");
  QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
  check(QTest::qWaitFor([&] {
          return item("folderView")->property("selectionCount").toInt() == 5;
        }),
        "selection");
  auto *dialog = w->findChild<QObject *>("tarDialog");
  check(dialog && QMetaObject::invokeMethod(
                      dialog, "prepare", Q_ARG(QVariant, true),
                      Q_ARG(QVariant, false), Q_ARG(QVariant, QString())),
        "zip prepare");
  auto *save = item("saveNameMap");
  check(QTest::qWaitFor([&] {
          return dialog->property("opened").toBool() && save->isVisible() &&
                 save->isEnabled();
        }),
        "zip review");
  frame();
  check(w->grabWindow().save("/work/review.png"), "review frame");
  check(item("nameReviewRows")->property("count").toInt() == 4, "all findings");
  int collisions = 0, restricted = 0;
  auto visit = [&](auto &&self, QQuickItem *parent) -> void {
    if (parent->objectName() == "nameRiskRow" && parent->isVisible()) {
      auto text = parent->property("text").toString();
      if (text.contains("Readme") || text.contains("README")) {
        check(text.contains("Регистр или написание"), "collision reason");
        ++collisions;
      } else {
        check(text.contains("Недопустимое имя"), "character reason");
        ++restricted;
      }
    }
    for (auto *child : parent->childItems())
      self(self, child);
  };
  visit(visit, item("nameReviewRows"));
  check(collisions == 2 && restricted == 2, "four visible reasons");
  check(!item("tarConfirm")->isEnabled(), "no secret");
  click(save);
  QFile file("/work/state/hics-fm/reports/last-name-map.json");
  check(QTest::qWaitFor([&] { return file.exists() && save->isEnabled(); }),
        "map publication");
  check(file.open(QIODevice::ReadOnly), "map read");
  auto map = QJsonDocument::fromJson(file.readAll()).object();
  check(map.value("profile") == "zip" && map.value("affected").toInt() == 4 &&
            map.value("uncertain").toBool(),
        "map header");
  QSet<QString> proposed, original;
  for (auto value : map.value("entries").toArray()) {
    auto entry = value.toObject();
    auto name = entry.value("original").toString();
    auto next = entry.value("proposed").toString();
    QFile src("/work/home/" + name);
    check(src.open(QIODevice::ReadOnly) && src.readAll() == name.toUtf8(),
          "source unchanged");
    check(!next.isEmpty() && !next.contains(':') && next != "NUL.txt",
          "portable suggestion");
    proposed.insert(next.toCaseFolded());
    original.insert(name);
  }
  check(original.size() == 5 && proposed.size() == 5, "map bijection");
  check(QDir("/work/home").entryList(QDir::Files).size() == 5, "no early zip");
  frame();
  check(w->grabWindow().save("/work/map.png"), "map frame");
  QTest::keyClick(w, Qt::Key_Escape);
  check(QTest::qWaitFor([&] { return !dialog->property("visible").toBool(); }),
        "cancel");
  fprintf(stderr, "PASS footer names\n");
  qApp->quit();
  return;
}
