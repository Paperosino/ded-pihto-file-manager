#include "../choose-folder.hpp"
#include <QAbstractItemModel>
#include <QClipboard>
#include <QDir>
#include <QGuiApplication>
#include <QJSValue>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
#include <sys/stat.h>

#include <QInputMethodEvent>
static void probe(QQuickWindow *w, QQuickItem *) {
  auto item = [&](const char *id) { return w->findChild<QQuickItem *>(id); };
  auto *dialog = w->findChild<QObject *>("copyDialog");
  auto *job = w->findChild<QObject *>("copyJob");
  if (!dialog || !job)
    qFatal("missing copy controls");
  auto check = [&](bool ok, const char *reason) {
    if (ok)
      return;
    auto *path = item("copyDestinationPath");
    qWarning() << reason << (path ? path->property("text") : QVariant())
               << dialog->property("conflictsLeft")
               << job->property("conflictExceptions")
               << dialog->property("decisionNotice")
               << dialog->property("visible") << w->activeFocusItem();
    w->grabWindow().save("/work/failure.png");
    std::exit(1);
  };
  auto press = [&](const char *id) {
    auto *i = item(id);
    check(i &&
              QTest::qWaitFor([&] { return i->isVisible() && i->isEnabled(); }),
          id);
    i->forceActiveFocus();
    QTest::keyClick(w, Qt::Key_Space);
  };
  auto mode = qgetenv("SHORTCUT_MODE");
  auto *places = w->findChild<QObject *>("placesModel");
  QString left = "file:///work/left/same", right = "file:///work/right/same";
  check(places && QTest::qWaitFor([&] {
          return places->property("ready").toBool() &&
                 !places->property("busy").toBool();
        }),
        "places");
  check(QMetaObject::invokeMethod(places, "addBookmark", Q_ARG(QString, left),
                                  Q_ARG(QString, QString("Left"))),
        "bookmark");
  check(QTest::qWaitFor([&] {
          return places->property("entries").toString().contains(left);
        }),
        "saved");
  check(QMetaObject::invokeMethod(w, "middleTab", Q_ARG(QVariant, right),
                                  Q_ARG(QVariant, true)),
        "tab");
  if (mode == "panel") {
    check(QMetaObject::invokeMethod(w, "toggleSplit"), "split");
    check(QTest::qWaitFor([&] {
            auto *model =
                w->findChild<QAbstractItemModel *>("folderModelSecondary");
            return model && model->rowCount() == 2 &&
                   !model->property("busy").toBool() &&
                   w->property("secondaryActive").toBool() &&
                   !dialog->property("peerLocation").toString().isEmpty();
          }),
          "peer");
  }
  QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
  auto *command = item("copyToButton");
  check(command && QTest::qWaitFor([&] { return command->isEnabled(); }),
        "copy command available");
  if (command->isVisible()) {
    press("copyToButton");
  } else {
    press("toolbarMore");
    auto *menu = w->findChild<QObject *>("toolbarMoreMenu");
    check(menu && QTest::qWaitFor(
                      [&] { return menu->property("opened").toBool(); }),
          "overflow opened");
    auto selected = [&] {
      auto *list = menu->property("contentItem").value<QQuickItem *>();
      auto *row = list ? list->property("currentItem").value<QQuickItem *>()
                       : nullptr;
      return row && row->property("text") == command->property("text");
    };
    for (int i = 0; i <= menu->property("count").toInt() && !selected(); ++i)
      QTest::keyClick(w, Qt::Key_Down);
    check(selected(), "copy command reachable in overflow");
    QTest::keyClick(w, Qt::Key_Return);
  }
  check(chooseFolder(w, nullptr, "/work", "copyTo"), "initial destination");
  auto *field = item("copyDestinationPath");
  check(field, "loaded copy destination");
  check(QTest::qWaitFor([&] { return dialog->property("opened").toBool(); }),
        "opened");
  press("copyDestinations");
  auto display = [](const QString &uri) {
    auto parts = QUrl(uri).toLocalFile().split('/');
    for (auto &part : parts)
      if (!part.isEmpty())
        part = QChar(0x2068) + part + QChar(0x2069);
    return QChar(0x2066) + parts.join('/') + QChar(0x2069);
  };
  auto showsPath = [&](QQuickItem *button, const QString &uri) {
    const auto text = button->property("text").toString();
    return text.section('\n', -1) == display(uri) &&
           !text.contains("file://");
  };
  auto shortcut = [&](QString uri) {
    for (auto *i : w->contentItem()->findChildren<QQuickItem *>("copyShortcut"))
      if (i->isVisible() && showsPath(i, uri))
        return i;
    return (QQuickItem *)nullptr;
  };
  auto *button = item("copyDestinations");
  auto find = [&](QString uri) {
    for (auto *i : button->parentItem()->childItems())
      if (i->objectName() == "copyShortcut" && i->isVisible() &&
          showsPath(i, uri))
        return i;
    return shortcut(uri);
  };
  check(QTest::qWaitFor([&] { return find(left) && find(right); }), "choices");
  w->grabWindow().save("/work/options.png");
  check(find(left)->property("text").toString().startsWith("Left"),
        "bookmark name");
  QString chosen = mode == "bookmark" ? left
                   : mode == "panel"  ? "file:///work/home"
                                      : right;
  auto *choice = find(chosen);
  check(choice &&
            (mode != "panel" || choice->property("symbol") == "view_column"),
        "origin");
  choice->forceActiveFocus();
  QTest::keyClick(w, Qt::Key_Space);
  auto valid = [&] {
    auto *label = item("copyPickedPath");
    return label && label->isVisible() && label->property("text") == display(chosen) &&
           dialog->property("pickedUri") == chosen &&
           field->property("text") == QUrl(chosen).toLocalFile() &&
           field->property("labelText") == QUrl(chosen).toLocalFile() &&
           dialog->property("conflictsLeft").toInt() == (mode == "bookmark" ? 0
                                                         : mode == "panel"
                                                             ? 2
                                                             : 1) &&
           item("copyStart")->isEnabled();
  };
  check(QTest::qWaitFor(valid), "preview");
  if (mode == "tab") {
    check(QMetaObject::invokeMethod(w, "arrangeTabs",
                                    Q_ARG(QVariant, QString("close")),
                                    Q_ARG(QVariant, 1), Q_ARG(QVariant, -1)),
          "close tab");
    check(QTest::qWaitFor([&] {
            return w->property("tabLocations")
                       .value<QJSValue>()
                       .property("length")
                       .toInt() == 1;
          }),
          "closed");
    check(valid(), "retained");
  }
  check(!job->property("busy").toBool() &&
            !QFile::exists("/work/right/same/b.txt") &&
            QDir("/work/left/same").entryList(QDir::Files).isEmpty(),
        "no auto-copy");
  w->grabWindow().save("/work/preview.png");
  if (mode != "panel") {
    press("copyStart");
    QString dir = QUrl(chosen).toLocalFile();
    check(QTest::qWaitFor([&] {
            return !job->property("busy").toBool() &&
                   QFile::exists(dir + "/b.txt");
          }),
          "copy");
    QFile other("/work/right/same/a.txt"), copy(dir + "/b.txt");
    check(
        other.open(QIODevice::ReadOnly) && other.readAll() == "original" &&
            copy.open(QIODevice::ReadOnly) && copy.readAll() == "b" &&
            !QFile::exists(QUrl(chosen == right ? left : right).toLocalFile() +
                           "/b.txt"),
        "disk");
  }
  fprintf(stderr, "PASS copy shortcuts %s\n", mode.constData());
  qApp->quit();
}
static void setup() {
  qunsetenv("LD_PRELOAD");
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    for (auto *window : QGuiApplication::allWindows()) {
      auto *w = qobject_cast<QQuickWindow *>(window);
      auto *view = w ? w->findChild<QQuickItem *>("folderView") : nullptr;
      auto *folder =
          w ? w->findChild<QAbstractItemModel *>("folderModel") : nullptr;
      if (!folder || folder->property("busy").toBool() ||
          folder->property("sorting").toBool() ||
          folder->property("refreshing").toBool() ||
          folder->rowCount() !=
              QDir("/work/home").entryList({"*.txt"}, QDir::Files).size())
        continue;
      if (view && w->isVisible() && view->hasActiveFocus()) {
        timer->stop();
        probe(w, view);
        return;
      }
    }
  });
  timer->start(50);
}
Q_COREAPP_STARTUP_FUNCTION(setup)
