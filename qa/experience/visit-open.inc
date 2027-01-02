auto openVisits = [&] {
  key(Qt::Key_K, Qt::ControlModifier);
  wait(
      [&] {
        return window->activeFocusItem() &&
               window->activeFocusItem()->objectName() == "commandQuery";
      },
      "palette");
  for (auto k : {Qt::Key_F, Qt::Key_I, Qt::Key_N, Qt::Key_D, Qt::Key_V,
                 Qt::Key_I, Qt::Key_S, Qt::Key_I, Qt::Key_T})
    key(k);
  wait([&] { return entryNamed(window->contentItem(), "command-findVisit"); },
       "visit command");
  key(Qt::Key_Return);
  wait(
      [&] {
        return window->activeFocusItem() &&
               window->activeFocusItem()->objectName() == "visitQuery";
      },
      "search focus");
  auto *flight = view->property("folderFlight").value<QObject *>();
  if (!flight || flight->property("running").toBool())
    qFatal("Folder transition obscures the history dialog");
};
auto countVisits = [&](int n) {
  wait(
      [&] {
        auto *list = entryNamed(window->contentItem(), "visitResults");
        return list && list->property("count").toInt() == n;
      },
      "visit count");
};
if (qEnvironmentVariableIsSet("CHECK_RESTART")) {
  openVisits();
  countVisits(0);
  fprintf(stderr, "PASS no previous visits after restart\n");
  qApp->quit();
  return;
}
