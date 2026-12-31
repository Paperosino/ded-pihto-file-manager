if (qgetenv("CHECK_MODE").startsWith("sha")) {
  const QString hash =
      "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
  auto registry = w->findChild<QObject *>("actionRegistry");
  auto dialog = w->findChild<QObject *>("checksums");
  QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
  frame();
  QVariant ok;
  require(dialog && registry &&
              QMetaObject::invokeMethod(
                  registry, "dispatch", Q_RETURN_ARG(QVariant, ok),
                  Q_ARG(QVariant, QVariant("checksums"))) &&
              ok.toBool(),
          "checksums command");
  wait([&] { return dialog->property("visible").toBool(); },
       "checksums visible");
  frame();
  auto runCheck = [&](QString button) {
    click(button);
    wait(
        [&] {
          return !dialog->property("running").toBool() &&
                 dialog->property("report").value<QJSValue>().isObject();
        },
        "checksum report");
    frame();
    return dialog->property("report").value<QJSValue>();
  };
  if (qgetenv("CHECK_MODE") == "sha-list") {
    auto rows = runCheck("verifyList").property("rows");
    QStringList states{"ok", "mismatch", "missing", "unreadable"};
    require(rows.property("length").toInt() == 4, "four list entries");
    for (int i = 0; i < 4; i++)
      require(rows.property(i).property("state").toString() == states[i],
              "distinct outcome");
  } else if (qgetenv("CHECK_MODE") == "sha-many") {
    auto text = runCheck("makeList").property("manifest").toString();
    require(text.count('\n') == 2 && text.contains(hash + "  input\n") &&
                text.contains("e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934c"
                              "a495991b7852b855  empty\n"),
            "exact two-file list");
    auto findCopy = [&](auto &self, QQuickItem *root) -> QQuickItem * {
      if (!root->isVisible())
        return nullptr;
      if (root->property("text").toString() == "Скопировать список" &&
          root->property("enabled").toBool())
        return root;
      for (auto child : root->childItems())
        if (auto b = self(self, child))
          return b;
      return nullptr;
    };
    auto button = findCopy(findCopy, w->contentItem());
    require(button, "list copy button");
    QGuiApplication::clipboard()->clear();
    QTest::mouseClick(
        w, Qt::LeftButton, Qt::NoModifier,
        button->mapRectToScene(button->boundingRect()).center().toPoint());
    wait([&] { return QGuiApplication::clipboard()->text() == text; },
         "list in clipboard");
  } else {
    auto input = visibleItem(w->contentItem(), "shaInput");
    require(input, "input");
    auto verify = [&](QString text) {
      input->forceActiveFocus();
      QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
      input->setProperty("text", text);
      QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
      QTest::keyClick(w, Qt::Key_C, Qt::ControlModifier);
      QTest::keyClick(w, Qt::Key_Backspace);
      require(input->property("text").toString().isEmpty(),
              "empty before Ctrl+V");
      QTest::keyClick(w, Qt::Key_V, Qt::ControlModifier);
      wait(
          [&] {
            return input->property("text").toString() == text &&
                   dialog->property("ready").toBool();
          },
          "clipboard paste");
      frame();
      return runCheck("verifySha");
    };
    require(verify(hash.toUpper()).property("complete").toBool(),
            "single file");
    require(verify(hash + "  ../right/size").property("error").toString() ==
                "path",
            "no escape");
    require(verify(hash + "  input").property("complete").toBool(),
            "text manifest");
  }
  w->resize(640, 480);
  frame();
  require(w->grabWindow().save("/work/sha.png"), "checksum image");
  click("closeChecksums");
  wait([&] { return !dialog->property("visible").toBool(); }, "closed");
  fprintf(stderr, "PASS compare checksums %s\n",
          qgetenv("CHECK_MODE").constData());
  qApp->quit();
  return;
}
