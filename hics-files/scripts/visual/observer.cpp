// Test-only Qt generic plugin. Loaded by the private smoke wrapper, never
// shipped.
#include <QAccessible>
#include <QDir>
#include <QElapsedTimer>
#include <QEvent>
#include <QFile>
#include <QFont>
#include <QGenericPlugin>
#include <QGuiApplication>
#include <QJsonArray>
#include <QJsonDocument>
#include <QMouseEvent>
#include <QQmlContext>
#include <QQmlEngine>
#include <QQuickItem>
#include <QQuickWindow>
#include <QSet>
#include <QTimer>
#include <memory>

static QJsonArray rect(QRectF r) {
  return {r.x(), r.y(), r.width(), r.height()};
}

static void walk(QQuickItem *i, QRectF viewport, QRectF surface,
                 QJsonArray &rows, QString part, qreal opacity) {
  opacity *= i->opacity();
  if (!i->isVisible() || opacity < .01 || viewport.isEmpty())
    return;
  // TextInput::boundingRect includes scrolled glyphs outside the edit viewport.
  auto box = i->mapRectToScene(QRectF(0, 0, i->width(), i->height()));
  QString type = i->metaObject()->className();
  if (auto *ctx = QQmlEngine::contextForObject(i)) {
    auto file = ctx->baseUrl().fileName();
    if (file.endsWith(".qml"))
      part = file;
  }
  bool popup = i->inherits("QQuickPopupItem");
  if (popup)
    surface = box;
  auto visible = box.intersected(viewport);
  bool input = i->inherits("QQuickTextInput") || i->inherits("QQuickTextEdit");
  bool label = i->inherits("QQuickText");
  bool control = i->inherits("QQuickAbstractButton");
  if (box.isValid() &&
      (label || input || control || popup || !i->objectName().isEmpty() ||
       i->inherits("QQuickRectangle") || !part.isEmpty())) {
    QJsonObject row{{"part", part},
                    {"type", type},
                    {"box", rect(box)},
                    {"visible", rect(visible)},
                    {"clip", rect(viewport)},
                    {"surface", rect(surface)},
                    {"opacity", opacity},
                    {"enabled", i->isEnabled()},
                    {"popup", popup},
                    {"input", input},
                    {"label", label},
                    {"button", control},
                    {"width", i->width()},
                    {"height", i->height()},
                    {"focus", i->hasActiveFocus()}};
    if (qEnvironmentVariableIsSet("HICS_VISUAL_DIRECTION")) {
      // Only fixed product identifiers. Never serialize filenames or accessible text.
      static const QSet<QString> probes{
          "headerNameSlot", "headerSizeSlot", "headerModifiedSlot",
          "rowNameSlot", "fileSize", "fileModified", "placesButton",
          "copyPause", "copyCancel", "copyBatchFill", "copyFileFill"};
      const auto name = i->objectName();
      if (probes.contains(name)) {
        row.insert("probe", name);
        if (name.endsWith("Fill") && i->parentItem())
          row.insert("track", rect(i->parentItem()->mapRectToScene(
              QRectF(0, 0, i->parentItem()->width(), i->parentItem()->height()))));
        if (control) {
          if (auto *a = QAccessible::queryAccessibleInterface(i)) {
            row.insert("role", int(a->role()));
            row.insert("named", !a->text(QAccessible::Name).trimmed().isEmpty());
          }
        }
      }
    }
    if (i->objectName() == "branchPath")
      row.insert("branchPath", true);
    if (i->objectName() == "copyPairDecision")
      row.insert("pairDecision", true);
    if (i->objectName() == "copyHardlinks")
      row.insert("hardlinkAction", true);
    if ((input || control) && i->isEnabled() && !visible.isEmpty()) {
      // Read-only geometry probes for arbitrary product controls. Actual input
      // is restricted to existing isolated workflows with known outcomes.
      int hits = 0;
      for (auto f : {QPointF(.5, .5), QPointF(.2, .5), QPointF(.8, .5),
                     QPointF(.5, .2), QPointF(.5, .8)}) {
        QPointF point(i->width() * f.x(), i->height() * f.y());
        auto scene = i->mapToScene(point);
        if (visible.contains(scene) && surface.contains(scene) &&
            i->contains(point))
          ++hits;
      }
      row["points"] = hits;
    }
    if (input || label) {
      auto font = i->property("font").value<QFont>();
      row["px"] = font.pixelSize();
      row["bold"] = font.bold();
      row["ink"] = i->property("color").value<QColor>().name(QColor::HexArgb);
      row["truncated"] = i->property("truncated").toBool();
      row["content"] = QJsonArray{i->property("contentWidth").toDouble(),
                                  i->property("contentHeight").toDouble()};
      row["text"] = !i->property("text").toString().isEmpty();
    }
    // Record no user text. Only recognise the controlled English fixture in
    // an expanded report. Both ends of every message must fit its viewport.
    if (input && opacity >= .99 && i->objectName() == "copyReportFullDetail" &&
        qEnvironmentVariableIsSet("HICS_FM_TEST_COPY_OWNER_SOURCE")) {
      auto text = i->property("text").toString();
      auto inside = [&](int pos) {
        QRectF caret;
        if (!QMetaObject::invokeMethod(i, "positionToRectangle",
                                       Q_RETURN_ARG(QRectF, caret),
                                       Q_ARG(int, pos)) ||
            caret.height() <= 0)
          return false;
        // A read-only edit can expose a zero-width cursor; QRectF::contains
        // rejects an empty rectangle. Check the actual line endpoints.
        auto area = visible.intersected(surface).adjusted(-1, -1, 1, 1);
        auto mapped = i->mapRectToScene(caret);
        return area.contains(mapped.topLeft()) &&
               area.contains(mapped.bottomRight());
      };
      QJsonArray warnings;
      auto record = [&](QString marker, QString flag) {
        auto start = text.indexOf(marker);
        if (start >= 0 && inside(int(start)) &&
            inside(int(start + marker.size() - 1)))
          warnings.append(flag);
      };
      // FormatHelper::displayPath isolates each segment. Keep original
      // offsets for positionToRectangle and normalise only the fixture check.
      auto plain = text;
      for (int code = 0x2066; code <= 0x2069; ++code)
        plain.remove(QChar(code));
      if (plain.split('\n').contains("Source: file:///usr/bin/passwd")) {
        record("The file owner could not be preserved: the filesystem refused "
               "the ownership change.",
               "ownerDenied");
        record("Set-user-ID and set-group-ID bits were removed because the "
               "final owner differs from the source.",
               "specialBitsCleared");
      }
      row["visibleWarnings"] = warnings;
    }
    rows.append(row);
  }
  if (i->clip())
    viewport = viewport.intersected(box);
  for (auto *child : i->childItems())
    walk(child, viewport, surface, rows, part, opacity);
}

