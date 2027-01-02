// REQ-KBD-131 §8.2.5. Observe real controls, send input only to the window.
#include "../primary-filter.hpp"
#include <QAbstractItemModel>
#include <QColor>
#include <QDebug>
#include <QElapsedTimer>
#include <QGuiApplication>
#include <QImage>
#include <QJsonArray>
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
    const auto filterControl = primaryFilterControls(w);
    auto item = [w](const char *id) { return w->findChild<QQuickItem *>(id); };
    auto opened = [w](const char *id) {
        auto *dialog = w->findChild<QObject *>(id);
        return dialog && dialog->property("opened").toBool();
    };
    auto fail = [&](const char *step) {
        auto *input = filterControl("filterNeedle");
        auto *focus = w->activeFocusItem();
        fprintf(stderr, "FAIL %s %s rows=%d focus=%s text=%s selection=%s error=%s span=%d,%d\n",
                mode.constData(), step, model->rowCount(), focus ? qPrintable(focus->objectName()) : "-",
                input ? qPrintable(input->property("text").toString()) : "-",
                input ? qPrintable(input->property("selectedText").toString()) : "-",
                qPrintable(model->property("filterError").toString()),
                model->property("filterErrorStart").toInt(), model->property("filterErrorLength").toInt());
        fflush(stderr);
        std::exit(1);
    };
    auto expect = [&](auto condition, const char *step) {
        fprintf(stderr, "WAIT %s %s\n", mode.constData(), step);
        if (!QTest::qWaitFor(condition, 8000))
            fail(step);
        fprintf(stderr, "OK %s %s\n", mode.constData(), step);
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
        fail(id);
    };
    const int role = model->roleNames().key("entryUri", -1);
    if (role < 0)
        fail("missing URI role");
    auto path = [&] { return model->index(0, 0).data(role).toUrl().toLocalFile(); };
    auto inFolder = [&] {
        auto *view = item("folderView");
        return view && view->hasActiveFocus() && !model->property("busy").toBool()
            && model->property("location").toString() == "/work/home"
            && model->rowCount() == (mode == "range" ? 2 : 1)
            && path() == (mode == "image" ? "/work/home/a.png" :
                          mode == "jpeg" ? "/work/home/a.jpg" : "/work/home/a.txt")
            && view->property("currentIndex").toInt() == 0;
    };
    expect(inFolder, "initial folder");
    if (mode == "empty" || mode == "content") {
        key(Qt::Key_F, Qt::ControlModifier | Qt::ShiftModifier);
        expect([&] { return item("searchQuery") && item("searchQuery")->hasActiveFocus(); }, "query");
        const bool content = mode == "content";
        type(content ? "content:a.txt" : "missingzzzz");
        key(Qt::Key_Return);
        auto *search = w->findChild<QObject *>("indexedSearch");
        auto *empty = item("searchEmptyState");
        auto *coverage = item("searchCoverage");
        auto *fallback = item("searchFallback");
        auto *results = item("searchResults");
        auto snapshot = [&] {
            return QJsonDocument::fromJson(search->property("snapshot").toByteArray()).object();
        };
        auto ready = [&](int count) {
            return search && empty && coverage && fallback && results
                && !search->property("busy").toBool() && empty->isVisible() == (count == 0)
                && results->property("count").toInt() == count;
        };
        expect([&] {
            if (!ready(0) || empty->property("reason").toString().isEmpty())
                return false;
            const auto report = snapshot();
            if (report.value("failed").toBool() || report.value("scanIncomplete").toBool())
                return false;
            if (content)
                return report.value("needsIndex").toBool() && item("searchContent")
                    && item("searchContent")->property("checked").toBool();
            return report.value("indexed") == QJsonValue(true) && coverage->isVisible()
                && !fallback->isVisible() && !coverage->property("text").toString().isEmpty();
        }, content ? "content needs index" : "empty indexed result with coverage");
        const auto reason = empty->property("reason").toString();
        auto *retry = empty->findChild<QQuickItem *>("emptyStatePrimary");
        tabTo("emptyStatePrimary");
        if (!retry || !retry->hasActiveFocus())
            fail("wrong empty state");
        key(Qt::Key_Space);
        expect([&] {
            if (!ready(content ? 1 : 0) || coverage->isVisible() || !fallback->isVisible()
                || fallback->property("text").toString().isEmpty())
                return false;
            const auto report = snapshot();
            if (report.value("indexed") != QJsonValue(false) || report.value("failed").toBool()
                || report.value("scanIncomplete").toBool() || report.value("needsIndex").toBool())
                return false;
            const auto query = item("searchQuery")->property("text").toString();
            if (!content)
                return query == "missingzzzz" && !empty->property("reason").toString().isEmpty()
                    && empty->property("reason").toString() != reason;
            const auto hits = report.value("rows").toArray();
            return query == "a.txt" && !item("searchContent")->property("checked").toBool()
                && hits.size() == 1 && hits.first().toObject().value("uri").toString()
                    == "file:///work/home/a.txt";
        }, content ? "recover by name without index" : "retry by walk");
        key(Qt::Key_Escape);
    } else if (mode == "range") {
        key(Qt::Key_F, Qt::ControlModifier);
        auto *input = filterControl("filterNeedle");
        auto *error = filterControl("filterError");
        expect([&] { return input && error && input->hasActiveFocus(); }, "filter");
        type("size:>10qq");
        expect([&] { return error->isVisible() && model->rowCount() == 2
            && model->property("filterErrorStart").toInt() == 5
            && model->property("filterErrorLength").toInt() == 5; }, "bad size span");
        // Return activates the error label, not the query editor.
        for (const char *id : {"resetFilter", "filterCase", "filterMode", "filterError"}) {
            key(Qt::Key_Tab);
            expect([&] { return filterControl(id)->hasActiveFocus(); }, id);
        }
        key(Qt::Key_Return);
        expect([&] { return input->hasActiveFocus() && model->rowCount() == 2
            && input->property("selectionStart").toInt() == 5
            && input->property("selectionEnd").toInt() == 10
            && input->property("selectedText").toString() == ">10qq"; }, "bad operator selected");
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
    } else if (mode == "jpeg") {
        for (bool panel : {true, false}) {
            const char *surface = panel ? "panel" : "modal";
            auto toggle = [&] {
                if (panel)
                    key(Qt::Key_O, Qt::ControlModifier | Qt::AltModifier);
                else
                    key(Qt::Key_Space);
            };
            QElapsedTimer clock;
            clock.start();
            toggle();
            expect([&] {
                QQuickItem *image = nullptr;
                if (panel) {
                    auto *side = item("sidePreviewPanel");
                    if (!side || !side->isVisible() || !inFolder() || opened("quickView")
                        || side->property("name").toString() != "a.jpg")
                        return false;
                    for (auto *child : side->findChildren<QQuickItem *>())
                        if (child->isVisible() && child->property("paintedWidth").toReal() > 0
                            && child->property("source").toUrl().isValid())
                            image = child;
                } else {
                    auto *dialog = w->findChild<QObject *>("quickView");
                    if (!opened("quickView") || !dialog->property("modal").toBool()
                        || dialog->property("entryUri").toUrl().toLocalFile() != path())
                        return false;
                    image = item("quickViewImage");
                }
                if (!image || !image->isVisible() || image->property("status").toInt() != 1
                    || image->property("paintedWidth").toReal() < 32)
                    return false;
                const auto frame = w->grabWindow();
                const auto elapsed = clock.elapsed();
                for (int sign : {-1, 1}) {
                    auto point = image->boundingRect().center();
                    point.rx() += sign * image->property("paintedWidth").toReal() / 4;
                    const auto pixel = (image->mapToScene(point) * frame.devicePixelRatio()).toPoint();
                    if (!frame.valid(pixel))
                        return false;
                    const auto rgb = frame.pixelColor(pixel);
                    if (rgb.blue() > 70 || (sign < 0 ? rgb.red() < 190 || rgb.green() > 70
                                                     : rgb.green() < 190 || rgb.red() > 70))
                        return false;
                }
                if (!frame.save(QString("/work/%1.png").arg(surface)))
                    fail("cannot save JPEG evidence");
                fprintf(stderr, "JPEG 4000x3000 %s frame_ms=%lld\n", surface, elapsed);
                return true;
            }, surface);
            toggle();
            expect([&] {
                auto *side = item("sidePreviewPanel");
                return (!side || !side->isVisible()) && !opened("quickView") && inFolder();
            }, "repeat closes JPEG and restores list focus");
        }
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
                fail("cannot save image evidence");
            return true;
        }, "modal PNG with green center pixel");
        key(Qt::Key_Space);
        expect([&] { return !opened("quickView"); }, "close PNG");
    } else {
        fail("unknown scenario");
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
