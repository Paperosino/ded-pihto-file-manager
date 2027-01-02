if (phase == "groups" || phase == "restore-groups") {
  w->resize(1024, 1600);
  frame();
  auto button = [&](QString name) {
    auto root = w->contentItem();
    wait([&] { return lookup(root, name) && lookup(root, name)->isEnabled(); },
         qPrintable(name));
    return lookup(root, name);
  };
  auto verify = [&] {
    QStringList names;
    bool missing = false;
    for (auto v : entries()) {
      auto r = v.toObject();
      if (r["label"] == "Offline")
        missing = !r["available"].toBool();
      if (r["section"] == "Team") {
        check(r["available"].toBool(), "group address");
        names << r["label"].toString();
      }
    }
    check(missing && names == QStringList{"Server", "Local", "Query"},
          "order and offline");
  };
  if (phase == "groups") {
    QTest::mouseClick(w, Qt::RightButton, Qt::NoModifier,
                      rect(button("place-saved:a")).center().toPoint());
    click(button("bookmarkSavedSearch"));
    wait(opened, "saved search editor");
    check(text() == "Query", "query title");
    section->setProperty("text", "Team");
    save();
    verify();
    click(button("place-section/bookmarks/Team"));
    wait(
        [&] {
          return !lookup(side, "place-server") &&
                 !lookup(side, "place-local") && lookup(side, "place-absent");
        },
        "collapse only Team");
    click(button("place-section/bookmarks/Team"));
    button("place-server");
    button("place-local");
  }
  click(button("transferGroups"));
  auto action = button(phase == "groups" ? "exportGroups" : "importGroups");
  check(w->grabWindow().save("/work/" + QString::fromLatin1(phase) + ".png"),
        "capture");
  auto details = button("transferDetails");
  check(!details->property("checked").toBool(), "details collapsed");
  click(details);
  check(details->property("checked").toBool(), "details expanded");
  click(details);
  click(action);
  wait(
      [&] {
        auto r = lookup(w->contentItem(), "transferResult");
        return ready() && r && !r->property("text").toString().isEmpty();
      },
      "transfer result");
  check(m->property("error").toString().isEmpty(), "transfer");
  verify();
  fprintf(stderr, "PASS bookmarks %s\n", phase.constData());
  qApp->quit();
  return;
}
