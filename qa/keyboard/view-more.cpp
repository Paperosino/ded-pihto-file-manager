// REQ-KBD-131: black-box keyboard input, read-only observation of the Qt model.
#include <QAbstractItemModel>
#include <QColor>
#include <QGuiApplication>
#include <QImage>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QMap>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
#include <QUrl>
#include <cstdio>
#include <cstdlib>

namespace {
class Probe {
    QQuickWindow *window;
    QAbstractItemModel *model;
    QByteArray mode = qgetenv("VIEW_CASE");
    int uriRole;

    QQuickItem *item(const char *id) const {
        return window->findChild<QQuickItem *>(id);
    }

    QStringList rows() const {
        QStringList result;
        for (int i = 0; i < model->rowCount(); ++i)
            result << model->index(i, 0).data(uriRole).toUrl().toLocalFile();
        return result;
    }

    [[noreturn]] void fail(const char *step) const {
        const auto *focus = window->activeFocusItem();
        fprintf(stderr, "FAIL %s %s focus=%s rows=%s sort=%d secondary=%d filter=%s\n",
                mode.constData(), step, focus ? qPrintable(focus->objectName()) : "-",
                qPrintable(rows().join("|")), model->property("sortField").toInt(),
                model->property("secondarySort").toInt(),
                qPrintable(model->property("filterError").toString()));
        std::exit(1);
    }

    template<class Predicate>
    void expect(const char *step, Predicate condition) const {
        if (!QTest::qWaitFor(condition, 8000))
            fail(step);
        fprintf(stderr, "OK %s %s\n", mode.constData(), step);
    }

    void key(Qt::Key code, Qt::KeyboardModifiers mods = Qt::NoModifier) const {
        QTest::keyClick(window, code, mods);
    }

    void type(const QByteArray &text) const {
        for (char c : text)
            QTest::keyClick(window, c);
    }

    bool focused(const char *id) const {
        auto *control = item(id);
        return control && control->isVisible() && control->isEnabled() && control->hasActiveFocus();
    }

    void tabTo(const char *id, bool reverse = false) const {
        for (int i = 0; i < 80 && !focused(id); ++i) {
            if (reverse)
                key(Qt::Key_Backtab, Qt::ShiftModifier);
            else
                key(Qt::Key_Tab);
        }
        if (!focused(id))
            fail(id);
    }

    void frame(const char *name) const {
        if (!window->grabWindow().save(QString("/work/%1.png").arg(name)))
            fail("frame");
    }

    void secondary() const {
        // a and b are tied at four bytes. c and z must not move on tie reversal.
        const QStringList asc{"/work/home/c", "/work/home/a", "/work/home/b", "/work/home/z"};
        const QStringList desc{"/work/home/c", "/work/home/b", "/work/home/a", "/work/home/z"};
        tabTo("headerSize", true);
        key(Qt::Key_Return);
        auto sorted = [&](int second, const QStringList &order) {
            return !model->property("sorting").toBool() && model->property("sortField").toInt() == 1
                && !model->property("sortDescending").toBool()
                && model->property("secondarySort").toInt() == second && rows() == order;
        };
        // Without a secondary key the product breaks ties by EntryId, which
        // depends on enumeration order. Clearing must restore that exact order.
        expect("size ascending", [&] { return sorted(0, asc) || sorted(0, desc); });
        const auto initialSizeOrder = rows();
        for (int second : {1, -1}) {
            tabTo("headerName", true);
            key(Qt::Key_Return, Qt::ShiftModifier);
            expect(second > 0 ? "size then name ascending" : "size then name descending", [&] {
                auto *name = item("headerName");
                return name && name->property("secondary").toBool()
                    && name->property("descending").toBool() == (second < 0)
                    && sorted(second, second > 0 ? asc : desc);
            });
        }
        frame("secondary");
        tabTo("headerSize");
        key(Qt::Key_Return, Qt::ShiftModifier);
        expect("clear secondary by selecting primary", [&] {
            auto *name = item("headerName");
            return sorted(0, initialSizeOrder) && name && !name->property("secondary").toBool();
        });
    }

    void glob() const {
        auto names = [&] {
            auto values = rows();
            values.sort();
            return values;
        };
        const QStringList all{"/work/home/A2", "/work/home/a1", "/work/home/b3"};
        const QStringList sensitive{"/work/home/a1"};
        expect("fixture", [&] { return names() == all; });
        key(Qt::Key_F, Qt::ControlModifier);
        expect("filter focus", [&] { return focused("filterNeedle"); });
        auto *input = item("filterNeedle");
        auto *error = item("filterError");
        auto *modeBox = item("filterMode");
        auto *toggle = item("filterCase");
        if (!error || !modeBox || !toggle || modeBox->property("currentIndex").toInt() != 0
            || toggle->property("checked").toBool())
            fail("initial plain mode");
        tabTo("filterMode");
        key(Qt::Key_Down);
        expect("Glob", [&] { return modeBox->property("currentIndex").toInt() == 1; });
        tabTo("filterNeedle", true);
        type("a?");
        expect("case insensitive", [&] {
            return names() == QStringList{"/work/home/A2", "/work/home/a1"} && !error->isVisible();
        });
        tabTo("filterCase");
        key(Qt::Key_Space);
        expect("case sensitive", [&] {
            return toggle->property("checked").toBool() && names() == sensitive;
        });
        tabTo("filterNeedle", true);
        key(Qt::Key_A, Qt::ControlModifier);
        type("[");
        expect("unclosed class keeps previous projection", [&] {
            auto *marker = item("filterErrorUnderline");
            const auto message = model->property("filterError").toString();
            const auto color = error->property("color").value<QColor>();
            return input->property("text").toString() == "[" && !message.isEmpty()
                && error->isVisible() && error->height() > 0 && error->width() > 0
                && error->property("text").toString() == message && marker && color.isValid()
                && color.alpha() > 0 && color == marker->property("color").value<QColor>()
                && names() == sensitive;
        });
        frame("glob-error");
        type("b]?");
        expect("corrected class", [&] {
            return input->property("text").toString() == "[b]?" && !error->isVisible()
                && model->property("filterError").toString().isEmpty()
                && names() == QStringList{"/work/home/b3"};
        });
        key(Qt::Key_Escape);
        expect("clear filter", [&] {
            return !input->isVisible() && focused("folderView") && names() == all;
        });
    }

