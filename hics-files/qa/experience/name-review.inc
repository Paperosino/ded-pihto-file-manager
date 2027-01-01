if (qgetenv("FOOTER_MODE") == "names" ||
    qgetenv("FOOTER_MODE") == "names-add") {
  const bool adding = qgetenv("FOOTER_MODE") == "names-add";
  const int count = adding ? 2 : 5;
  const int affected = adding ? 1 : 4;
  w->resize(1024, 760);
  check(QTest::qWaitFor([&] { return v->property("count").toInt() == count; }),
        "fixture");
  QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
  check(QTest::qWaitFor([&] {
          return item("folderView")->property("selectionCount").toInt() ==
                 count;
        }),
        "selection");
  auto *dialog = w->findChild<QObject *>("tarDialog");
  check(dialog && QMetaObject::invokeMethod(
                      dialog, "prepare", Q_ARG(QVariant, !adding),
                      Q_ARG(QVariant, adding), Q_ARG(QVariant, QString())),
        "zip prepare");
  auto *save = item("saveNameMap");
  check(QTest::qWaitFor([&] {
          return dialog->property("opened").toBool() && save->isVisible() &&
                 save->isEnabled();
        }),
        "zip review");
  frame();
  check(w->grabWindow().save("/work/review.png"), "review frame");
  check(item("nameReviewRows")->property("count").toInt() == affected,
        "all findings");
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
  check(collisions == (adding ? 1 : 2) && restricted == (adding ? 0 : 2),
        "visible reasons");
  check(item("tarConfirm")->isEnabled() == adding,
        "confirmation available only without secret");
  click(save);
  QFile file("/work/state/hics-fm/reports/last-name-map.json");
  check(QTest::qWaitFor([&] { return file.exists() && save->isEnabled(); }),
        "map publication");
  check(file.open(QIODevice::ReadOnly), "map read");
  auto map = QJsonDocument::fromJson(file.readAll()).object();
  check(map.value("profile") == "zip" &&
            map.value("affected").toInt() == affected &&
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
  check(original.size() == (adding ? 1 : 5) &&
            proposed.size() == original.size(),
        "map bijection");
  check(QDir("/work/home").entryList(QDir::Files).size() == count,
        "no early zip");
  if (adding) {
    check(original.contains("README") && proposed.contains("readme (3)"),
          "implicit directory and occupied suffix");
    QFile old("/work/archive-before"), now("/work/home/archive.zip");
    check(old.open(QIODevice::ReadOnly) && now.open(QIODevice::ReadOnly) &&
              old.readAll() == now.readAll(),
          "unchanged archive bytes");
  }
  frame();
  check(w->grabWindow().save("/work/map.png"), "map frame");
  QTest::keyClick(w, Qt::Key_Escape);
  check(QTest::qWaitFor([&] { return !dialog->property("visible").toBool(); }),
        "cancel");
  fprintf(stderr, "PASS footer names\n");
  qApp->quit();
  return;
}
