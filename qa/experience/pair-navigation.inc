if (qgetenv("FOOTER_MODE") == "pair") {
  w->resize(1380, 760);
  auto *pair = w->findChild<QObject *>("pairedNavigation");
  auto *left = w->findChild<QObject *>("folderModel");
  QObject *right = nullptr;
  auto require = [&](bool ok, const char *why) {
    if (!ok) {
      for (auto *o : {left, right, pair})
        if (o)
          qWarning() << o->objectName() << o->property("location")
                     << o->property("busy") << o->property("linked")
                     << o->property("problem") << o->property("missing")
                     << o->property("expected");
      w->grabWindow().save("/work/failure.png");
    }
    check(ok, why);
  };
  auto at = [](QObject *model, QString path) {
    return model && !model->property("busy").toBool() &&
           model->property("location").toString() == ("/work/" + path) &&
           model->property("listingFailure").toString().isEmpty();
  };
  auto go = [&](QObject *model, QString path) {
    bool accepted = false;
    require(QMetaObject::invokeMethod(
                model, "openDirectory", Q_RETURN_ARG(bool, accepted),
                Q_ARG(QString, QString("/work/") + path)) &&
                accepted,
            "open");
  };
  auto both = [&](QString l, QString r) {
    require(QTest::qWaitFor([&] { return at(left, l) && at(right, r); }),
            "both locations");
    frame();
  };
  require(pair && left && !pair->property("linked").toBool(), "off by default");
  require(QMetaObject::invokeMethod(w, "toggleSplit"), "split");
  require(QTest::qWaitFor([&] {
            right = w->findChild<QObject *>("folderModelSecondary");
            return right && !right->property("busy").toBool() &&
                   !right->property("location").toString().isEmpty();
          }),
          "other panel");
  go(right, "right");
  both("home", "right");
  auto link = [&] {
    auto *button = item("pairNavigationButton");
    require(QTest::qWaitFor(
                [&] { return button->isVisible() && button->isEnabled(); }),
            "link action");
    click(button);
    require(pair->property("linked").toBool() &&
                button->property("checked").toBool(),
            "linked");
  };
  link();
  go(left, "home/same/100% A");
  both("home/same/100% A", "right/same/100% A");
  go(right, "right/return");
  both("home/return", "right/return");
  go(left, "home");
  both("home", "right");
  require(w->grabWindow().save("/work/linked.png"), "linked frame");
  auto missing = [&](QString uri) {
    require(QTest::qWaitFor([&] {
              return pair->property("opened").toBool() &&
                     pair->property("missing").toString() == uri &&
                     !pair->property("creating").toBool();
            }),
            "proposal");
    frame();
    auto text = item("pairedPath")->property("text").toString();
    for (ushort c = 0x2066; c <= 0x2069; ++c)
      text.remove(QChar(c));
    require(text.contains(uri) && !text.contains("file:"), "local path shown");
    require(item("pairedCreate")->isVisible() &&
                item("pairedCreate")->isEnabled(),
            "explicit create");
  };
  go(left, "home/missing/leaf");
  missing("/work/right/missing");
  require(!QFile::exists("/work/right/missing") && at(right, "right"),
          "no background write");
  require(w->grabWindow().save("/work/missing.png"), "proposal frame");
  click(item("pairedCreate"));
  missing("/work/right/missing/leaf");
  require(QFileInfo("/work/right/missing").isDir() &&
              !QFile::exists("/work/right/missing/leaf"),
          "one component only");
  click(item("pairedCreate"));
  both("home/missing/leaf", "right/missing/leaf");
  require(QFileInfo("/work/right/missing/leaf").isDir(), "created branch");
  go(left, "home/blocked");
  require(QTest::qWaitFor([&] {
            return pair->property("opened").toBool() &&
                   !pair->property("problem").toString().isEmpty();
          }) &&
              !item("pairedCreate")->isVisible() &&
              QFileInfo("/work/right/blocked").isFile(),
          "file conflict not missing");
  QTest::keyClick(w, Qt::Key_Escape);
  require(QTest::qWaitFor([&] { return !pair->property("linked").toBool(); }),
          "escape disconnect");
  go(left, "home");
  go(right, "right");
  both("home", "right");
  link();
  go(left, "home/skip");
  missing("/work/right/skip");
  click(item("pairedDisconnect"));
  require(!pair->property("linked").toBool() &&
              !QFile::exists("/work/right/skip"),
          "disconnect without mutation");
  go(left, "home/return");
  both("home/return", "right");
  link();
  go(left, "outside");
  require(QTest::qWaitFor([&] { return pair->property("opened").toBool(); }) &&
              !item("pairedCreate")->isVisible() && at(right, "right"),
          "outside roots");
  QTest::keyClick(w, Qt::Key_Escape);
  require(QTest::qWaitFor([&] { return !pair->property("linked").toBool(); }),
          "outside unlink");
  fprintf(stderr, "PASS footer paired roots both directions missing create "
                  "disconnect outside blocked\n");
  qApp->quit();
  return;
}
