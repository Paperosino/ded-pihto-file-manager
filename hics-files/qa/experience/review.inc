if (phase == "review") {
  auto marks = [] {
    QFile f("/work/config/hics-fm/bookmarks.toml");
    check(f.open(QIODevice::ReadOnly), "read config");
    return f.readAll();
  };
  auto original = marks();
  auto visible = [&](QString id) { return lookup(w->contentItem(), id); };
  auto preview = [&](QString counts) {
    act("importBookmarksButton");
    wait(
        [&] {
          return ready() && visible("cancelBookmarkImport") &&
                 visible("cancelBookmarkImport")->hasActiveFocus();
        },
        "preview");
    auto json = m->property("importPreview").toByteArray();
    auto plan = QJsonDocument::fromJson(json).object();
    check(plan["counts"] == counts && !json.contains("secret") &&
              plan["sources"].toArray().size() == 2 &&
              visible("importRows")->property("count").toInt() == 4,
          "sources and counts");
  };
  auto close = [&] {
    QTest::keyClick(w, Qt::Key_Escape);
    wait([&] { return !visible("cancelBookmarkImport"); }, "close");
  };
  auto confirm = [&] {
    auto b = visible("confirmBookmarkImport");
    check(b && b->isEnabled(), "confirm");
    click(b);
    wait([&] { return ready() && !visible("cancelBookmarkImport"); }, "apply");
  };
  preview("2,1,1");
  check(marks() == original && w->grabWindow().save("/work/preview.png"),
        "read only");
  close();
  check(marks() == original, "cancel");
  preview("2,1,1");
  QFile gtk("/work/config/gtk-3.0/bookmarks");
  check(gtk.open(QIODevice::Append), "append");
  auto size = gtk.size();
  check(gtk.write("file:///work/home/other Other\n") > 0, "change source");
  gtk.close();
  confirm();
  check(marks() == original && m->property("error").toString() == "import",
        "stale plan");
  check(gtk.resize(size), "restore source");
  preview("2,1,1");
  confirm();
  check(m->property("importResult").toString() == "2,1,1", "applied");
  auto saved = marks();
  preview("0,3,1");
  check(!visible("confirmBookmarkImport"), "no-op");
  close();
  check(marks() == saved, "idempotent");
  QString id;
  for (auto v : entries())
    if (v.toObject()["label"] == "First")
      id = v.toObject()["bookmarkId"].toString();
  check(!id.isEmpty() &&
            QMetaObject::invokeMethod(m, "renameBookmark", Q_ARG(QString, id),
                                      Q_ARG(QString, QString("Changed"))),
        "rename");
  wait([&] { return ready() && marks().contains("Changed"); }, "later edit");
  act("undoBookmarkImport");
  wait(
      [&] {
        return ready() &&
               m->property("importResult").toString() == "undo,1,1" &&
               !visible("undoBookmarkImport");
      },
      "undo");
  fprintf(stderr,
          "PASS bookmarks review cancel stale duplicate protected undo\n");
  qApp->quit();
  return;
}
