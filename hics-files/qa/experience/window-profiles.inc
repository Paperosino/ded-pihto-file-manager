if (qgetenv("FOOTER_MODE").startsWith("window-profiles")) {
  const bool restart = qgetenv("FOOTER_MODE").endsWith("-restart");
  w->resize(1366, 880);
  frame();
  auto *panel = w->findChild<QObject *>("windowProfiles");
  auto *registry = w->findChild<QObject *>("actionRegistry");
  auto *prefs = qmlEngine(v)->rootContext()->contextProperty("hicsPreferences").value<QObject *>();
  check(panel && registry && prefs, "profile objects");
  auto js = qmlEngine(v)->newQObject(panel);
  auto state = [&] { return js.property("state"); };
  auto current = [&] { return state().property("current"); };
  auto wait = [&](auto condition, const char *why) {
    if (!QTest::qWaitFor(condition)) {
      fprintf(stderr, "profile error %s %s %s\n", qPrintable(js.property("request").toString()),
              qPrintable(js.property("status").toString()), qPrintable(js.property("problem").toString()));
      w->grabWindow().save("/work/failure.png");
      check(false, why);
    }
    frame();
  };
  auto ready = [&] { return js.property("ready").toBool() && state().isObject(); };
  auto trace = [&](const char *name) {
    fprintf(stderr, "%s split=%d fresh=%d ready=%d considered=%d restore=%d\n", name,
            w->property("splitOpen").toBool(), w->property("freshWindowSession").toBool(),
            w->property("tabSessionReady").toBool(), panel->property("considered").toBool(),
            panel->property("canRestore").toBool());
  };
  auto press = [&](const char *name, bool expectFailure = false) {
    auto lookup = [&](auto &&self, QQuickItem *node) -> QQuickItem * {
      if (!node->isVisible()) return nullptr;
      if (node->objectName() == name) return node;
      for (auto *child : node->childItems())
        if (auto *hit = self(self, child)) return hit;
      return nullptr;
    };
    auto *button = lookup(lookup, w->contentItem());
    wait([&] { return button && button->isVisible() && button->isEnabled(); }, name);
    QSignalSpy activation(button, SIGNAL(clicked()));
    click(button);
    check(activation.count() == 1, name);
    wait(ready, "profile transaction settled");
    check(js.property("failed").toBool() == expectFailure, "profile transaction outcome");
    trace(name);
  };
  wait(ready, "load existing state");
  trace("initial");
#include "window-profile-live.inc"
  const bool inlineEdit = qgetenv("FOOTER_MODE") == "window-profiles-edit";
  QPointer<QQuickItem> input;
  if (inlineEdit) {
    wait([&] { return v->property("count").toInt() == 80; }, "files for editor");
    QTest::keyClick(w, Qt::Key_Down);
    QTest::keyClick(w, Qt::Key_F2);
    wait([&] { return w->activeFocusItem() && w->activeFocusItem()->objectName() == "newFolderName"; },
         "rename field");
    input = w->activeFocusItem();
    for (char c : QByteArray("pending")) QTest::keyClick(w, c);
    check(input->property("text").toString() == "pending", "typed draft");
  }
  QVariant selection;
  if (qgetenv("FOOTER_MODE") == "window-profiles-job") {
    wait([&] { return v->property("count").toInt() == 80; }, "source folder");
    QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
    auto *view = item("folderView");
    wait([&] { return view->property("selectionCount").toInt() == 80; }, "select sources");
    check(QMetaObject::invokeMethod(view, "selectionSourcesJson", Q_RETURN_ARG(QVariant, selection)),
          "capture live source identity");
  }
  QVariant result;
  check(QMetaObject::invokeMethod(registry, "dispatch", Q_RETURN_ARG(QVariant, result),
                                  Q_ARG(QVariant, QString("windowProfiles"))) && result.toBool(),
        "palette route");
  wait([&] { return ready() && panel->property("opened").toBool(); }, "profile dialog");
  if (inlineEdit) {
    press("windowPreset2");
    auto *apply = panel->findChild<QQuickItem *>("applyWindowProfile");
    check(apply && !apply->isEnabled() && js.property("editing").toBool() &&
          input && input->property("text").toString() == "pending" &&
          !state().property("managed").toBool(), "defer layout during rename");
    QTest::keyClick(w, Qt::Key_Escape);
    wait([&] { return !panel->property("visible").toBool(); }, "close profile dialog");
    check(input && input->isVisible() && input->property("text").toString() == "pending",
          "draft preserved on return");
    input->forceActiveFocus();
    QTest::keyClick(w, Qt::Key_Return);
    wait([&] { return QFile::exists("/work/home/pending"); }, "complete rename");
    fprintf(stderr, "PASS footer profile switch guarded during rename\n");
    qApp->quit();
    return;
  }
#include "window-profile-job.inc"
  if (qgetenv("FOOTER_MODE").contains("-import")) {
    check(!state().property("named").hasProperty("Work"), "local library stays private");
    if (!restart) {
      check(!state().property("managed").toBool(), "clean import environment");
      const auto before = current().toVariant();
      QFile transfer("/work/config/hics-fm/window-profile.json");
      check(transfer.open(QIODevice::ReadOnly), "read exported profile");
      const auto original = QJsonDocument::fromJson(transfer.readAll()).object();
      transfer.close();
      auto write = [&](const QJsonObject &obj) {
        const auto data = QJsonDocument(obj).toJson(QJsonDocument::Compact);
        check(transfer.open(QIODevice::WriteOnly | QIODevice::Truncate) &&
              transfer.write(data) == data.size() && transfer.flush(), "stage import fixture");
        transfer.close();
      };
      auto modified = original;
      modified["version"] = 99;
      write(modified);
      press("importWindowProfile", true);
      check(!js.property("candidate").isObject() && current().toVariant() == before &&
            !js.property("status").toString().isEmpty(), "unknown version rejected");
      modified = original;
      auto keyboard = original["keyboard"].toObject();
      keyboard["bindings"] = QJsonObject{{"newTab", QJsonArray{"Ctrl+W"}}};
      modified["keyboard"] = keyboard;
      write(modified);
      press("importWindowProfile");
      auto *apply = panel->findChild<QQuickItem *>("applyWindowProfile");
      check(apply && !apply->isEnabled() && js.property("problem").toString().contains("Ctrl+W") &&
            current().toVariant() == before, "conflict with default close shortcut blocks import");
      press("keepWindowKeys");
      check(apply->isEnabled() && js.property("problem").toString().isEmpty() &&
            js.property("next").property("keyboard").toVariant() == current().property("keyboard").toVariant(),
            "keeping local keys resolves conflict");
      write(original);
      press("importWindowProfile");
      check(current().toVariant() == before && js.property("candidate").isObject(),
            "import preview leaves clean settings untouched");
      press("applyWindowProfile");
      check(!w->property("splitOpen").toBool(), "import preserves current pane");
    }
    check(current().property("density").toInt() == 2 &&
          current().property("keyboard").property("scheme").toString() == "orthodox",
          "imported settings live and persisted");
    if (restart) {
      check(w->property("splitOpen").toBool(), "imported split on startup");
      press("undoWindowProfile");
      press("applyWindowProfile");
      check(current().property("density").toInt() == 0 &&
            current().property("keyboard").property("scheme").toString() == "default",
            "revert imported profile");
    }
  } else if (restart) {
    check(current().property("density").toInt() == 2 && state().property("named").hasProperty("Work"),
          "preserved current and named profile");
    check(w->property("splitOpen").toBool(), "professional split on next startup");
    press("undoWindowProfile");
    press("applyWindowProfile");
    check(current().property("density").toInt() == 0 && w->property("splitOpen").toBool(),
          "restore previous without closing pane");
  } else {
    check(!state().property("managed").toBool(), "clean profile");
    const auto initial = current().toVariant();
    for (auto *name : {"windowPreset0", "windowPreset1", "windowPreset2"}) {
      press(name);
      auto changes = js.property("changes").property("length").toInt();
      fprintf(stderr, "preset %s changes=%d conflict=%s\n", name, changes, qPrintable(js.property("problem").toString()));
      check(changes > 0 && initial == current().toVariant(), "preview cannot change settings");
      check(w->grabWindow().save(QString("/work/%1.png").arg(name)), "preview capture");
    }
    press("keepWindowDensity");
    check(js.property("next").property("density").toInt() == 0, "keep regular");
    press("keepWindowDensity");
    press("keepWindowKeys");
    check(js.property("next").property("keyboard").property("scheme").toString() == "default",
          "retain keys");
    press("keepWindowKeys");
    press("applyWindowProfile");
    check(current().property("density").toInt() == 1 && prefs->property("density").toInt() == 1,
          "compact live density");
    check(current().property("keyboard").property("scheme").toString() == "orthodox",
          "professional shortcuts");
    check(!w->property("splitOpen").toBool(), "no split in active window");
    press("windowPreset0");
    check(QMetaObject::invokeMethod(prefs, "requestDensity", Q_ARG(int, 2)), "manual touch density");
    wait([&] { return ready() && prefs->property("density").toInt() == 2; }, "manual edit applied");
    press("applyWindowProfile", true);
    check(!js.property("candidate").isObject() && prefs->property("density").toInt() == 2 &&
          !js.property("status").toString().isEmpty(), "stale proposal cannot overwrite manual change");
    QTest::keyClick(w, Qt::Key_Escape);
    wait([&] { return !panel->property("visible").toBool(); }, "close stale preview");
    check(QMetaObject::invokeMethod(registry, "dispatch", Q_RETURN_ARG(QVariant, result),
                                    Q_ARG(QVariant, QString("windowProfiles"))) && result.toBool(),
          "reopen after manual change");
    wait([&] { return ready() && panel->property("opened").toBool() &&
                       current().property("density").toInt() == 2; }, "fresh manual profile");
    check(panel->findChild<QQuickItem *>("windowProfileName")->setProperty("text", "Work"),
          "profile name");
    auto *field = panel->findChild<QQuickItem *>("windowProfileName");
    field->forceActiveFocus();
    QTest::keyClick(w, Qt::Key_Return);
    check(field->setProperty("text", "Next"), "next draft");
    wait(ready, "save profile from keyboard");
    check(field->property("text") == "Next", "save must preserve next draft");
    check(state().property("named").property("Work").toVariant() == current().toVariant(), "named manual profile");
    press("exportWindowProfile");
    press("importWindowProfile");
    check(js.property("candidate").isObject() && js.property("changes").property("length").toInt() == 0,
          "identical imported snapshot");
  }
  fprintf(stderr,"PASS footer window profiles restart=%d\n", int(restart));
  qApp->quit();
  return;
}
