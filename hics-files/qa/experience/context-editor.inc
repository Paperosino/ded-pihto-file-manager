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
  const bool editing = qgetenv("FOOTER_MODE") == "context-edit";
  if (editing) {
    open();
    require(w->grabWindow().save("/work/edit.png"), "editor frame");
    for (int n = 0; n < 4; ++n) {
      require(editor->property("page").toInt() == n, "page");
      if (n == 0)
        click(find("contextToggle-paste"));
      if (n == 1) {
        click(find("contextToggle-copy"));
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
    require(!profile[key].toArray().isEmpty(), key);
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
    QStringList ids;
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
    read(read, menu, "");
    fprintf(stderr, "mode=%d %s\n", mode, qPrintable(ids.join(",")));
    if (editing)
      require(ids == previews[mode], "live menu differs from preview");
    require(!ids.contains("more/extension.absent"), "disabled provider");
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
                  ids.contains("cut") && !ids.contains("pasteInto"),
              "mixed");
    QTest::keyClick(w, Qt::Key_Escape);
    require(
        QTest::qWaitFor([&] { return !menu->property("visible").toBool(); }),
        "close");
    frame();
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
