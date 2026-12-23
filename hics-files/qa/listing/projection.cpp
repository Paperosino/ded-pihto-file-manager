#include <cstdio>
#include <cstdlib>
// Observe the published Qt roles. Expected names, types and link counts come
// from the independent disk fixture in projection.sh, not from the model.
#include <QAbstractItemModel>
#include <QGuiApplication>
#include <QQuickWindow>
#include <QTimer>
#include <QUrl>
#include <unistd.h>

static void check(bool ok, const char* message) {
    if (!ok) { fprintf(stderr, "FAIL projection: %s\n", message); std::_Exit(41); }
}

static void probe() {
    auto timer = new QTimer(qApp);
    QObject::connect(timer, &QTimer::timeout, timer, [timer] {
        static int step = 0, selectedRow = -1;
        static quint64 identity = 0;
        static bool badgeChanged = false;
        for (auto *window : QGuiApplication::allWindows()) {
            auto *model = window->findChild<QAbstractItemModel *>("folderModel");
            if (!model || model->property("busy").toBool() ||
                model->property("refreshing").toBool() || model->property("sorting").toBool()) continue;
            const auto roles = model->roleNames();
            auto value = [&](int row, const char *role) {
                const int key = roles.key(role, -1);
                check(key >= 0, "missing role");
                return model->index(row, 0).data(key);
            };
            auto find = [&](QString name) {
                for (int i=0; i<model->rowCount(); ++i)
                    if (value(i, "entryUri").toString().endsWith("/"+name)) return i;
                return -1;
            };
            const QString home = qEnvironmentVariable("HOME");
            const auto source = (home+"/001.txt").toUtf8();
            const auto alias = (home+"/added.txt").toUtf8();
            const int row = find("001.txt");
            if (row < 0 || model->rowCount() != (step == 1 ? 66 : 65)) return;
            if (step == 3 && row == selectedRow) return;
            const auto badge = step == 1 ? QStringLiteral("2") : QString{};
            if (value(row,"linkBadge").toString() != badge) return;
            QSet<QString> seen;
            for (int i=0; i<model->rowCount(); ++i) {
                const auto uri = value(i,"entryUri").toString();
                check(!seen.contains(uri), "duplicate URI");
                seen.insert(uri);
                const auto name = QUrl(uri).fileName();
                if (name == "subdir") {
                    check(value(i,"kindId") == "directory" && value(i,"isDirectory").toBool(), "directory");
                    continue;
                }
                check(value(i,"kindId") == "file" && !value(i,"isDirectory").toBool(), "file kind");
                check(value(i,"mime") == (name.endsWith(".txt") ? "text/plain" : "image/png"), "MIME bleed");
                check(!value(i,"iconSymbol").toString().isEmpty(), "empty icon");
                check(value(i,"name").toString().contains(name), "name and URI diverged");
                check(value(i,"nameHex").toString().isEmpty(), "unexpected hex");
                check(value(i,"linkBadge").toString() ==
                      ((i == row || name == "added.txt") ? badge : QString{}), "link badge bleed");
                check(value(i,"isSelected").toBool() == (step != 0 && i == row), "selection moved");
            }
            if (step == 0) {
                identity = value(row,"entryId").toULongLong();
                check(QMetaObject::invokeMethod(model,"selectRow",Q_ARG(int,row),Q_ARG(int,0)), "select");
                QObject::connect(model,&QAbstractItemModel::dataChanged,timer,
                    [key=roles.key("linkBadge")](const QModelIndex &first, const QModelIndex &last, const QList<int>& changed) {
                        if (changed.contains(key) && first.row() <= last.row()) badgeChanged = true;
                    });
                check(::link(source.constData(),alias.constData()) == 0, "link");
            } else {
                check(identity == value(row,"entryId").toULongLong(), "unstable ID");
                if (step == 1) {
                    check(badgeChanged, "missing badge signal after link");
                    badgeChanged = false;
                    check(::unlink(alias.constData()) == 0, "unlink");
                } else if (step == 2) {
                    check(badgeChanged, "missing badge signal after unlink");
                    selectedRow = row;
                    check(QMetaObject::invokeMethod(model,"toggleSort"), "sort");
                } else {
                    puts("PASS independent projection, link updates and selected identity after sort");
                    timer->stop();
                    QCoreApplication::quit();
                }
            }
            ++step;
            return;
        }
    });
    timer->start(25);
}
Q_COREAPP_STARTUP_FUNCTION(probe)
