#pragma once
#include <QInputMethodEvent>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QUrl>

// Use the same modal chooser as the product. Never inject a path into the owner.
static bool chooseFolder(QQuickWindow *window, QQuickItem *anchor,
                         const QString &path, QString prefix = "copyFolder",
                         bool cancel = false) {
  auto reject = [&](int line) {
    qWarning() << "folder chooser" << prefix << "failed at" << line << window->activeFocusItem();
    return false;
  };
  auto item = [&](QString suffix) {
    return window->findChild<QQuickItem *>(prefix + suffix);
  };
  if (!anchor || !QTest::qWaitFor([&] {
        return anchor->isVisible() && anchor->isEnabled();
      })) return reject(__LINE__);
  const auto old = anchor->property("text");
  anchor->forceActiveFocus();
  QTest::keyClick(window, Qt::Key_Space);
  auto *picker = window->findChild<QObject *>(prefix + "Picker");
  if (!picker || !QTest::qWaitFor([&] {
        return picker->property("opened").toBool() && item("DestinationInput") &&
               item("DestinationInput")->isEnabled();
      })) return reject(__LINE__);
  auto *input = item("DestinationInput");
  input->forceActiveFocus();
  QTest::keyClick(window, Qt::Key_A, Qt::ControlModifier);
  QInputMethodEvent ime;
  ime.setCommitString(path);
  QCoreApplication::sendEvent(input, &ime);
  if (input->property("text") != path) return reject(__LINE__);
  QTest::keyClick(window, Qt::Key_Return);
  auto *button = item("Confirm");
  if (!button || !QTest::qWaitFor([&] {
        return button->isEnabled() &&
               QUrl(picker->property("currentUri").toString()).toLocalFile() == path;
      }) || anchor->property("text") != old) return reject(__LINE__);
  if (cancel) {
    QTest::keyClick(window, Qt::Key_Escape);
  } else {
    button->forceActiveFocus();
    QTest::keyClick(window, Qt::Key_Space);
  }
  return QTest::qWaitFor([&]{return !picker->property("visible").toBool();})
         && (!cancel || anchor->property("text") == old);
}
