if (phase == "missing") {
  w->resize(1024, 1360);
  frame();
  auto select = [&](const char *id) {
    auto row = lookup(side, id);
    check(row && row->isEnabled() &&
              rect(item("placesList")).contains(rect(row).center()),
          id);
    click(row);
  };
  auto warning = [&](QString title) {
    auto label = lookup(side, "unavailablePlaceName");
    auto retry = lookup(side, "retryPlace");
    return title.isEmpty() ? !label && !retry
                           : label && retry &&
                                 label->property("text").toString() == title &&
                                 retry->isEnabled();
  };
  auto location = [&] { return side->property("currentUri").toString(); };
  auto present = [&](QString id) {
    for (auto v : entries())
      if (v.toObject()["bookmarkId"] == id)
        return v.toObject()["available"].toBool();
    return false;
  };
  auto docs = lookup(side, "place-XDG_DOCUMENTS_DIR");
  check(docs && docs->property("mutedPlace").toBool() &&
            docs->property("trailingSymbol").toString().isEmpty() &&
            docs->property("toolTipText").toString().contains("Documents") &&
            !docs->property("toolTipText").toString().contains("file:"),
        "muted standard folder with readable tooltip");
  auto speech = QAccessible::queryAccessibleInterface(docs);
  check(speech && speech->text(QAccessible::Name).contains("недоступ"),
        "announce unavailable standard folder");
  select("place-XDG_DOCUMENTS_DIR");
  auto reason = [&]() {
    auto message = lookup(side, "unavailablePlaceReason");
    return message ? message->property("text").toString() : QString();
  };
  check(reason().contains("права доступа") && !reason().contains("заклад", Qt::CaseInsensitive),
        "no bookmark claim for standard folder");
  check(w->grabWindow().save("/work/standard.png"), "standard folder message");
  check(QDir().mkdir("/work/home/Documents"), "restore standard folder");
  act("retryPlace");
  wait([&] { return ready() && warning("") && location() == "file:///work/home/Documents"; },
       "standard folder retry opens");
  frame();
  docs = lookup(side, "place-XDG_DOCUMENTS_DIR");
  check(docs && !docs->property("mutedPlace").toBool() &&
            !docs->property("toolTipText").toString().contains("file:"),
        "restored folder available");
  select("place-home");
  wait([&] { return location() == "file:///work/home"; }, "home after standard folder");
  select("place-absent");
  check(reason().contains("Закладка сохранена"), "bookmark retention explanation");
  check(warning("Offline"), "offline name and retry");
  act("retryPlace");
  wait([&] { return ready() && warning("Offline"); }, "failed retry");
  check(w->grabWindow().save("/work/missing.png"), "warning frame");
  select("place-home");
  wait([&] { return warning("") && location() == "file:///work/home"; },
       "home cleared");
  select("place-absent");
  const auto old = side->property("unavailableAttempt");
  check(QDir().mkdir("/work/missing"), "restore directory");
  act("retryPlace");
  wait(
      [&] {
        return ready() && warning("") && location() == "file:///work/missing";
      },
      "retry opened");
  select("place-other");
  check(warning("Other disk"), "new problem");
  check(QMetaObject::invokeMethod(side, "finishPlaceRefresh",
                                  Q_ARG(QVariant, old)),
        "late reply");
  frame();
  check(warning("Other disk"), "old success did not clear newer error");
  check(QDir().mkdir("/work/away"), "restore other");
  act("refreshPlacesButton");
  wait([&] { return ready() && present("other") && warning(""); },
       "passive refresh");
  check(location() == "file:///work/missing",
        "passive refresh did not navigate");
  check(QDir().rmdir("/work/away"), "disconnect");
  act("refreshPlacesButton");
  wait([&] { return ready() && !present("other"); }, "disconnected");
  select("place-other");
  check(warning("Other disk"), "removed problem");
  check(QMetaObject::invokeMethod(m, "removeBookmark",
                                  Q_ARG(QString, QStringLiteral("other"))),
        "remove");
  wait([&] { return ready() && warning("") && !lookup(side, "place-other"); },
       "removed cleared");
  fprintf(stderr,
          "PASS bookmarks missing retry home restore late refresh removal\n");
  qApp->quit();
  return;
}
