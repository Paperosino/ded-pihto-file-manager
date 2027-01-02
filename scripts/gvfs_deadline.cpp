#include <QElapsedTimer>
#include <QFile>
#include <QGuiApplication>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QQuickWindow>
#include <QTimer>

#include <cstdio>
#include <cstdlib>

template <typename... Args>
[[noreturn]] static void fail(const char *format, Args... args) {
    std::fprintf(stderr, format, args...);
    std::fputc('\n', stderr);
    std::fflush(stderr);
    std::_Exit(19);
}

static void probe() {
    auto *timer = new QTimer(qApp);
    QObject::connect(timer, &QTimer::timeout, timer, [] {
        static int step = 0;
        static QString input;
        static QElapsedTimer elapsed;
        const QString base = qEnvironmentVariable("GVFS_PROBE") + "/";
        for (auto *window : QGuiApplication::allWindows()) {
            auto *w = qobject_cast<QQuickWindow *>(window);
            if (!w || !w->isVisible() || !w->findChild<QObject *>("folderModel"))
                continue;
            if (!step) {
                if (!QMetaObject::invokeMethod(w, "ensureStorageDialog"))
                    fail("cannot load StorageDialog");
                step = 1;
            }
            auto *model = w->findChild<QObject *>("storageModel");
            if (!model)
                return;
            auto busy = [&] { return model->property("busy").toBool(); };
            auto request = [&](QString action) {
                if (!QMetaObject::invokeMethod(model, "request", Q_ARG(QString, action),
                                               Q_ARG(QString, input)) || !busy())
                    fail("request was not admitted");
            };
            const auto failure = model->property("failure").toString();
            const auto remote = model->property("remote").toString();
            switch (step) {
            case 1:
                if (busy()) return;
                request("list");
                ++step;
                return;
            case 2: {
                const auto rows = QJsonDocument::fromJson(model->property("gvfsRows").toByteArray()).array();
                if (busy() || rows.isEmpty()) return;
                if (rows.size() != 1 || !rows[0].toObject()["gvfs"].toBool())
                    fail("unexpected mount registry");
                input = QString::fromUtf8(QJsonDocument(rows[0].toObject()).toJson());
                request("gvfsOpen");
                ++step;
                return;
            }
            case 3:
                if (!QFile::exists(base + "cancel")) return;
                elapsed.start();
                if (!busy() || !QMetaObject::invokeMethod(model, "cancel") || busy() ||
                    !model->property("failure").toString().isEmpty() || elapsed.elapsed() > 1000)
                    fail("cancel failed");
                elapsed.restart();
                request("gvfsOpen");
                ++step;
                return;
            case 4:
                if (busy()) return;
                if (!QFile::exists(base + "timeout") || failure != "timeout" ||
                    !remote.isEmpty() || elapsed.elapsed() < 29000 || elapsed.elapsed() > 33000)
                    fail("shared deadline: %lld ms, error=%s", static_cast<long long>(elapsed.elapsed()),
                           qPrintable(failure));
                std::fprintf(stderr, "GVfs deadline ms %lld\n", static_cast<long long>(elapsed.elapsed()));
                request("gvfsOpen");
                ++step;
                return;
            case 5: {
                if (busy()) return;
                const auto page = QJsonDocument::fromJson(remote.toUtf8()).object();
                const auto key = QJsonDocument::fromJson(input.toUtf8()).object()["id"].toString();
                if (!failure.isEmpty() || key.isEmpty() || page["id"].toString() != key ||
                    page["scheme"] != "gvfs" || !page["items"].isArray())
                    fail("reopen failed: %s", qPrintable(failure));
                QFile done(base + "done");
                if (!done.open(QIODevice::NewOnly | QIODevice::WriteOnly))
                    fail("failed to record completion");
                ++step;
                QCoreApplication::quit();
                return;
            }
            }
        }
    });
    timer->start(60);
}
Q_COREAPP_STARTUP_FUNCTION(probe)
