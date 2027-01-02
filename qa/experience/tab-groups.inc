// G08. Two individual closes followed by a group, with history in the group.
{
  auto reopen = [&] { key(Qt::Key_T, Qt::ControlModifier | Qt::ShiftModifier); };
  int index = 1;
  QString previous;
  for (QString name : QStringList{"Ёж", "50%", "#", "😀"}) {
    key(Qt::Key_T);
    ++index;
    check(index, previous.isEmpty() ? "/work/home" : "/work/home/" + previous,
          previous.isEmpty() ? "Home" : previous);
    if (index == 3) {
      go("Мои фото");
      check(index, "/work/home/Мои фото", "Мои фото");
    }
    go(name);
    check(index, "/work/home/" + name, name);
    previous = name;
  }
  auto order = [&] { return eval("JSON.stringify(window.tabLocations)"); };
  const auto original = order();
  key(Qt::Key_W);
  check(4, "/work/home/#", "#");
  key(Qt::Key_W);
  check(3, "/work/home/50%", "50%");
  eval("window.arrangeTabs('right',1)");
  check(1, "/work/home", "Home");
  if (count() != 2 || eval("reopenGroup.visible && reopenGroup.entries===2") != "true")
    std::exit(1);
  reopen();
  check(3, "/work/home/50%", "50%");
  key(Qt::Key_Left, Qt::AltModifier);
  check(3, "/work/home/Мои фото", "Мои фото");
  key(Qt::Key_Right, Qt::AltModifier);
  check(3, "/work/home/50%", "50%");
  reopen();
  check(4, "/work/home/#", "#");
  reopen();
  check(5, "/work/home/😀", "😀");
  if (order() != original)
    std::exit(1);
  eval("window.arrangeTabs('right',1)");
  check(1, "/work/home", "Home");

  // Simulate a vanished mount in the isolated fixture. No remote login route.
  const QString mount = "/work/home/gvfs/sftp:host=offline";
  if (!eval("primaryFolder.canonicalLocation('sftp://user:secret@nas/')").isEmpty())
    std::exit(1);
  key(Qt::Key_T);
  check(2, "/work/home", "Home");
  go("gvfs/sftp:host=offline");
  check(2, mount, "sftp:host=offline");
  key(Qt::Key_W);
  check(1, "/work/home", "Home");
  if (!QDir().rename(mount, mount + ".offline"))
    std::exit(1);
  reopen();
  wait([&] {
    return count() == 3 && view->property("activeLocation") == mount &&
           !model->property("busy").toBool() && !model->property("refreshing").toBool() &&
           model->property("listingFailure") == "missing" &&
           !w->property("anyModalOpen").toBool();
  }, "offline mount without login");
  key(Qt::Key_W);
  check(1, "/work/home", "Home");
  fprintf(stderr, "PASS grouped reopen order focus history offline\n");
}
