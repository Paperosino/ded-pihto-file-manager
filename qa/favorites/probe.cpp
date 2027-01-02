#include <QGuiApplication>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
#include <cstdlib>

static QQuickItem *findItem(QQuickItem *root, const QString &name) {
    if (!root || !root->isVisible()) return nullptr;
    if (root->objectName() == name) return root;
    for (auto *child : root->childItems())
        if (auto *match = findItem(child, name)) return match;
    return nullptr;
}

static void run() {
    auto *timer = new QTimer(qApp);
    QObject::connect(timer, &QTimer::timeout, timer, [timer] {
        static int step = 0, ticks = 0;
        const auto phase = qEnvironmentVariable("FAVORITE_PHASE");
        const auto remote = qEnvironmentVariable("FAVORITE_REMOTE");
        const auto archive = qEnvironmentVariable("FAVORITE_ARCHIVE");
        for (auto *window : QGuiApplication::allWindows()) {
            auto *w = qobject_cast<QQuickWindow *>(window);
            if (!w || !w->isVisible()) continue;
            auto *places = w->findChild<QObject *>("placesModel");
            auto *folder = w->findChild<QObject *>("folderModel");
            if (!places || !folder) continue;
            auto save = [&] {
                return w->grabWindow().save(qEnvironmentVariable("HOME") + "/../" + phase + ".png");
            };
            if (++ticks > 140) {
                std::fprintf(stderr, "favorites timeout phase=%s step=%d\n", qPrintable(phase), step);
                save();
                std::exit(12);
            }
            if (!step) { w->resize(1200, 1300); ++step; return; }
            if (!places->property("ready").toBool() || places->property("busy").toBool()
                || folder->property("busy").toBool()) return;
            auto item = [w](const QString &name) { return findItem(w->contentItem(), name); };
            auto click = [&](const QString &name) {
                auto *button = item(name);
                if (!button || !button->isEnabled()) return false;
                const auto point = button->mapToScene(button->boundingRect().center()).toPoint();
                if (!QRect({}, w->size()).contains(point)) return false;
                QTest::mouseMove(w, point);
                QTest::mouseClick(w, Qt::LeftButton, Qt::NoModifier, point);
                return true;
            };
            auto finish = [&] {
                timer->stop();
                if (!save()) std::exit(13);
                QCoreApplication::quit();
            };
            const auto entries = QJsonDocument::fromJson(places->property("entries").toString().toUtf8()).array();
            auto place = [&](const QString &uri) -> QString {
                for (auto row : entries) {
                    const auto o = row.toObject();
                    if (o["uri"].toString() == uri && !o["bookmarkId"].toString().isEmpty())
                        return "place-" + o["id"].toString();
                }
                return {};
            };
            const bool inside = folder->property("location").toString() == archive
                && folder->property("error").toString().isEmpty() && folder->property("totalCount").toInt() == 1;
            if (phase == "write") {
                if ((step == 2 || step == 5) && item("bookmarkName")) {
                    if (item("bookmarkName")->hasActiveFocus())
                        QTest::keyClick(w, Qt::Key_Escape);
                    return;
                }
                if (step == 1 && click("pinCurrentFavorite")) ++step;
                else if (step == 2 && !place(QUrl::fromLocalFile(qEnvironmentVariable("HOME")).toString(QUrl::FullyEncoded)).isEmpty()) {
                    QTest::keyClick(w, Qt::Key_L, Qt::ControlModifier);
                    ++step;
                } else if (step == 3) {
                    auto *editor = item("addressField");
                    if (!editor || !editor->hasActiveFocus()) return;
                    editor->setProperty("text", archive);
                    QTest::keyClick(w, Qt::Key_Return);
                    ++step;
                } else if (step == 4 && inside && click("pinCurrentFavorite")) ++step;
                else if (step == 5 && !place(archive).isEmpty() && click("storageButton")) ++step;
                else if (step == 6) {
                    auto *editor = item("serverAddress");
                    if (!editor) return;
                    editor->setProperty("text", remote);
                    ++step;
                } else if (step == 7 && click("pinServerFavorite")) ++step;
                else if (step == 8 && !place(remote).isEmpty()) finish();
            } else {
                if (step == 1 && !place(archive).isEmpty() && click(place(archive))) ++step;
                else if (step == 2 && inside && !place(remote).isEmpty() && click(place(remote))) ++step;
                else if (step >= 3) {
                    auto *editor = item("serverAddress");
                    auto *dialog = w->findChild<QObject *>("storageDialog");
                    auto *service = w->findChild<QObject *>("storageModel");
                    if (!dialog || !dialog->property("opened").toBool() || !service
                        || service->property("busy").toBool() || service->property("waiting").toBool()
                        || !editor || editor->property("text").toString() != remote) return;
                    if (!inside) std::exit(14);
                    if (step == 3) {
                        auto *prompt = item("storageError");
                        if (!prompt || prompt->property("text").toString().trimmed().isEmpty()) return;
                        if (service->property("failure").toString() != "signIn") std::exit(16);
                        auto *user = item("remoteUser");
                        auto *secret = item("remoteSecret");
                        if (!user || !secret || !user->isEnabled()) return;
                        user->setProperty("text", QStringLiteral("fixture"));
                        secret->setProperty("text", QStringLiteral("fixture"));
                        ++step;
                        return;
                    }
                    if (step == 4) {
                        if (click("serverConnect")) ++step;
                        return;
                    }
                    auto *error = item("storageError");
                    if (!error || error->property("text").toString().trimmed().isEmpty()) return;
                    const auto failure = service->property("failure").toString();
                    if (failure == "refused" || failure == "connection" || failure == "offline") {
                        finish();
                    } else {
                        std::fprintf(stderr, "expected connection failure, got %s\n", qPrintable(failure));
                        std::exit(15);
                    }
                }
            }
            return;
        }
    });
    timer->start(170);
}
Q_COREAPP_STARTUP_FUNCTION(run)
