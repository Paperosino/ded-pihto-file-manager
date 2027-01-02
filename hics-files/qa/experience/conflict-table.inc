if (qgetenv("CHECK_MODE").startsWith("table")) {
  w->resize(1160, 960);
  frame();
  QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
  auto press = [&](QString name) {
    QQuickItem *button = nullptr;
    wait(
        [&] {
          button = visibleItem(w->contentItem(), name);
          return button && button->isEnabled();
        },
        qPrintable(name));
    button->forceActiveFocus();
    QTest::keyClick(w, Qt::Key_Space);
  };
  auto *command = w->findChild<QQuickItem *>("copyToButton");
  require(command && QTest::qWaitFor([&] { return command->isEnabled(); }),
        "copy command available");
  if (command->isVisible()) {
    press("copyToButton");
  } else {
    press("toolbarMore");
    auto *menu = w->findChild<QObject *>("toolbarMoreMenu");
    require(menu && QTest::qWaitFor(
                      [&] { return menu->property("opened").toBool(); }),
          "overflow opened");
    auto selected = [&] {
      auto *list = menu->property("contentItem").value<QQuickItem *>();
      auto *row =
          list ? list->property("currentItem").value<QQuickItem *>() : nullptr;
      return row && row->property("text") == command->property("text");
    };
    for (int i = 0; i <= menu->property("count").toInt() && !selected(); ++i)
      QTest::keyClick(w, Qt::Key_Down);
    require(selected(), "copy command reachable in overflow");
    QTest::keyClick(w, Qt::Key_Return);
  }
  require(!w->findChild<QQuickItem *>("copyDestinationPath"), "copy form deferred");
  require(chooseFolder(w, nullptr, "/work/right", "copyTo"),"destination picker");
  auto field = w->findChild<QQuickItem *>("copyDestinationPath");
  auto job = w->findChild<QObject *>("copyJob");
  auto table = w->findChild<QObject *>("conflictTable");
  require(job && field && table, "copy controls");
  auto data = [](const QString &name) {
    QFile file("/work/right/" + name);
    return file.open(QIODevice::ReadOnly) ? file.readAll() : QByteArray();
  };
  auto clean = [&] {
    return data("alpha.txt") == "old" && data("beta.txt") == "old" &&
           data("group/keep") == "preserved" &&
           !QFile::exists("/work/right/group/add") &&
           !QFile::exists("/work/right/late");
  };
  auto prop = [&](const char *name) {
    return table->property(name).value<QJSValue>();
  };
  auto open = [&] {
    press("reviewConflicts");
    wait([&] { return prop("rows").property("length").toInt() == 3; },
         "all three conflicts");
    frame();
  };
  open();
  click("markAll");
  click("assign_replace");
  if (qgetenv("CHECK_MODE") == "table-late")
    QTest::keyClick(w, Qt::Key_Escape);
  else
    click("cancelTable");
  wait([&] { return !table->property("visible").toBool(); },
       "cancel decisions");
  require(clean(), "no changes on cancel");
  open();
  require(table->property("assigned").toInt() == 0, "no decisions retained");
  auto rows = prop("rows");
  auto index = [&](const QString &name) {
    for (int i = 0; i < 3; i++)
      if (rows.property(i).property("name").toString() == name)
        return rows.property(i).property("index").toInt();
    return -1;
  };
  int a = index("alpha.txt"), b = index("beta.txt"), d = index("group");
  require(a >= 0 && b >= 0 && d >= 0, "indexed rows");
  if (qgetenv("CHECK_MODE") == "table-simple") {
    auto *search = visibleItem(w->contentItem(), "conflictSearch");
    require(search, "search");
    search->forceActiveFocus();
    for (char c : QByteArray("alpha")) QTest::keyClick(w, Qt::Key(Qt::Key_A + c - 'a'));
    wait([&] { return prop("filtered").property("length").toInt() == 1; }, "filtered file");
    QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
    QTest::keyClick(w, Qt::Key_Backspace);
    wait([&] { return prop("filtered").property("length").toInt() == 3; }, "clear filter");
    click("filterConflictKind");
    wait([&] { return prop("filtered").property("length").toInt() == 2; }, "files only");
    click("toggleConflictMode");
    wait([&] {
      auto *button = visibleItem(w->contentItem(), "assign_both");
      return button && button->isEnabled();
    }, "simple decision");
    w->resize(640, 480);
    frame();
    const int current = table->property("currentSource").toInt();
    require(prop("matching").property("length").toInt() == 2 &&
            !visibleItem(w->contentItem(), "assign_merge")->isEnabled(), "only similar files");
    click("applySimilar");
    click("assign_both");
    frame();
    require(w->grabWindow().save("/work/simple.png"), "simple screenshot");
    const QRectF screen(0, 0, w->width(), w->height());
    for (QString id : {"toggleConflictMode", "applySimilar", "assign_skip", "assign_both",
                       "assign_replace", "cancelTable", "reviewTable"}) {
      auto *button = visibleItem(w->contentItem(), id);
      require(button && screen.contains(button->mapRectToScene(button->boundingRect())),
              qPrintable("narrow button: " + id));
      for (auto *parent = button->parentItem(); parent; parent = parent->parentItem())
        if (parent->clip())
          require(parent->boundingRect().contains(button->mapRectToItem(parent, button->boundingRect())),
                  qPrintable("clipped: " + id));
    }
    click("toggleConflictMode");
    w->resize(1160, 960);
    frame();
    require(table->property("assigned").toInt() == 2 &&
            table->property("currentSource").toInt() == current, "retain assignments and row");
    click("filterConflictKind");
    click("filterConflictKind");
    frame();
  } else {
    click("markFiles");
    click("assign_both");
  }
  click("markConflict" + QString::number(a));
  click("assign_replace");
  auto choices = prop("choices");
  require(choices.property(a).toString() == "replace" &&
              choices.property(b).toString() == "both" &&
              choices.property(d).isUndefined(),
          "independent files");
  click("markFolders");
  click("assign_merge");
  require(prop("choices").property(d).toString() == "merge", "folder decision");
  click("reviewTable");
  w->resize(640, 480);
  frame();
  auto cell = [&](QString prefix, int i) {
    auto part = visibleItem(w->contentItem(), prefix + QString::number(i));
    require(part, qPrintable(prefix));
    return part;
  };
  QSet<QString> fills;
  for (int i : {a, b, d}) {
    auto source = cell("conflictSource", i)->property("text").toString();
    source.remove(QChar(0x2066)).remove(QChar(0x2068)).remove(QChar(0x2069));
    const auto name = i == a ? "alpha.txt" : i == b ? "beta.txt" : "group";
    require(source == QStringLiteral("/work/home/") + name,
            "readable source path");
    fills.insert(cell("decision", i)->property("color").toString());
  }
  require(fills.size() == 3 && visibleItem(w->contentItem(), "replacementWarning") &&
              visibleItem(w->contentItem(), "submitTable")->property("highlighted").toBool(),
          "distinct decisions, warning and primary action");
  auto candidate = cell("conflictTarget", b)->property("text").toString();
  require(candidate.contains("beta<b><u>&nbsp;(2)</u></b>.txt"),
          "only inserted name fragment emphasized");
  require(w->grabWindow().save("/work/plan.png") && clean(),
          "read only review");
  bool late = qgetenv("CHECK_MODE") == "table-late";
  if (late) {
    QFile file("/work/right/late");
    require(file.open(QIODevice::WriteOnly | QIODevice::NewOnly) &&
                file.write("external") == 8,
            "late target");
  }
  click("submitTable");
  auto state = [&] {
    return QJsonDocument::fromJson(job->property("snapshot").toByteArray())
        .object();
  };
  wait(
      [&] {
        return !job->property("busy").toBool() && state()["phase"].toInt() >= 3;
      },
      "batch done");
  require(data("alpha.txt") == "new" && data("alpha (2).txt") == "old",
          "replace backup");
  require(data("beta.txt") == "old" && data("beta (2).txt") == "new",
          "keep both");
  require(data("group/add") == "added" && data("group/keep") == "preserved",
          "merge");
  require(data("late") == (late ? "external" : "fresh") &&
              !QFile::exists("/work/right/late (2)"),
          "new conflict gets no decision");
  fprintf(stderr, "PASS compare table mixed late=%d\n", int(late));
  qApp->quit();
  return;
}
