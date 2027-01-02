// REQ-KBD-001. Drive the application window only. Read back controls after
// every toggle because AclEditorDialog replaces the Repeater's draft entries.
#include <QGuiApplication>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
#include <cstdio>
#include <cstdlib>
#include <sys/xattr.h>

static QQuickItem *visible(QQuickItem *root, const QString &name) {
  if (!root || !root->isVisible())
    return nullptr;
  if (root->objectName() == name)
    return root;
  for (auto *child : root->childItems())
    if (auto *match = visible(child, name))
      return match;
  return nullptr;
}

static void exercise(QQuickWindow *window, QQuickItem *view, QObject *model) {
  const auto stage = qgetenv("ACL_STAGE");
  auto object = [&](const QString &name) {
    return window->findChild<QObject *>(name);
  };
  auto item = [&](const QString &name) {
    return visible(window->contentItem(), name);
  };
  auto opened = [&](const QString &name) {
    auto *dialog = object(name);
    return dialog && dialog->property("opened").toBool();
  };
  auto fail = [&](const QString &step) {
    auto *meta = object("propertiesModel");
    auto *focus = window->activeFocusItem();
    fprintf(stderr, "FAIL ACL keys %s step=%s focus=%s error=%s\n",
            stage.constData(), qPrintable(step),
            focus ? qPrintable(focus->objectName()) : "-",
            meta ? qPrintable(meta->property("aclError").toString()) : "-");
    std::fflush(stderr);
    std::_Exit(EXIT_FAILURE);
  };
  auto wait = [&](auto condition, const QString &step) {
    if (!QTest::qWaitFor(condition, 8000))
      fail(step);
  };
  auto key = [&](Qt::Key code, Qt::KeyboardModifiers mods = Qt::NoModifier) {
    QTest::keyClick(window, code, mods);
  };
  auto press = [&](const QString &name) {
    wait(
        [&] {
          auto *target = item(name);
          return target && target->isEnabled();
        },
        "enabled " + name);
    for (int i = 0; i < 96; ++i) {
      auto *focus = window->activeFocusItem();
      if (focus && focus == item(name) && focus->isEnabled()) {
        key(Qt::Key_Space);
        return;
      }
      key(Qt::Key_Tab);
    }
    fail("tab traversal " + name);
  };
  const auto fixture = qgetenv("HOME") + "/fixture";
  auto rawAcl = [&] {
    char bytes[256];
    const auto size = lgetxattr(fixture.constData(), "system.posix_acl_access",
                                bytes, sizeof(bytes));
    if (size <= 0)
      fail("read access ACL");
    return QByteArray(bytes, size);
  };
  auto mask = [&](int expected, const QString &effective) {
    wait(
        [&] {
          for (int bit : {4, 2, 1}) {
            auto *control = item("aclBit3-" + QString::number(bit));
            if (!control ||
                control->property("rowLabel").toString() != "Mask" ||
                control->property("value").toInt() != bit ||
                control->property("checked").toBool() != bool(expected & bit))
              return false;
          }
          // Named user has rwx, so its Effective label must equal the mask.
          auto *named = item("aclBit1-4");
          if (!named || !named->parentItem())
            return false;
          for (auto *child : named->parentItem()->childItems())
            if (child->isVisible() &&
                child->property("text").toString() == effective + " · " +
                    (expected == 5 ? "Read and execute" : expected == 1 ? "Execute" :
                     expected == 3 ? "Write and execute" : "Write"))
              return true;
          return false;
        },
        "mask and effective " + effective);
  };
  auto loaded = [&](int mode) {
    auto *meta = object("propertiesModel");
    return meta && !meta->property("busy").toBool() &&
           !meta->property("aclSaving").toBool() &&
           meta->property("aclAvailable").toBool() &&
           meta->property("aclError").toString().isEmpty() &&
           (meta->property("mode").toInt() & 0777) == mode;
  };
  if (stage != "edit" && stage != "reopen")
    fail("unknown stage");
  const auto before = rawAcl();
  wait(
      [&] {
        return view->hasActiveFocus() && !model->property("busy").toBool() &&
               model->property("totalCount").toInt() == 1;
      },
      "folder");
  key(Qt::Key_Home);
  wait([&] { return view->property("selectionCount").toInt() == 1; },
       "selection");
  key(Qt::Key_Return, Qt::AltModifier);
  wait(
      [&] {
        return opened("propertiesDialog") &&
               loaded(stage == "edit" ? 0650 : 0620);
      },
      "properties");
  press("propertiesTab1");
  press("editAclButton");
  wait([&] { return opened("aclEditor"); }, "access editor");
  if (stage == "edit") {
    mask(5, "r-x");
    press("aclBit3-4");
    mask(1, "--x");
    press("aclBit3-2");
    mask(3, "-wx");
    press("aclBit3-1");
    mask(2, "-w-");
    if (rawAcl() != before)
      fail("draft wrote ACL before apply");
    press("aclApplyButton");
  } else {
    mask(2, "-w-");
    key(Qt::Key_Escape);
  }
  wait(
      [&] {
        return !opened("aclEditor") && opened("propertiesDialog") &&
               loaded(0620);
      },
      "return to properties");
  if ((rawAcl() != before) != (stage == "edit"))
    fail("unexpected ACL change");
  key(Qt::Key_Escape);
  wait([&] { return !opened("propertiesDialog") && view->hasActiveFocus(); },
       "return to folder");
  fprintf(stderr, "PASS ACL keys %s\n", stage.constData());
  qApp->quit();
}

static void setup() {
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    for (auto *surface : QGuiApplication::allWindows()) {
      auto *window = qobject_cast<QQuickWindow *>(surface);
      if (!window || !window->isExposed())
        continue;
      auto *view = window->findChild<QQuickItem *>("folderView");
      auto *model = window->findChild<QObject *>("folderModel");
      if (view && model && view->hasActiveFocus()) {
        timer->stop();
        exercise(window, view, model);
        return;
      }
    }
  });
  timer->start(100);
}
Q_COREAPP_STARTUP_FUNCTION(setup)
