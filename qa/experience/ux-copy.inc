if (qgetenv("FOOTER_MODE").startsWith("ux-copy")) {
  auto *model = w->findChild<QObject *>("folderModel");
  auto *registry = w->findChild<QObject *>("actionRegistry");
  auto *dialog = w->findChild<QObject *>("copyDialog");
  check(model && registry && dialog && QTest::qWaitFor([&] {
    return model->property("count").toInt() == 11 && !model->property("busy").toBool();
  }), "eleven sources");
  QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
  check(QTest::qWaitFor([&] { return model->property("selectedCount").toInt() == 11; }), "select all");
  auto launch = [&](QString action, QString picker) {
    QVariant ok;
    check(QMetaObject::invokeMethod(registry, "dispatch", Q_RETURN_ARG(QVariant, ok),
                                    Q_ARG(QVariant, QVariant(action))) && ok.toBool(), "dispatch");
    auto *popup = w->findChild<QObject *>(picker);
    check(popup && QTest::qWaitFor([&] {
      return popup->property("opened").toBool() && popup->property("currentUri").toString() == "file:///work/home";
    }), "source folder");
    frame();
    check(!dialog->property("visible").toBool() && popup->property("sourceSummary").toString().contains("11"),
          "summary before planning");
    return popup;
  };
  if (qgetenv("FOOTER_MODE") == "ux-copy-before") {
    QVariant ok;
    check(QMetaObject::invokeMethod(registry, "dispatch", Q_RETURN_ARG(QVariant, ok),
                                    Q_ARG(QVariant, QVariant("copyTo"))) && ok.toBool(), "copy to");
    check(QTest::qWaitFor([&] {
      return dialog->property("opened").toBool() && dialog->property("conflictsLeft").toInt() == 11 &&
             dialog->property("defaultSkip").toBool();
    }), "before: eleven false conflicts");
    frame();
    check(w->grabWindow().save("/work/before.png"), "capture");
    fprintf(stderr, "PASS footer ux-copy-before 11 conflicts skip\n");
    qApp->quit();
    return;
  }
  auto *move = launch("moveTo", "moveDialog");
  check(!item("moveConfirm")->isEnabled(), "forbid move into same folder");
  QTest::keyClick(w, Qt::Key_Escape);
  check(QTest::qWaitFor([&] { return !move->property("visible").toBool(); }), "cancel move");
  launch("copyTo", "copyToPicker");
  check(w->grabWindow().save("/work/choose.png"), "capture");
  if (qgetenv("FOOTER_MODE") == "ux-copy-same") {
    check(QTest::qWaitFor([&] { return item("copyToConfirm")->isEnabled(); }), "same ready");
    click(item("copyToConfirm"));
    frame();
    check(QTest::qWaitFor([&] {
      return dialog->property("opened").toBool() && dialog->property("conflictsLeft").toInt() == 11 &&
             item("copyKeepBoth")->property("checked").toBool() && !dialog->property("defaultSkip").toBool() &&
             item("copyStart")->isEnabled();
    }), "explicit keep both");
    frame();
    click(item("copyKeepBoth"));
    const auto warning = QCoreApplication::translate("ConflictTable", "Nothing will be copied.");
    check(dialog->property("defaultSkip").toBool() && item("copyConflictCount")->isVisible() &&
          item("copyConflictCount")->property("text").toString() == warning &&
          QDir("/work/home").entryList(QDir::Files).size() == 11, "explicit warning before skipping all");
    check(w->grabWindow().save("/work/skip-all.png"), "capture skip warning");
    click(item("copyKeepBoth"));
    check(!dialog->property("defaultSkip").toBool(), "restore keep both");
    check(w->grabWindow().save("/work/same.png"), "capture same");
    click(item("copyStart"));
    check(QTest::qWaitFor([&] { return QDir("/work/home").entryList(QDir::Files).size() == 22; }), "copies");
    fprintf(stderr, "PASS footer ux-copy-same\n");
    qApp->quit();
    return;
  }
  check(chooseFolder(w, nullptr, "/work/empty", "copyTo"), "choose empty folder");
  check(QTest::qWaitFor([&] {
    return dialog->property("opened").toBool() && dialog->property("conflictsLeft").toInt() == 0 &&
           item("copyDestinationPath")->property("text").toString() == "/work/empty" &&
           item("copyStart")->isEnabled();
  }), "no false conflicts");
  frame();
  check(w->grabWindow().save("/work/plan.png"), "plan");
  click(item("copyStart"));
  check(QTest::qWaitFor([&] { return QDir("/work/empty").entryList(QDir::Files).size() == 11; }), "publication");
  fprintf(stderr, "PASS footer ux-copy\n");
  qApp->quit();
  return;
}