class Monitor final : public QObject {
  QSet<QQuickWindow *> watching;
  int serial = 0;
  const int frameLimit = qEnvironmentVariableIsSet("HICS_VISUAL_MANAGER_SEQUENCE") ? 80 : 48;
  int presses = 0;
  QElapsedTimer clock;
  void logPointer(QQuickItem *item, const QMouseEvent *e) {
    if (!item || presses >= 512)
      return;
    ++presses;
    auto ctx = QQmlEngine::contextForObject(item);
    auto point = e->position();
    QJsonObject event{{"ms", clock.elapsed()},
                      {"type", item->metaObject()->className()},
                      {"part", ctx ? ctx->baseUrl().fileName() : QString()},
                      {"press", e->type() == QEvent::MouseButtonPress},
                      {"contains", item->contains(point)},
                      {"x", point.x()},
                      {"y", point.y()}};
    QFile out(qEnvironmentVariable("HICS_VISUAL_DIR") + "/" +
              QString::number(qApp->applicationPid()) + ".pointer.jsonl");
    if (out.open(QIODevice::Append | QIODevice::WriteOnly))
      out.write(QJsonDocument(event).toJson(QJsonDocument::Compact) + "\n");
  }
  bool busy = false;
  QHash<QByteArray, int> samples;
  bool eventFilter(QObject *obj, QEvent *e) override {
    if (e->type() == QEvent::MouseButtonPress ||
        e->type() == QEvent::MouseButtonRelease)
      logPointer(qobject_cast<QQuickItem *>(obj),
                 static_cast<QMouseEvent *>(e));
    if (e->type() != QEvent::Show)
      return false;
    auto *w = qobject_cast<QQuickWindow *>(obj);
    if (!w || watching.contains(w))
      return false;
    watching.insert(w);
    connect(w, &QObject::destroyed, this, [this, w] { watching.remove(w); });
    const auto pending = qEnvironmentVariable("HICS_VISUAL_DIR") + "/" +
                         QString::number(qApp->applicationPid()) + "-" +
                         QString::number(quintptr(w), 16) + ".resize-pending";
    connect(
        w, &QQuickWindow::afterAnimating, w,
        [this, w, pending, last = std::make_shared<QByteArray>()]() mutable {
          if (busy || serial >= frameLimit || !w->isExposed())
            return;
          QTimer::singleShot(0, w, [this, w, last, pending] {
            if (busy || serial >= frameLimit || !w->isExposed())
              return;
            // QWindow may already report its requested size while Qt Quick
            // still has the old root. Never force a render of that mixed pair.
            // Defer once. A missing replacement or repeated mismatch fails QA.
            const bool retry = QFile::exists(pending);
            if (!retry && w->contentItem()->size() != QSizeF(w->size())) {
              QFile marker(pending);
              if (marker.open(QIODevice::NewOnly | QIODevice::WriteOnly)) {
                w->update();
                return;
              }
            }
            busy = true;
            QJsonArray rows;
            QRectF window(0, 0, w->width(), w->height());
            walk(w->contentItem(), window, window, rows, {}, 1);
            auto data = QJsonDocument(rows).toJson(QJsonDocument::Compact);
            // Keep budget for late dialogs even when early frames animate.
            QByteArray signature;
            for (auto v : rows) {
              auto r = v.toObject();
              if (r["visible"].toArray().at(2).toDouble() < 1)
                continue;
              signature += r["part"].toString().toUtf8() + ':';
              if (r.contains("visibleWarnings"))
                signature += QJsonDocument(r["visibleWarnings"].toArray())
                                 .toJson(QJsonDocument::Compact);
              if (r["focus"].toBool())
                signature += '*';
            }
            if (!rows.isEmpty() && (retry ||
                (data != *last && samples.value(signature) < 2))) {
              ++samples[signature];
              auto image = w->grabWindow();
              if (!image.isNull()) {
                *last = data;
                // grabWindow may polish layouts. Pair the image with
                // post-polish geometry.
                QJsonArray painted;
                walk(w->contentItem(), window, window, painted, {}, 1);
                data = QJsonDocument(painted).toJson(QJsonDocument::Compact);
                QString base = qEnvironmentVariable("HICS_VISUAL_DIR") + "/" +
                               QString::number(qApp->applicationPid()) + "-" +
                               QString::number(++serial);
                QFile f(base + ".json");
                if (image.save(base + ".png") && f.open(QIODevice::WriteOnly) &&
                    f.write(data) == data.size() && retry && f.flush())
                  QFile::remove(pending);
              }
            }
            busy = false;
          });
        });
    return false;
  }

public:
  Monitor() {
    clock.start();
    qApp->installEventFilter(this);
  }
};

class Observer final : public QGenericPlugin {
  Q_OBJECT
  Q_PLUGIN_METADATA(IID QGenericPluginFactoryInterface_iid FILE "observer.json")
public:
  QObject *create(const QString &key, const QString &) override {
    if (key.toLower() != "hicsvisual" ||
        qEnvironmentVariableIsEmpty("HICS_VISUAL_DIR") ||
        qEnvironmentVariableIsEmpty("HICS_FM_SMOKE_OUTPUT"))
      return nullptr;
    return new Monitor;
  }
};
#include "observer.moc"
