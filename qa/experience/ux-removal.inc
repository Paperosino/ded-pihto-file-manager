if (qgetenv("FOOTER_MODE") == "ux-removal") {
  auto *pane = item("folderView");
  auto *menu = w->findChild<QObject *>("colorSchemeMenu");
  w->resize(1024,720);
  frame();
  for (int theme : {2,1}) {
    QQuickItem *option = nullptr;
    check(menu && QMetaObject::invokeMethod(menu, "itemAt", Q_RETURN_ARG(QQuickItem *,option),
                                             Q_ARG(int, theme)) && option, "theme option");
    check(QMetaObject::invokeMethod(option,"click") && QTest::qWaitFor([&] {
      return option->property("checked").toBool();
    }), "switch theme");
    frame();
    QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
    check(QTest::qWaitFor([&] { return pane->property("selectionCount").toInt() == 11; }), "select all");
    QColor surface;
    for (bool permanent : {false,true}) {
      QTest::keyClick(w, Qt::Key_Delete, permanent ? Qt::ShiftModifier : Qt::NoModifier);
      auto *dialog = w->findChild<QObject *>(permanent ? "permanentDeleteDialog" : "trashAllConfirmation");
      check(dialog && QTest::qWaitFor([&] {return dialog->property("opened").toBool();}), "confirmation");
      auto *cancel = item(permanent ? "permanentDeleteCancel" : "cancelTrashAll");
      auto *action = item(permanent ? "permanentDeleteConfirm" : "confirmTrashAll");
      auto *heading = item(permanent ? "permanentDeleteHeading" : "trashAllHeading");
      auto *toggle = item(permanent ? "permanentDeleteDisclosure" : "trashAllDisclosure");
      auto *names = item(permanent ? "permanentDeleteNames" : "trashAllNames");
      check(cancel->hasActiveFocus() && action->property("highlighted").toBool(), "safe focus, explicit action");
      check(cancel->property("tonal").toBool() && !cancel->property("highlighted").toBool()
                && !toggle->property("tonal").toBool() && !toggle->property("highlighted").toBool()
                && action->property("destructive").toBool() == permanent,
            "secondary cancel, plain disclosure, destructive only for permanent removal");
      check(heading->isVisible() && heading->property("font").value<QFont>().bold(), "heading");
      auto snapshot = [&] {return dialog->property(permanent ? "sourcesJson" : "snapshot").toString();};
      const auto sources = snapshot();
      check(QJsonDocument::fromJson(sources.toUtf8()).array().size() == 11, "frozen sources");
      if (names->isVisible()) click(toggle);
      check(!names->isVisible(), "collapse");
      click(toggle);
      check(names->isVisible() && names->property("count").toInt() == 11, "all names once");
      if (permanent) {
        auto summary = item("permanentDeleteSummary")->property("text").toString();
        check(summary.contains("11") && !summary.contains("file"), "count without repeated names");
      }
      frame();
      auto shot = w->grabWindow();
      check(shot.save(QString("/work/%1-%2.png").arg(permanent ? "delete" : "trash").arg(theme)), "capture");
      auto fill = [&](QQuickItem *button) {
        const auto bounds = rect(button);
        return shot.pixelColor(QPoint(qRound(bounds.left()+8), qRound(bounds.center().y())));
      };
      check(fill(action) != fill(cancel) && fill(cancel) != fill(toggle)
                && fill(action) != fill(toggle), "distinct action surfaces");
      const auto box = rect(heading);
      auto color = shot.pixelColor(QPoint(qRound(box.right()-35),qRound(box.center().y())));
      if (!permanent) surface = color;
      check(surface == color && ((theme == 1) == (color.lightness() > 128)), "matching theme surfaces");
      check(snapshot() == sources && rect(action).bottom() <= w->height(), "unchanged intent and visible action");
      QTest::keyClick(w,Qt::Key_Escape);
      check(QTest::qWaitFor([&] { return !dialog->property("visible").toBool() &&
          pane->hasActiveFocus(); }), "restore view");
      for(int n=1;n<=11;++n) {
        QFile f(QString("/work/home/file%1.txt").arg(n,2,10,QChar('0')));
        check(f.open(QIODevice::ReadOnly) && f.readAll() == "original", "cancel preserves files");
      }
    }
  }
  fprintf(stderr,"PASS footer ux-removal\n");
  qApp->quit();
  return;
}
