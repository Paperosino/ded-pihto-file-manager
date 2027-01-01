const auto mode = qEnvironmentVariable("EJECT_CASE");
const int count =
    mode == "offline" || mode == "two" || mode == "denied" ? 2 : 1;
auto status = [&] {
  auto label = item("driveRemovalStatus");
  return label ? label->property("text").toString() : QString();
};
wait(
    [&] {
      return idle() && devices().size() == count && item("unmountVolume-0");
    },
    "discovery");
if (mode == "unsupported") {
  if (item("safeEject-0"))
    fail("unsupported action");
  press("unmountVolume-0");
  wait([&] { return idle() && status().startsWith("Volume unmounted"); },
       "unmount only");
} else {
  auto review = [&] {
    press(mode == "offline" ? "unmountVolume-0" : "safeEject-0");
    wait(
        [&] {
          return item("cancelSafeEject") &&
                 item("cancelSafeEject")->hasActiveFocus();
        },
        "safe focus");
    auto list = item("ejectMembers");
    if (!list || list->property("count").toInt() != count)
      fail("affected count");
    for (int i = 0; i < count; ++i) {
      wait(
          [&] {
            QQuickItem *entry = nullptr;
            return QMetaObject::invokeMethod(list, "itemAtIndex",
                                             Q_RETURN_ARG(QQuickItem *, entry),
                                             Q_ARG(int, i)) &&
                   entry && entry->isVisible() &&
                   entry->property("text").toString().startsWith(
                       "Partition " + QString::number(i) + " · ") &&
                   list->mapRectToScene(list->boundingRect())
                       .contains(entry->mapRectToScene(entry->boundingRect()));
          },
          "visible partition");
    }
  };
  review();
  if (!w->grabWindow().save(home + "/../review.png"))
    fail("review frame");
  key(Qt::Key_Escape);
  wait([&] { return !item("cancelSafeEject"); }, "cancel confirmation");
  review();
  press("confirmSafeEject");
  if (mode == "slow") {
    wait([&] { return QFile::exists(home + "/../waiting"); }, "held");
    if (idle() || !status().startsWith("Ejection requested") ||
        !item("safeEject-0") || item("safeEject-0")->isEnabled())
      fail("premature success");
    QFile release(home + "/../release");
    if (!release.open(QIODevice::NewOnly | QIODevice::WriteOnly))
      fail("release");
    release.close();
  }
  wait([&] { return idle(); }, "completed");
  const QString expected = mode == "busy"     ? "busy"
                           : mode == "denied" ? "denied"
                           : mode == "lost"   ? "changed"
                                              : "";
  if (service()->property("failure").toString() != expected)
    fail("result");
  if (expected.isEmpty()) {
    if (!devices().isEmpty() || !status().startsWith("Drive ejected"))
      fail("confirmation");
  } else if (status().contains("Drive ejected"))
    fail("false success");
  if (mode == "busy") {
    wait([&] { return item("removalWork") && item("retryDriveRemoval") &&
                      item("releaseDrivePreviews"); }, "busy actions");
    const auto holder = qEnvironmentVariable("EJECT_HOLDER");
    auto holderText = [&] { return item("driveHolders")->property("text").toString(); };
    wait([&] { const auto state = service()->property("holderState").toString();
               return state == "done" || state == "limited"; }, "checking holder");
    wait([&] { return !holder.isEmpty() && item("driveHolders") &&
                      holderText().contains(holder); }, "real holder name and PID");
    if (holderText().contains("sentinel") || holderText().contains(home))
      fail("holder privacy");
    if (!item("removalWork")->property("text").toString().startsWith("No active transfers") ||
        !w->grabWindow().save(home + "/../busy.png"))
      fail("busy work");
    press("releaseDrivePreviews");
    wait([&] { return !item("sidePreviewPanel") && !item("releaseDrivePreviews"); },
         "preview released");
    press("retryDriveRemoval");
    wait([&] { return item("cancelSafeEject") && item("cancelSafeEject")->hasActiveFocus(); },
         "retry consent");
    press("confirmSafeEject");
    wait([&] { return idle() && devices().isEmpty() && status().startsWith("Drive ejected")
                      && !item("retryDriveRemoval"); }, "retry confirmed");
    if (item("driveHolders") || !service()->property("holders").toString().isEmpty())
      fail("stale holder");
  }
  if (mode == "denied" &&
      (!devices().at(0).toObject()["uri"].toString().isEmpty() ||
       devices().at(1).toObject()["uri"].toString().isEmpty()))
    fail("partial state");
}
fprintf(stderr, "PASS safe removal\n");
qApp->quit();
return;