    void branch() const {
        const QMap<QString, int> expected{{"/work/home/one", 1}, {"/work/home/one/two", 2},
            {"/work/home/one/two/twin.txt", 3}, {"/work/home/twin.txt", 1}};
        key(Qt::Key_F, Qt::ControlModifier | Qt::ShiftModifier);
        expect("search editor", [&] { return focused("searchQuery"); });
        tabTo("branchView");
        key(Qt::Key_Space);
        auto *search = window->findChild<QObject *>("indexedSearch");
        auto *list = item("searchResults");
        QJsonArray hits;
        expect("flat branch", [&] {
            if (!search || !list || !focused("searchResults") || search->property("busy").toBool())
                return false;
            const auto report = QJsonDocument::fromJson(search->property("snapshot").toByteArray()).object();
            hits = report.value("rows").toArray();
            return report.value("branch").toBool() && report.value("scanIncomplete") == QJsonValue(false)
                && report.value("errors").toInt(-1) == 0 && !item("searchQuery")->isVisible()
                && hits.size() == expected.size() && list->property("count").toInt() == expected.size();
        });
        auto remaining = expected;
        int target = -1;
        key(Qt::Key_Home);
        for (int i = 0; i < hits.size(); ++i) {
            if (i)
                key(Qt::Key_Down);
            const auto hit = hits.at(i).toObject();
            const auto path = hit.value("path").toString();
            const int depth = remaining.take(path);
            if (!depth || hit.value("depth").toInt() != depth
                || hit.value("uri").toString() != QUrl::fromLocalFile(path).toString())
                fail("wrong path, URI, depth or duplicate");
            if (depth == 3)
                target = i;
            expect(qPrintable(path), [&] {
                auto *row = list->property("currentItem").value<QQuickItem *>();
                auto *label = row ? row->findChild<QQuickItem *>("branchPath") : nullptr;
                if (!label || !label->isVisible() || label->property("truncated").toBool()
                    || list->property("currentIndex").toInt() != i)
                    return false;
                const auto text = label->property("text").toString();
                return text.endsWith(path) && text.left(text.size() - path.size()).contains(QString::number(depth))
                    && list->boundingRect().intersects(label->mapRectToItem(list, label->boundingRect()));
            });
        }
        if (!remaining.isEmpty() || target < 0)
            fail("missing branch entry");
        frame("branch");
        // The traversal ended at the last verified row. ListView need not
        // implement Home, so walk back with one acknowledged Up per row.
        for (int i = int(hits.size()) - 1; i > target; --i) {
            key(Qt::Key_Up);
            expect("previous branch row", [&] {
                return focused("searchResults") && list->property("currentIndex").toInt() == i - 1;
            });
        }
        expect("deep twin focused", [&] {
            auto *row = list->property("currentItem").value<QQuickItem *>();
            auto *label = row ? row->findChild<QQuickItem *>("branchPath") : nullptr;
            return list->property("currentIndex").toInt() == target && row && row->hasActiveFocus()
                && label && label->isVisible() && !label->property("truncated").toBool()
                && label->property("text").toString().endsWith("/work/home/one/two/twin.txt");
        });
        frame("branch-target");
        key(Qt::Key_Return);
        expect("deep twin selected", [&] {
            return focused("folderView") && !model->property("busy").toBool()
                && model->property("location").toString() == "/work/home/one/two"
                && model->property("selectedCount").toInt() == 1
                && model->property("selectionLeadUri").toString() == "file:///work/home/one/two/twin.txt"
                && rows() == QStringList{"/work/home/one/two/twin.txt"};
        });
    }

public:
    Probe(QQuickWindow *w, QAbstractItemModel *m)
        : window(w), model(m), uriRole(m->roleNames().key("entryUri", -1)) {}

    void run() const {
        expect("initial folder", [&] {
            return uriRole >= 0 && focused("folderView") && !model->property("busy").toBool()
                && !model->property("refreshing").toBool() && !model->property("sorting").toBool()
                && model->property("location").toString() == "/work/home";
        });
        if (mode == "secondary")
            secondary();
        else if (mode == "glob")
            glob();
        else if (mode == "branch")
            branch();
        else
            fail("unknown case");
        fprintf(stderr, "PASS view-more %s\n", mode.constData());
        qApp->quit();
    }
};

void start() {
    auto *timer = new QTimer(qApp);
    QObject::connect(timer, &QTimer::timeout, timer, [timer] {
        for (auto *window : QGuiApplication::allWindows()) {
            auto *w = qobject_cast<QQuickWindow *>(window);
            if (!w || !w->isVisible())
                continue;
            auto *model = w->findChild<QAbstractItemModel *>("folderModel");
            if (!model || !model->rowCount() || model->property("busy").toBool())
                continue;
            timer->stop();
            Probe(w, model).run();
            return;
        }
    });
    timer->start(100);
}
} // namespace
Q_COREAPP_STARTUP_FUNCTION(start)
