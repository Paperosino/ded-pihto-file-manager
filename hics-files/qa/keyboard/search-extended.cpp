// REQ-KBD-131 §8.2.5. Observe real controls, send input only to the window.
#include <QAbstractItemModel>
#include <QColor>
#include <QDebug>
#include <QGuiApplication>
#include <QImage>
#include <QJsonDocument>
#include <QJsonObject>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
#include <QUrl>
#include <cstdlib>
#include <cstdio>

static void run(QQuickWindow *w, QAbstractItemModel *model) {
    const auto mode = qgetenv("CASE");
    auto item = [w](const char *id) { return w->findChild<QQuickItem *>(id); };
    auto opened = [w](const char *id) {
        auto *dialog = w->findChild<QObject *>(id);
        return dialog && dialog->property("opened").toBool();
    };
    auto expect = [&](auto condition, const char *step) {
        if (!QTest::qWaitFor(condition, 8000)) {
            qCritical() << "FAIL" << mode << step << w->activeFocusItem()
                        << model->property("location") << model->rowCount();
            std::exit(1);
        }
    };
    auto key = [w](Qt::Key k, Qt::KeyboardModifiers m = Qt::NoModifier) {
        QTest::keyClick(w, k, m);
    };
    auto type = [w](const QByteArray &text) {
        for (char c : text)
            QTest::keyClick(w, c);
    };
    auto tabTo = [&](const char *id) {
        for (int i = 0; i < 40; ++i) {
            auto *focus = w->activeFocusItem();
            if (focus && focus->objectName() == id && focus->isVisible() && focus->isEnabled())
                return;
            key(Qt::Key_Tab);
        }
        qFatal("Tab did not reach %s", id);
    };
    const int role = model->roleNames().key("entryUri", -1);
    if (role < 0)
        qFatal("missing URI role");
    auto path = [&] { return model->index(0, 0).data(role).toUrl().toLocalFile(); };
    auto inFolder = [&] {
        auto *view = item("folderView");
        return view && view->hasActiveFocus() && !model->property("busy").toBool()
            && model->property("location").toString() == "/work/home"
            && model->rowCount() == (mode == "range" ? 2 : 1)
            && path() == (mode == "image" ? "/work/home/a.png" : "/work/home/a.txt")
            && view->property("currentIndex").toInt() == 0;
    };
    expect(inFolder, "initial folder");
    if (mode == "empty") {
        key(Qt::Key_F, Qt::ControlModifier | Qt::ShiftModifier);
        expect([&] { return item("searchQuery") && item("searchQuery")->hasActiveFocus(); }, "query");
        type("missingzzzz");
        key(Qt::Key_Return);
        auto *search = w->findChild<QObject *>("indexedSearch");
        auto *empty = item("searchEmptyState");
        auto *coverage = item("searchCoverage");
        auto *fallback = item("searchFallback");
        auto *results = item("searchResults");
        auto zero = [&](bool indexed) {
            if (!search || !empty || !coverage || !fallback || !results
                || search->property("busy").toBool() || !empty->isVisible()
                || results->property("count").toInt() != 0)
                return false;
            const auto report = QJsonDocument::fromJson(search->property("snapshot").toByteArray()).object();
            return report.value("indexed") == QJsonValue(indexed)
                && !report.value("failed").toBool() && !report.value("scanIncomplete").toBool()
                && coverage->isVisible() == indexed && fallback->isVisible() != indexed
                && !(indexed ? coverage : fallback)->property("text").toString().isEmpty()
                && !empty->property("reason").toString().isEmpty();
        };
        expect([&] { return zero(true); }, "empty indexed result with coverage");
        const auto reason = empty->property("reason").toString();
        auto *retry = empty->findChild<QQuickItem *>("emptyStatePrimary");
        tabTo("emptyStatePrimary");
        if (!retry || !retry->hasActiveFocus())
            qFatal("wrong empty state");
        key(Qt::Key_Space);
        expect([&] { return zero(false) && empty->property("reason").toString() != reason
            && item("searchQuery")->property("text").toString() == "missingzzzz"; }, "retry by walk");
        key(Qt::Key_Escape);
    } else if (mode == "range") {
        key(Qt::Key_F, Qt::ControlModifier);
        auto *input = item("filterNeedle");
        auto *error = item("filterError");
        expect([&] { return input && error && input->hasActiveFocus(); }, "filter");
        type("size:>10qq");
        expect([&] { return error->isVisible() && model->rowCount() == 2
            && model->property("filterErrorStart").toInt() == 5
            && model->property("filterErrorLength").toInt() == 5; }, "bad size span");
        key(Qt::Key_Return);
        expect([&] { return input->property("selectedText").toString() == ">10qq"; }, "bad operator selected");
        type("1..9");
        expect([&] { return input->property("text").toString() == "size:1..9"
            && !error->isVisible() && model->rowCount() == 1
            && path() == "/work/home/a.txt"; }, "only the four-byte file");
        key(Qt::Key_Escape);
    } else if (mode == "rating") {
        key(Qt::Key_Return, Qt::AltModifier);
        expect([&] { return opened("propertiesDialog") && item("editMetadata")
            && item("editMetadata")->isVisible() && item("editMetadata")->isEnabled(); }, "properties");
        tabTo("editMetadata");
        key(Qt::Key_Space);
        expect([&] { return opened("annotationEditor") && item("annotationFirst")
            && item("annotationFirst")->hasActiveFocus(); }, "editor");
        tabTo("annotationGroup2");
        key(Qt::Key_Space);
        expect([&] { auto *editor = w->findChild<QObject *>("annotationEditor");
            return editor && editor->property("action").toString() == "rating"; }, "HICS rating");
        tabTo("annotationFirst");
        key(Qt::Key_A, Qt::ControlModifier);
        type("4");
        tabTo("annotationSave");
        key(Qt::Key_Space);
        expect([&] { auto *rating = item("propertiesRating");
            return !opened("annotationEditor") && rating && rating->isVisible()
                && rating->property("value").toString().startsWith("4"); }, "rating readback");
        key(Qt::Key_Escape);
    } else if (mode == "image") {
        key(Qt::Key_Space);
        expect([&] {
            auto *image = item("quickViewImage");
            auto *dialog = w->findChild<QObject *>("quickView");
            if (!opened("quickView") || !dialog->property("modal").toBool()
                || dialog->property("entryUri").toUrl().toLocalFile() != path()
                || !image || !image->isVisible() || image->property("status").toInt() != 1
                || image->property("paintedWidth").toReal() <= 0)
                return false;
            const auto frame = w->grabWindow();
            const auto center = (image->mapToScene(image->boundingRect().center())
                                 * frame.devicePixelRatio()).toPoint();
            if (!frame.valid(center))
                return false;
            const auto pixel = frame.pixelColor(center);
            if (pixel.green() <= 200 || pixel.red() >= 45 || pixel.blue() >= 60)
                return false;
            if (!frame.save("/work/image.png"))
                qFatal("cannot save image evidence");
            return true;
        }, "modal PNG with green center pixel");
        key(Qt::Key_Space);
        expect([&] { return !opened("quickView"); }, "close PNG");
    } else {
        qFatal("unknown scenario");
    }
    expect(inFolder, "folder focus and original rows restored");
    fprintf(stderr, "PASS extended %s\n", mode.constData());
    qApp->quit();
}
static void start() {
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    for (auto *window : QGuiApplication::allWindows()) {
      auto *w = qobject_cast<QQuickWindow *>(window);
      if (!w || !w->isVisible())
        continue;
      auto *m = w->findChild<QAbstractItemModel *>("folderModel");
      if (!m || m->property("busy").toBool() || !m->rowCount())
        continue;
      timer->stop();
      run(w, m);
      return;
    }
  });
  timer->start(100);
}
Q_COREAPP_STARTUP_FUNCTION(start)
