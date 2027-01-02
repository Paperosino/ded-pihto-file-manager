// Isolated Qt accessibility tree probe for the generated batch-rename form.
// This does not claim AT-SPI or acceptance of the full native application.
#include <QAccessible>
#include <QGuiApplication>
#include <QQuickView>
#include <QQuickItem>
#include <QQmlEngine>
#include <QTranslator>
#include <QUrl>
#include <QDebug>
#include <array>

namespace {
struct Field {
  const char *object;
  const char *label;
  QAccessible::Role role;
};
constexpr std::array fields{
    Field{"batchRenameMode", "Mode", QAccessible::ComboBox},
    Field{"batchRenameScope", "Apply to", QAccessible::ComboBox},
    Field{"batchRenameStart", "Start", QAccessible::SpinBox},
    Field{"batchRenameStep", "Step", QAccessible::SpinBox},
    Field{"batchRenamePadding", "Padding", QAccessible::SpinBox},
    Field{"batchRenameCase", "Letter case", QAccessible::ComboBox},
    Field{"batchRenameConflicts", "Conflicts", QAccessible::ComboBox},
};

void collect(QAccessibleInterface *interface, QList<QAccessibleInterface *> &out,
             int depth = 0) {
  if (!interface || !interface->isValid() || depth > 32 || out.contains(interface))
    return;
  out.append(interface);
  for (int i = 0; i < interface->childCount(); ++i)
    collect(interface->child(i), out, depth + 1);
}
} // namespace

int main(int argc, char **argv) {
  QGuiApplication app(argc, argv);
  if (argc != 4) {
    qCritical() << "usage: probe <form.qml> <import-directory> <catalog.qm>";
    return 2;
  }
  QTranslator translator;
  if (!translator.load(QString::fromLocal8Bit(argv[3])))
    return 2;
  app.installTranslator(&translator);
  QAccessible::setActive(true);
  QQuickView view;
  view.engine()->addImportPath(QString::fromLocal8Bit(argv[2]));
  view.setSource(QUrl::fromLocalFile(QString::fromLocal8Bit(argv[1])));
  if (view.status() != QQuickView::Ready || !view.rootObject())
    return 2;
  view.show();
  QCoreApplication::processEvents();
  QList<QAccessibleInterface *> tree;
  collect(QAccessible::queryAccessibleInterface(&view), tree);
  for (const Field &field : fields) {
    QObject *object = view.rootObject()->findChild<QObject *>(QString::fromLatin1(field.object));
    auto *node = QAccessible::queryAccessibleInterface(object);
    const QString expected = QCoreApplication::translate("BatchRenameDialog", field.label);
    if (!node || !node->isValid() || !tree.contains(node) || node->role() != field.role ||
        node->text(QAccessible::Name) != expected || !node->state().focusable) {
      qCritical() << "FAIL Qt accessible tree field" << field.object << expected
                  << (node ? node->text(QAccessible::Name) : QString())
                  << (node ? node->role() : QAccessible::NoRole);
      return 1;
    }
    bool labelled = false;
    for (const auto &relation : node->relations(QAccessible::AllRelations)) {
      if (relation.first && (relation.second & QAccessible::Label) &&
          relation.first->text(QAccessible::Name) == expected)
        labelled = true;
    }
    if (!labelled) {
      qCritical() << "FAIL Qt labelled relationship" << field.object;
      return 1;
    }
    if (field.role == QAccessible::SpinBox &&
        (!node->valueInterface() ||
         node->valueInterface()->currentValue().toInt() != object->property("value").toInt())) {
      qCritical() << "FAIL Qt spinbox value interface" << field.object;
      return 1;
    }
    if (field.role == QAccessible::ComboBox &&
        node->text(QAccessible::Description) != object->property("currentText").toString()) {
      qCritical() << "FAIL Qt combo selection description" << field.object;
      return 1;
    }
    qInfo() << "PASS Qt accessible field" << field.object << expected << node->role();
  }
  if (!QMetaObject::invokeMethod(view.rootObject(), "openOptions"))
    return 2;
  QCoreApplication::processEvents();
  tree.clear();
  collect(QAccessible::queryAccessibleInterface(&view), tree);
  for (const char *name : {"Pattern", "Find and replace", "Numbering", "Letter case"}) {
    const QString expected = QCoreApplication::translate("BatchRenameDialog", name);
    bool found = false;
    for (const auto *node : tree) {
      if (node->role() == QAccessible::ListItem && !node->state().invisible &&
          node->text(QAccessible::Name) == expected) {
        found = true;
        break;
      }
    }
    if (!found) {
      qCritical() << "FAIL Qt accessible option" << expected;
      return 1;
    }
    qInfo() << "PASS Qt accessible option" << expected;
  }
  qInfo() << "PASS Qt accessible component tree (not AT-SPI)";
  return 0;
}
