if (qgetenv("FOOTER_MODE").startsWith("context-")) {
  w->resize(1366, 760);
  frame();
  auto *editor = w->findChild<QObject *>("contextEditor");
  auto *registry = w->findChild<QObject *>("actionRegistry");
  auto *strip = item("actionToolbar");
  auto *select = item("selectionButton");
  auto *viewButton = item("viewButton");
  auto *copy = item("copyFilesButton");
  auto *model = w->findChild<QObject *>("folderModel");
  auto require = [&](bool ok, const char *why) {
    if (!ok) {
      w->grabWindow().save("/work/failure.png");
      qWarning() << why << rect(strip) << rect(select) << rect(viewButton)
                 << rect(copy);
    }
    check(ok, why);
  };
  require(editor && registry && model, "toolbar objects");
  auto saved = [&] {
    QString encoded;
    require(QMetaObject::invokeMethod(model, "contextMenuProfile",
                                      Q_RETURN_ARG(QString, encoded)),
            "profile read");
    return QJsonDocument::fromJson(encoded.toUtf8()).object();
  };
  auto open = [&] {
    QVariant result;
    require(QMetaObject::invokeMethod(
                registry, "dispatch", Q_RETURN_ARG(QVariant, result),
                Q_ARG(QVariant, QString("editContextMenus"))) &&
                result.toBool(),
            "registry route");
    require(
        QTest::qWaitFor([&] { return editor->property("opened").toBool(); }),
        "editor opened");
    frame();
  };
  auto apply = [&] {
    click(item("contextApply"));
    require(
        QTest::qWaitFor([&] { return !editor->property("visible").toBool(); }),
        "apply");
    frame();
  };
  auto find = [&](const QString &name) {
    auto walk = [&](auto &&self, QQuickItem *node) -> QQuickItem * {
      if (node->objectName() == name)
        return node;
      for (auto *child : node->childItems())
        if (auto *result = self(self, child))
          return result;
      return nullptr;
    };
    auto *row = walk(walk, item("contextRows"));
    require(row && row->isVisible() &&
                rect(item("contextRows")).contains(rect(row).center()),
            qPrintable(name));
    return row;
  };
  auto *view = item("folderView");
  auto *engine = qmlEngine(view);
  require(QTest::qWaitFor([&] {
            return model->property("count").toInt() == 81 &&
                   !model->property("busy").toBool();
          }),
          "fixture");
  std::array<QStringList, 4> previews;
  const bool defaults = qgetenv("FOOTER_MODE") == "context-default";
  const bool editing = qgetenv("FOOTER_MODE") == "context-edit";
  if (editing) {
    open();
    require(w->grabWindow().save("/work/edit.png"), "editor frame");
    for (int n = 0; n < 4; ++n) {
      require(editor->property("page").toInt() == n, "page");
      if (n == 0)
        click(find("contextToggle-paste"));
      if (n == 1) {
        auto draft = [&] { return engine->newQObject(editor).property("draft").toVariant(); };
        const auto before = draft();
        click(find("contextToggle-copy"));
        require(draft() != before, "change second context");
        click(item("contextReset"));
        require(draft() == before, "reset this context without losing first edit");
        click(find("contextToggle-copy"));
        // File actions -> Selection -> More -> Top level
        for (int step=0; step<3; ++step) click(find("contextGroup-openWith"));
        click(find("contextDown-open"));
        click(find("contextGroup-cut"));
      }
      if (n == 2)
        click(find("contextToggle-cut"));
      if (n == 3)
        click(find("contextToggle-paste"));
      click(item("contextPreview"));
      require(editor->property("preview").toBool(), "preview");
      auto displayed = engine->newQObject(editor).property("shown");
      for (int i = 0; i < displayed.property("length").toInt(); i++) {
        auto value = displayed.property(i);
        if (!value.property("id").isString())
          continue;
        auto group = value.property("group").toString();
        if (group == "paste")
          group = "pasteAs";
        previews[n] << (group.isEmpty() ? QString() : group + "/") +
                           value.property("id").toString();
      }
      require(!previews[n].isEmpty(), "empty preview");
      require(w->grabWindow().save(QString("/work/preview%1.png").arg(n)),
              "preview frame");
      click(item("contextPreview"));
      if (n != 3)
        click(item("contextNext"));
    }
    apply();
  }
  auto profile = saved();
  for (auto key : {"background", "file", "folder", "mixed"})
    require(profile[key].toArray().isEmpty() == defaults, key);
  auto selectRow = [&](int row, int mods) {
    require(QMetaObject::invokeMethod(model, "selectRow", Q_ARG(int, row),
                                      Q_ARG(int, mods)),
            "select");
  };
  bool firstDir = false;
  require(QMetaObject::invokeMethod(model, "isDirectoryRow",
                                    Q_RETURN_ARG(bool, firstDir),
                                    Q_ARG(int, 0)) &&
              firstDir,
          "folder first");
  // Park the pointer outside the cascade so it cannot open a submenu.
  QTest::mouseMove(w, QPoint(3, 3));
  frame();
  QStringList ids, expected[4];
    auto read = [&](auto &&self, QObject *obj, QString prefix) -> void {
      auto js = engine->newQObject(obj);
      int count = obj->property("count").toInt();
      fprintf(stderr, "reading %s %s count=%d\n",
              obj->metaObject()->className(), qPrintable(prefix), count);
      require(count > 0, "empty group");
      for (int n = 0; n < count; ++n) {
        auto *sub = js.property("menuAt").callWithInstance(js, {n}).toQObject();
        auto *entry =
            js.property("itemAt").callWithInstance(js, {n}).toQObject();
        require(entry, "entry");
        if (sub)
          self(self, sub, sub->property("actionId").toString() + "/");
        else
          ids << prefix + entry->property("actionId").toString();
      }
    };
  for (int mode : {0, 1, 2, 3, 1}) {
    int row = mode == 0 ? -1 : mode == 2 ? 0 : 1;
    if (row >= 0)
      selectRow(row, 0);
    if (mode == 3)
      selectRow(0,
                1); // FolderModel toggle bit, see FileView.selectionModifiers
    if (mode == 3)
      require(model->property("selectedCount").toInt() == 2,
              "mixed selection fixture");
    frame();
    auto owner = engine->newQObject(view);
    auto ret = owner.property("showContext")
                   .callWithInstance(owner, {row, true, 100, 100});
    if (ret.isError())
      fprintf(stderr, "%s\n", qPrintable(ret.toString()));
    require(!ret.isError(), "showContext");
    QObject *menu = nullptr;
    require(QTest::qWaitFor([&] {
              for (auto *m : w->findChildren<QObject *>(
                       mode == 0 ? "backgroundContextMenu" : "fileContextMenu"))
                if (m->property("opened").toBool()) {
                  menu = m;
                  return true;
                }
              return false;
            }),
            "context opened");
    frame();
    ids.clear();
    read(read, menu, "");
    expected[mode] = ids;
    fprintf(stderr, "mode=%d %s\n", mode, qPrintable(ids.join(",")));
    if (editing)
      require(ids == previews[mode], "live menu differs from preview");
    require(!ids.contains("more/extension.absent"), "disabled provider");
    if (defaults) {
      auto count = menu->property("count").toInt();
      require(count <= (mode == 2 ? 10 : 9), "short default menu");
      require(ids.contains("pasteAs/pasteCopy") && ids.contains("pasteAs/pasteMove") &&
              ids.contains("pasteAs/pasteLink"), "grouped paste operations");
      if (mode == 0)
        require(ids.contains("paste") && ids.contains("newFolder") && ids.contains("newFile"), "create");
      else
        require(ids.contains("rename") && ids.contains("trash") &&
                ids.contains("transfer/deletePermanent") && ids.contains("properties"), "safe actions");
      if (mode == 1) require(ids.contains("open") && ids.contains("transfer/sendTo") &&
                             ids.contains("transfer/openWith"), "open and send");
      if (mode == 2) require(ids.contains("openTab") && ids.contains("openOtherPane") &&
                             ids.contains("pasteInto"), "folder routes");
      if (mode == 3) require(ids.contains("groupSelection") &&
          item("copyFilesAction")->property("text").toString().contains("2"), "selection count");
      require(w->grabWindow().save(QString("/work/default-%1.png").arg(mode)), "default menu frame");
    } else {
    if (mode == 0)
      require(!ids.contains("paste") && ids.contains("newFile"), "background");
    if (mode == 1)
      require(ids.value(0) == "openWith" && ids.value(1) == "open" &&
                  !ids.contains("copy") && ids.contains("pasteAs/cut") &&
                  ids.contains("transfer/copyPath") && ids.contains("transfer/copyUri"),
              "file");
    if (mode == 2)
      require(ids.contains("pasteInto") && !ids.contains("cut") &&
                  ids.contains("copy"),
              "folder");
    if (mode == 3)
      require(!ids.contains("paste") && ids.contains("copy") &&
                  ids.contains("transfer/cut") && !ids.contains("pasteInto"),
              "mixed");
    }
    if (defaults && mode == 0)
      QTest::mouseClick(w, Qt::LeftButton, Qt::NoModifier, QPoint(3,3));
    else
      QTest::keyClick(w, Qt::Key_Escape);
    require(
        QTest::qWaitFor([&] { return !menu->property("visible").toBool(); }),
        "close");
    frame();
  }
  view->forceActiveFocus();
  QTest::keyClick(w, Qt::Key_4, Qt::ControlModifier);
  auto treeView = [&] { return view->findChild<QQuickItem *>("treeViewport"); };
  require(QTest::qWaitFor([&] {
    return treeView() && treeView()->property("interactionEnabled").toBool() &&
           treeView()->property("count").toInt() > 2;
  }), "tree ready");
  auto tree = engine->newQObject(treeView());
  for (int mode : {1, 2, 3, 1}) {
    int row = mode == 2 ? 0 : 1;
    auto choose = tree.property("choose");
    choose.callWithInstance(tree, {row, 0, false});
    if (mode == 3)
      choose.callWithInstance(tree, {0, int(Qt::ControlModifier), false});
    frame();
    tree.property("requestContext").callWithInstance(tree, {row, 420, 200});
    QObject *popup = nullptr;
    require(QTest::qWaitFor([&] {
      for (auto *m : w->findChildren<QObject *>("treeContextMenu"))
        if (m->property("opened").toBool()) {
          popup = m;
          return true;
        }
      return false;
    }), "tree popup");
    ids.clear();
    read(read, popup, "");
    fprintf(stderr, "tree mode=%d %s\n", mode, qPrintable(ids.join(",")));
    require(ids.removeAll("quickView") == 1, "unique tree preview");
    auto common = expected[mode];
    for (auto name : {"sendTo", "pasteInto", "groupSelection", "newFolder"})
      common.removeIf([&](QString id) { return id.section('/', -1) == name; });
    require(ids == common, "common actions in identical order");
    QTest::keyClick(w, Qt::Key_Escape);
    require(QTest::qWaitFor([&] { return !popup->property("visible").toBool(); }),
            "close tree popup");
  }
  view->forceActiveFocus();
  QTest::keyClick(w, Qt::Key_2, Qt::ControlModifier);
  require(QTest::qWaitFor([&] {
    return view->property("mode").toString() == "list" && !view->property("switching").toBool();
  }), "list restored");
  frame();
  if (defaults) {
    auto tabs = [&] { return w->property("tabLocations").value<QJSValue>().toVariant().toList(); };
    const auto initial = tabs().size();
    for (QString action : {"openTab","openOtherPane"}) {
      selectRow(0,0);
      frame();
      auto owner = engine->newQObject(view);
      owner.property("showContext").callWithInstance(owner, {0,true,120,100});
      QObject *menu = nullptr;
      require(QTest::qWaitFor([&] {
        for (auto *m : w->findChildren<QObject *>("fileContextMenu"))
          if (m->property("opened").toBool()) {
            menu = m;
            return true;
          }
        return false;
      }), "folder open");
      frame();
      auto js = engine->newQObject(menu);
      QQuickItem *hit = nullptr;
      for (int n=0; n<menu->property("count").toInt(); ++n) {
        auto *entry = js.property("itemAt").callWithInstance(js, {n}).toQObject();
        if (entry && entry->property("actionId").toString() == action)
          hit = qobject_cast<QQuickItem *>(entry);
      }
      require(hit && hit->isEnabled() && hit->isVisible(), "folder command");
      QSignalSpy triggered(hit, SIGNAL(triggered()));
      click(hit);
      require(triggered.count() == 1, "folder action triggered once");
      if (action == "openTab")
        require(QTest::qWaitFor([&] {return tabs().size() == initial+1 &&
            tabs().last().toString().endsWith("/folder");}), "correct tab");
      else
        require(QTest::qWaitFor([&] {
          auto *other = w->property("otherFileView").value<QObject *>();
          return other && other->property("activeLocation").toString().endsWith("/folder");
        }), "correct opposite folder");
    }
    fprintf(stderr,"PASS footer context-default\n");
    qApp->quit();
    return;
  }
  view->forceActiveFocus();
  QTest::keyClick(w, Qt::Key_P, Qt::ControlModifier | Qt::ShiftModifier);
  auto *palette = w->findChild<QObject *>("commandPalette");
  require(palette && QTest::qWaitFor(
                         [&] { return palette->property("opened").toBool(); }),
          "palette");
  auto matches = engine->newQObject(palette).property("matches");
  bool copyFound = false;
  for (int n = 0; n < matches.property("length").toInt(); ++n)
    copyFound |=
        matches.property(n).property("item").property("code").toString() ==
        "copy";
  require(copyFound, "hidden copy still in palette");
  if (editing) {
    // Persist a previous contribution whose provider is absent on restart.
    auto file = profile["file"].toArray();
    file.append(QJsonObject{
        {"id", "extension.absent"}, {"group", "more"}, {"hidden", false}});
    profile["file"] = file;
    QString payload = QString::fromUtf8(
        QJsonDocument(profile).toJson(QJsonDocument::Compact));
    bool ok = false;
    require(QMetaObject::invokeMethod(model, "saveContextMenuProfile",
                                      Q_RETURN_ARG(bool, ok),
                                      Q_ARG(QString, payload)) &&
                ok,
            "previous extension");
  } else {
    require(profile["file"].toArray().last().toObject()["id"] ==
                "extension.absent",
            "missing provider fixture");
  }
  fprintf(stderr, "PASS footer %s\n", qgetenv("FOOTER_MODE").constData());
  qApp->quit();
  return;
}
