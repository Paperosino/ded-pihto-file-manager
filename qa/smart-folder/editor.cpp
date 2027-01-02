#include "../choose-folder.hpp"
#include <QGuiApplication>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QQuickItem>
#include <QQuickWindow>
#include <QSignalSpy>
#include <QTest>
#include <QTimer>

static QQuickItem *find(QQuickItem *root, const QString &name) {
  if (!root || !root->isVisible())
    return nullptr;
  if (root->objectName() == name)
    return root;
  for (auto *child : root->childItems())
    if (auto *item = find(child, name))
      return item;
  return nullptr;
}

static void exercise(QQuickWindow *w) {
  const auto d = qEnvironmentVariable("D");
  const bool create = qEnvironmentVariable("STEP") == "create";
  auto get = [&](QString name) { return find(w->contentItem(), name); };
  auto wait = [&](auto fn, QString name) {
    if (!QTest::qWaitFor(fn, 7000)) {
      w->grabWindow().save(d + "/failure.png");
      fprintf(stderr, "FAIL editor %s\n", qPrintable(name));
      std::exit(1);
    }
  };
  auto hit = [&](QString name) {
    wait(
        [&] {
          return get(name) && get(name)->isEnabled() && get(name)->width() > 0;
        },
        name);
    QSignalSpy frame(w, &QQuickWindow::frameSwapped);
    w->update();
    wait([&] { return !frame.isEmpty(); }, "layout frame");
    auto *item = get(name);
    if (!item)
      std::exit(4);
    const bool before = item->property("checked").toBool();
    const auto point =
        item->mapToScene(item->boundingRect().center()).toPoint();
    QTest::mouseClick(w, Qt::LeftButton, Qt::NoModifier, point);
    if (name == "smartFolderPin")
      wait(
          [&] {
            return get(name) &&
                   get(name)->property("checked").toBool() != before;
          },
          "pin toggled");
  };
  auto fill = [&](QString name, QString text) {
    wait([&] { return get(name) && get(name)->isEnabled(); }, name);
    if (!get(name)->setProperty("text", text))
      std::exit(2);
  };
  auto *places = w->findChild<QObject *>("placesModel");
  auto labels = [&] {
    QStringList result;
    for (const auto &row :
         QJsonDocument::fromJson(places->property("entries").toByteArray())
             .array())
      if (row.toObject()["kind"] == "saved")
        result << row.toObject()["label"].toString();
    return result;
  };
  wait(
      [&] {
        return places && get("folderView") &&
               get("folderView")->hasActiveFocus() &&
               !places->property("busy").toBool();
      },
      "ready");
  if (!create)
    wait([&] { return labels() == QStringList{"Copy"}; },
         "hidden after restart");
  QTest::keyClick(w, Qt::Key_F, Qt::ControlModifier | Qt::ShiftModifier);
  wait(
      [&] {
        return get("searchQuery") && get("searchQuery")->hasActiveFocus();
      },
      "search");
  if (create) {
    for (char c : QByteArray("needle"))
      QTest::keyClick(w, c);
    QTest::keyClick(w, Qt::Key_Return);
    wait(
        [&] {
          return get("searchResults") &&
                 get("searchResults")->property("count") == 1;
        },
        "results");
    hit("saveSearchAction");
    fill("savedSearchName", "Original");
    hit("savedSearchCommit");
    wait([&] { return labels() == QStringList{"Original"}; }, "pin");
  }
  hit("manageSmartFolders");
  hit("smartFolderRow0");
  auto verify = [&](QString name, QString query, QString path, bool pinned) {
    wait(
        [&] {
          return get("smartFolderName") &&
                 get("smartFolderName")->property("text") == name &&
                 get("smartFolderQuery")->property("text") == query &&
                 get("smartFolderScope")->property("text") == path &&
                 get("smartFolderPin")->property("checked").toBool() == pinned;
        },
        name);
  };
  if (create) {
    verify("Original", "needle", d + "/home", true);
    fill("smartFolderName", "Private");
    get("smartFolderName")->forceActiveFocus();
    QTest::keyClick(w, Qt::Key_Return);
    wait([&] { return get("smartFolderQuery")->hasActiveFocus() &&
                      get("smartFolderQuery")->property("selectedText") == "needle"; },
         "edit query after name");
    if (!chooseFolder(w, get("smartFolderScope"), d + "/scope", "scopeFolder", true)
        || !chooseFolder(w, get("smartFolderScope"), d + "/scope", "scopeFolder"))
      std::exit(5);
    fill("smartFolderQuery", "other");
    hit("smartFolderPin");
    hit("smartFolderEdit");
    wait([&] { return labels().isEmpty(); }, "hidden");
    hit("smartFolderRow0");
    verify("Private", "other", d + "/scope", false);
    fill("smartFolderName", "Copy");
    hit("smartFolderPin");
    hit("smartFolderDuplicate");
    wait([&] { return labels() == QStringList{"Copy"}; }, "independent copy");
  } else {
    verify("Private", "other", d + "/scope", false);
    if (!w->grabWindow().save(d + "/editor.png"))
      std::exit(3);
    hit("smartFolderRemove");
    hit("smartFolderConfirm");
    wait(
        [&] {
          return get("smartFolderList") &&
                 get("smartFolderList")->property("count") == 1;
        },
        "delete");
    hit("smartFolderRow0");
    verify("Copy", "other", d + "/scope", true);
  }
  hit("smartFolderClose");
  wait([&] { return !get("smartFolderClose"); }, "closed");
  fprintf(stderr, "PASS smart folder editor %s\n",
          create ? "create" : "restart");
  qApp->quit();
}
static void start() {
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    for (auto *window : QGuiApplication::allWindows()) {
      auto *w = qobject_cast<QQuickWindow *>(window);
      if (!w || !w->isVisible() || !w->findChild<QObject *>("folderModel"))
        continue;
      timer->stop();
      exercise(w);
      return;
    }
  });
  timer->start(100);
}
Q_COREAPP_STARTUP_FUNCTION(start)
