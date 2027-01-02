if (qgetenv("FOOTER_MODE").startsWith("builder-")) {
  w->resize(1120, 800);
  frame();
  auto *editor = w->findChild<QObject *>("actionBuilderDialog");
  auto *registry = w->findChild<QObject *>("actionRegistry");
  auto *model = w->findChild<QObject *>("folderModel");
  auto require = [&](bool ok, const char *why) {
    if (!ok) {
      w->grabWindow().save("/work/failure.png");
      if (editor)
        fprintf(stderr, "status=%s\n",
                qPrintable(editor->property("status").toString()));
    }
    check(ok, why);
  };
  require(editor && registry && model, "builder objects");
  require(QTest::qWaitFor([&] {
            return model->property("count").toInt() == 2 &&
                   !model->property("busy").toBool();
          }),
          "two files");
  auto select = [&](int row, int mods) {
    require(QMetaObject::invokeMethod(model, "selectRow", Q_ARG(int, row),
                                      Q_ARG(int, mods)),
            "select");
  };
  select(0, 0);
  select(1, 1);
  require(model->property("selectedCount").toInt() == 2, "selection");
  QVariant answer;
  require(QMetaObject::invokeMethod(
              registry, "dispatch", Q_RETURN_ARG(QVariant, answer),
              Q_ARG(QVariant, QString("customActions"))) &&
              answer.toBool(),
          "registry dispatch");
  auto ready = [&] {
    require(QTest::qWaitFor([&] {
              return editor->property("opened").toBool() &&
                     !editor->property("busy").toBool();
            }),
            "ready");
    frame();
  };
  ready();
  auto *run = item("builderRun"), *save = item("builderSave"),
       *verify = item("builderCheck");
  require(!run->isEnabled() && !save->isEnabled() &&
              editor->property("count").toInt() == 2,
          "no automatic grant");
  QStringList files;
  for (int i = 0; i < 2; ++i) {
    QString name;
    require(QMetaObject::invokeMethod(
                model, "rowName", Q_RETURN_ARG(QString, name), Q_ARG(int, i)),
            "name in view");
    files << name;
  }
  require(files.contains("A \"name\".txt") && files.contains("B two.txt"),
          "exact fixture");
  auto review = [&] {
    click(verify);
    ready();
    require(run->isEnabled() && save->isEnabled(), "review accepted");
    require(!item("builderMime")->isVisible() &&
                !item("builderJson")->isVisible(),
            "review separate from form");
    auto text = item("builderReview")->property("text").toString();
    require(text.contains("/usr/bin/basename") && text.contains("read:path") &&
                text.contains("spawn:basename") &&
                text.endsWith("[1] -a\n[2] --\n[3] /work/home/" +
                              QString(files.at(0)).replace("\"", "\\\"") +
                              "\n[4] /work/home/" +
                              QString(files.at(1)).replace("\"", "\\\"")),
            "exact argv and grants");
  };
  auto execute = [&] {
    click(run);
    ready();
    require(editor->property("actionOutput").toString() ==
                    files.join("\n") + "\n" &&
                !run->isEnabled(),
            "exact output and single use");
  };
  if (qgetenv("FOOTER_MODE") == "builder-edit") {
    require(w->grabWindow().save("/work/start.png"), "start");
    auto editorJs = qmlEngine(item("folderView"))->newQObject(editor);
    require(editorJs.property("rows").property("length").toInt() == 2 &&
                !editor->property("status").toString().isEmpty(),
            "two accepted providers, invalid signature rejected");
    click(item("builderChoose"));
    QTest::keyClick(w, Qt::Key_Down);
    QTest::keyClick(w, Qt::Key_Down);
    QTest::keyClick(w, Qt::Key_Return);
    frame();
    require(
        item("builderChoose")->property("text").toString().contains("dirname"),
        "choose directory helper");
    click(verify);
    ready();
    auto helper = item("builderReview")->property("text").toString();
    require(helper.contains("/usr/bin/dirname") &&
                helper.contains("spawn:dirname") && helper.contains("QA") &&
                helper.contains("1.2") && helper.contains("user"),
            "helper metadata");
    click(item("builderBack"));
    click(item("builderChoose"));
    QTest::keyClick(w, Qt::Key_Down);
    QTest::keyClick(w, Qt::Key_Return);
    frame();
    auto write = [&](const char *id, const QString &value) {
      require(item(id)->setProperty("text", value), "field write");
      frame();
    };
    write("builderName", "Pair");
    item("builderName")->forceActiveFocus();
    QTest::keyClick(w, Qt::Key_Return);
    require(item("builderMime")->hasActiveFocus(), "next builder field");
    write("builderMime", "image/*");
    click(verify);
    ready();
    require(!run->isEnabled(), "wrong MIME");
    write("builderMime", "text/plain");
    write("builderMax", "1");
    click(verify);
    ready();
    require(!run->isEnabled(), "wrong count");
    write("builderMax", "2");
    write("builderMin", "2");
    click(item("builderPlace-archive"));
    click(verify);
    ready();
    require(!run->isEnabled(), "wrong location");
    click(item("builderPlace-file"));
    review();
    const auto scope = item("builderReview")->property("text").toString();
    require(scope.contains("text/plain") && scope.contains("2–2") &&
            scope.contains(item("builderPlace-file")->property("text").toString()),
            "review shows MIME, location and count limits");
    require(w->grabWindow().save("/work/review.png"), "review");
    select(0, 0);
    click(run);
    ready();
    require(!run->isEnabled() &&
                editor->property("actionOutput").toString().isEmpty(),
            "changed selection");
    select(1, 1);
    review();
    click(save);
    frame();
    execute();
    click(item("builderImport"));
    const QString imported =
        R"({"name":"Imported","plugin":"org.hics.filename","action":"basename","filter":{"mime":"text/*","scheme":"file","minimum":2,"maximum":2}})";
    QString rejected = imported;
    rejected.replace("org.hics.filename", "test.invalid")
        .replace("basename", "parent");
    write("builderJson", rejected);
    click(verify);
    ready();
    require(!run->isEnabled() && !save->isEnabled(), "no unsigned fallback");
    QString unsafe = imported;
    unsafe.insert(1, "\"enabled\":true,");
    write("builderJson", unsafe);
    click(verify);
    ready();
    require(!run->isEnabled() && !save->isEnabled(), "untrusted enabled");
    write("builderJson", imported);
    require(!run->isEnabled() && !save->isEnabled(), "import needs review");
    review();
    click(save);
    frame();
    click(item("builderBack"));
    write("builderJson", unsafe);
    require(!run->isEnabled(), "changed preset");
  } else {
    auto presets =
        qmlEngine(item("folderView"))->newQObject(editor).property("presets");
    require(presets.property("length").toInt() == 2 &&
                presets.property(1).property("name").toString() == "Imported",
            "preset restart");
    click(item("builderSaved"));
    QTest::keyClick(w, Qt::Key_Down);
    QTest::keyClick(w, Qt::Key_Return);
    frame();
    require(item("builderName")->property("text").toString() == "Pair" &&
                !run->isEnabled(),
            "reload requires consent");
    review();
    execute();
  }
  for (auto *node = w->activeFocusItem(); node; node = node->parentItem())
    fprintf(stderr, "focus %s %s\n", node->metaObject()->className(),
            qPrintable(node->objectName()));
  for (auto *obj : editor->findChildren<QObject *>())
    if (obj->property("visible").toBool() && obj->property("opened").isValid())
      fprintf(stderr, "popup %s\n", obj->metaObject()->className());
  QTest::keyClick(w, Qt::Key_Escape);
  require(
      QTest::qWaitFor([&] { return !editor->property("visible").toBool(); }),
      "close");
  fprintf(stderr, "PASS footer %s\n", qgetenv("FOOTER_MODE").constData());
  qApp->quit();
  return;
}
