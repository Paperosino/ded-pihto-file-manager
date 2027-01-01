  if (qgetenv("FOOTER_MODE") == "window-profiles-job") {
    auto *job = w->findChild<QObject *>("copyJob");
    check(job && QDir().mkdir("/work/profile-output"),
          "isolated copy job");
    auto read = [](const QString &path) {
      QFile file(path);
      check(file.open(QIODevice::ReadOnly), "read fixture");
      return file.readAll();
    };
    const auto sources = selection.toString();
    const auto rows = QDir("/work/home").entryList(QDir::Files);
    check(rows.size() == 80 && !sources.contains("\"identity\":null"), "identity snapshots");
    const QString target("/work/profile-output");
    auto paused = [&] {
      const auto report = QJsonDocument::fromJson(job->property("snapshot").toByteArray()).object();
      return job->property("busy").toBool() && report["pauseStatus"] == "paused";
    };
    check(QMetaObject::invokeMethod(job, "start", Q_ARG(QString, sources), Q_ARG(QString, target),
                                    Q_ARG(bool, false), Q_ARG(bool, false)) &&
          QMetaObject::invokeMethod(job, "requestPause", Q_ARG(bool, true)), "start and pause transfer");
    wait(paused, "copy acknowledged pause");
    press("windowPreset2");
    const auto old = state().toVariant();
    const QString config("/work/config/hics-fm");
    const auto bytes = read(config + "/config.toml");
    const auto rights = QFile::permissions(config);
    check(QFile::setPermissions(config, QFile::ReadOwner | QFile::ExeOwner), "deny configuration writes");
    press("applyWindowProfile", true);
    check(QFile::setPermissions(config, rights), "restore configuration writes");
    check(paused() && state().toVariant() == old && !js.property("status").toString().isEmpty() &&
          prefs->property("density").toInt() == 0 && read(config + "/config.toml") == bytes,
          "failed transaction preserves settings and paused job");
    press("applyWindowProfile");
    check(paused() && prefs->property("density").toInt() == 1, "retry preserves paused transfer");
    check(QMetaObject::invokeMethod(job, "requestPause", Q_ARG(bool, false)), "resume transfer");
    wait([&] { return !job->property("busy").toBool(); }, "copy completion");
    fprintf(stderr, "copy result %.900s\n", job->property("snapshot").toByteArray().constData());
    check(QDir(target).entryList(QDir::Files).size() == rows.size(), "all files copied");
    for (int i = 0; i < rows.size(); ++i) {
      const auto suffix = "/" + rows.at(i);
      check(read(target + suffix) == read("/work/home" + suffix), "copy bytes after retry");
    }
    check(item("folderView")->property("selectionCount").toInt() == 80, "retained selection");
    fprintf(stderr, "PASS footer profile write denial, retry, pause and 80 files\n");
    qApp->quit();
    return;
  }
