if (phase.startsWith("repair")) {
  w->resize(1024, 1400);
  frame();
  auto record = [&] {
    for (auto v : entries())
      if (v.toObject()["bookmarkId"] == "absent")
        return v.toObject();
    return QJsonObject{};
  };
  if (phase == "repair-path" || phase == "repair-bind") {
    auto row = lookup(side, "place-absent");
    check(row && offline, "missing bookmark");
    click(row);
    act("repairPlace");
    wait([&] { return lookup(w->contentItem(), "repairVolume"); }, "dialog");
    check(w->grabWindow().save("/work/" + QString(phase) + ".png"), "frame");
    act(phase == "repair-path" ? "repairPath" : "repairVolume");
    wait([&] {
      return ready() && record()["available"].toBool() &&
             record()["uri"] == "file:///work/home";
    }, "new target");
  } else if (phase == "repair-foreign") {
    check(record()["volumeBound"].toBool() && offline &&
              record()["uri"].toString().isEmpty(), "foreign drive rejected");
    auto row = lookup(side, "place-absent");
    check(row, "bound row");
    click(row);
    check(lookup(side, "retryPlace"), "foreign warning");
    act("repairPlace");
    wait([&] { return lookup(w->contentItem(), "repairVolume"); }, "rebind");
    check(!lookup(w->contentItem(), "repairPath"), "no silent unbind");
    QTest::keyClick(w, Qt::Key_Escape);
    frame();
  } else {
    check(record()["volumeBound"].toBool() && record()["available"].toBool()
              && record()["uri"] == "file:///work/home", "original restored");
  }
  fprintf(stderr, "PASS bookmarks %s\n", phase.constData());
  qApp->quit();
  return;
}
