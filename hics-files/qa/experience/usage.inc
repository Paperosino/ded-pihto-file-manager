if (qgetenv("CHECK_MODE") == "usage") {
  auto registry = w->findChild<QObject *>("actionRegistry");
  auto dialog = w->findChild<QObject *>("diskUsage");
  auto folder = w->findChild<QObject *>("folderModel");
  QVariant ok;
  require(dialog && folder && registry &&
              QMetaObject::invokeMethod(
                  registry, "dispatch", Q_RETURN_ARG(QVariant, ok),
                  Q_ARG(QVariant, QVariant("diskUsage"))) &&
              ok.toBool(),
          "usage command");
  auto page = [&] { return dialog->property("pageData").value<QJSValue>(); };
  auto row = [&](int i) { return page().property("rows").property(i); };
  wait([&] { return page().property("total").toInt() == 3; }, "usage rows");
  frame();
  require(page().property("logical").toString() ==
                  QString::number((1 << 26) + 8192) &&
              page().property("allocated").toString() == "8192" &&
              page().property("missing").toInt() == 1,
          "unique data");
  auto item = [&](QString name) { return visibleItem(w->contentItem(), name); };
  auto bar = item("usageBar0");
  auto other = item("usageBar1");
  auto first = item("usageRow0");
  require(first && bar && other && bar->width() > 100 && other->width() == 0 &&
              item("usageWarning"),
          "chart and warning");
  auto accessible = QAccessible::queryAccessibleInterface(first);
  require(accessible && accessible->role() == QAccessible::ListItem &&
              accessible->text(QAccessible::Name).contains("real") &&
              accessible->text(QAccessible::Name).contains("На диске"),
          "accessible first row");
  require(w->grabWindow().save("/work/usage.png"), "usage frame");
  click("usageSort2");
  frame();
  require(row(0).property("name").toString() == "closed", "name ascending");
  click("usageSort2");
  frame();
  require(row(0).property("name").toString() == "real", "name descending");
  click("usageSort1");
  frame();
  require(row(0).property("name").toString() == "deep", "logical descending");
  click("usageEnter");
  frame();
  require(page().property("total").toInt() == 2 &&
              row(1).property("shared").toBool(),
          "nested shared");
  w->resize(640, 480);
  frame();
  require(w->grabWindow().save("/work/narrow.png"), "narrow usage");
  click("usageUp");
  frame();
  require(page().property("total").toInt() == 3, "parent");
  click("usageEnter");
  frame();
  QTest::keyClick(w, Qt::Key_Down);
  frame();
  require(dialog->property("selected")
                  .value<QJSValue>()
                  .property("name")
                  .toString() == "alias",
          "keyboard selection");
  QTest::keyClick(w, Qt::Key_Up);
  frame();
  click("usageReveal");
  wait(
      [&] {
        QString uris;
        return !dialog->property("visible").toBool() &&
               QMetaObject::invokeMethod(folder, "selectedUrisJson",
                                         Q_RETURN_ARG(QString, uris)) &&
               QJsonDocument::fromJson(uris.toUtf8()).array() ==
                   QJsonArray{"file:///work/home/deep/sparse"};
      },
      "reveal selected sparse file");
  fprintf(stderr, "PASS compare usage chart totals sort accessible hardlink "
                  "sparse incomplete subtree reveal\n");
  qApp->quit();
  return;
}
