#include "../view-perf/motion_mode.h"
#include <QElapsedTimer>
#include <QDir>
#include <QDBusConnection>
#include <QDBusMessage>
#include <QJsonDocument>
#include <QJsonArray>
#include <QUrl>
#include <QJsonObject>
#include <QScreen>
#include <QSGRendererInterface>
#include <QSignalSpy>
#include <QSignalMapper>
#include <memory>
#include <QGuiApplication>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
#include <unistd.h>
#include <sys/stat.h>
#include <sys/sysmacros.h>
#include <QPointer>
#include "f5-stages.inc"
#include "inhibitor.inc"

static QQuickItem *visibleItem(QQuickItem *root, const char *name) {
    if (!root->isVisible()) return nullptr;
    if (root->objectName() == name) return root;
    for (auto *child : root->childItems())
        if (auto *found = visibleItem(child,name)) return found;
    return nullptr;
}

static void run() {
    auto *timer = new QTimer(qApp);
    const bool large = qEnvironmentVariableIsSet("LARGE_UNDO");
    // Keep the 401-file budget per item for the larger notifications fixture.
    // The independent 30-second no-progress watchdog applies to both sizes.
    const int files = qEnvironmentVariableIsSet("NOTIFY_1024") ? 1024 : 401;
    const int limit = qEnvironmentVariableIsSet("COPY_BENCH") ? 300000
                      : large ? (110000 * files / 401) : 30000;
    QTimer::singleShot(limit, qApp, [] { std::_Exit(99); });
    QObject::connect(timer, &QTimer::timeout, timer, [large] {
        static int step = 0;
        if (large) {
            // The test fixture has one flat destination. Do not treat a
            // ticking GUI or unchanged busy flag as progress.
            static int previousStep = -1, previousCount = -1;
            static QElapsedTimer idle;
            const int count = QDir(QDir::homePath()+"/B").entryList(QDir::Files).size();
            if (previousStep != step || previousCount != count) {
                idle.start();
                previousStep = step;
                previousCount = count;
            } else if (idle.elapsed() >= 30000) {
                fprintf(stderr,"No file progress: stage=%d files=%d\n",step,count);
                std::_Exit(98);
            }
        }
        const auto dir = qEnvironmentVariable("FIXTURE");
        const auto home = QDir::homePath();
        const auto args = QCoreApplication::arguments();
        for (auto *win : QGuiApplication::allWindows()) {
            auto *w = qobject_cast<QQuickWindow *>(win);
            if (!w || !w->isVisible()) continue;
            auto find = [w](const char *name) { return w->findChild<QObject *>(name); };
            if (auto *prompt = find("telemetryDialog"); prompt && prompt->property("visible").toBool()) {
                fprintf(stderr, "Unexpected first-run prompt at stage %d\n", step);
                std::_Exit(97);
            }
            auto *m = find("folderModel");
            auto *v = w->findChild<QQuickItem *>("folderView");
            auto *reg = find("actionRegistry");
            if (!m || !v || !reg || m->property("busy").toBool() ||
                m->property("refreshing").toBool()) continue;
            static bool checkedMotion = false;
            if (!checkedMotion) {
                checkMotionMode(w);
                checkedMotion = true;
            }
            auto path = m->property("location").toString();
            auto check = [&](bool ok) {
                if (!ok) {
                    fprintf(stderr,"layout invariant step %d location %s\n",step,qPrintable(path));
                    std::_Exit(30+step);
                }
            };
            auto dispatch = [&](QString code) {
                QVariant result;
                check(QMetaObject::invokeMethod(reg,"dispatch",Q_RETURN_ARG(QVariant,result),
                                               Q_ARG(QVariant,QVariant(code))) && result.toBool());
            };
            auto click = [&](const char *name) {
                auto *b = visibleItem(w->contentItem(),name);
                if (!b || !b->isEnabled() || !b->isVisible() || b->width() < 1) return false;
                auto point = b->mapToScene(b->boundingRect().center()).toPoint();
                QTest::mouseMove(w,point);
                QTest::mouseClick(w,Qt::LeftButton,Qt::NoModifier,point);
                return true;
            };
            auto frame = [&](QString name) { check(w->grabWindow().save(dir+"/"+name+".png")); };
            #include "restore-notice.inc"
            #include "rename-notice.inc"
            #include "move-notice.inc"
            if (!m->property("totalCount").toInt()) continue;
            if (args.contains("--spatial")) {
                if (path == home) return;
                check(args.contains("--new-window") && w->property("spatialMode").toBool());
                const auto leaf = QDir(path).dirName();
                check(path == home+"/"+leaf && QStringList{"A","B","C"}.contains(leaf));
                if (!step) {
                    QFile proof(dir+"/"+leaf);
                    check(proof.open(QIODevice::NewOnly | QIODevice::WriteOnly));
                    proof.write(QByteArray::number(getpid()));
                    ++step;
                }
                if (QFile::exists(dir+"/release")) qApp->quit();
                return;
            }
            if (qEnvironmentVariableIsSet("SPATIAL_TEST")) {
                check(path == home);
                if (step == 0) dispatch("spatialMode");
                else if (step <= 3) {
                    check(w->property("spatialMode").toBool());
                    check(QMetaObject::invokeMethod(w,"activateRow",Q_ARG(QVariant,QVariant(step-1)),
                                                    Q_ARG(QVariant,QVariant(false))));
                } else {
                    for (auto name : {"A","B","C"}) if (!QFile::exists(dir+"/"+name)) return;
                    dispatch("spatialMode");
                    check(!w->property("spatialMode").toBool());
                    QFile release(dir+"/release");
                    check(release.open(QIODevice::NewOnly | QIODevice::WriteOnly));
                    fprintf(stderr,"PASS spatial three sibling windows and unchanged parent\n");
                    qApp->quit();
                }
            } else {
                auto *s = find("folderModelSecondary");
                auto *editor = find("keyEditor");
                const bool bench = qEnvironmentVariableIsSet("COPY_BENCH");
                static QElapsedTimer elapsed;
                static std::unique_ptr<F5Stages> stages;
                static std::unique_ptr<QSignalSpy> samples;
                static std::unique_ptr<QSignalMapper> delivery;
                static QVector<qint64> times;
                static QVector<QString> snapshots;
                const bool sleep = qEnvironmentVariableIsSet("SLEEP_TEST");
                static std::unique_ptr<QSignalSpy> checkpoint;
                static LoginPeer *login = nullptr;
                static int held = 0;
                auto *job = find("copyJob");
                auto sleeping = [&]() {return find("searchDialog")->property("systemSleeping").toBool();};
                auto report = [&]() {
                    return QJsonDocument::fromJson(job->property("snapshot").toString().toUtf8()).object();
                };
                auto send = [&](bool entering) {
                    auto msg = QDBusMessage::createSignal("/org/freedesktop/login1",
                        "org.freedesktop.login1.Manager", "PrepareForSleep");
                    msg << entering;
                    if (entering && !sleeping()) check(login->held());
                    check(login->bus.send(msg));
                };
                switch(step) {
                case 0:
                    if (sleep) {
                        login = new LoginPeer;
                        login->setParent(qApp);
                        check(login->start());
                        checkpoint = std::make_unique<QSignalSpy>(m,SIGNAL(journalCheckpointed(bool,int,bool)));
                        check(checkpoint->isValid());
                    }
                    dispatch("keyboardEdit");
                    break;
                case 1:
                    if (!editor || !editor->property("opened").toBool()) return;
                    frame("editor");
                    if (!click("scheme-orthodox")) return;
                    break;
                case 2:
                    if (!w->property("orthodoxLayout").toBool()) {
                        fprintf(stderr,"scheme error %s\n",qPrintable(editor->property("message").toString()));
                        return;
                    }
                    QTest::keyClick(w,Qt::Key_Escape);
                    break;
                case 3:
                    if (!s || s->property("busy").toBool() || !w->property("splitOpen").toBool()) return;
                    check(QMetaObject::invokeMethod(m,"openDirectory",Q_ARG(QString,home+"/A")));
                    check(QMetaObject::invokeMethod(s,"openDirectory",Q_ARG(QString,home+"/B")));
                    break;
                case 4:
                    if (s->property("busy").toBool() || path != home+"/A" ||
                        s->property("location").toString()!=home+"/B") return;
                    v->forceActiveFocus();
                    if (bench || sleep || qEnvironmentVariableIsSet("LARGE_UNDO")) check(QMetaObject::invokeMethod(m,"selectAll"));
                    else check(QMetaObject::invokeMethod(m,"selectRow",Q_ARG(int,0),Q_ARG(int,0)));
                    break;
                case 5:
                    frame("panes");
                    QTest::keyClick(w,Qt::Key_F5);
                    break;
                case 6:
                    if (!find("copyDialog")->property("opened").toBool()) return;
                    frame("copy");
                    if (bench) {
                        if (qEnvironmentVariableIsSet("HICS_F5_CHECK_DISPLAY")) {
                            check(QGuiApplication::platformName() == "wayland" && w->isExposed());
                            check(w->rendererInterface()->graphicsApi() == QSGRendererInterface::OpenGL);
                            auto *screen = w->screen();
                            check(screen != nullptr);
                            fprintf(stderr, "MEASURE display wayland opengl qt=%s dpr_milli=%d mhz=%d logical=%dx%d\n",
                                    qVersion(), qRound(w->devicePixelRatio()*1000), qRound(screen->refreshRate()*1000),
                                    screen->size().width(), screen->size().height());
                        }
                        const bool trace = qEnvironmentVariableIsSet("HICS_F5_STAGES");
                        if (trace && s->property("refreshing").toBool()) return;
                        samples = std::make_unique<QSignalSpy>(job,SIGNAL(snapshotChanged()));
                        check(samples->isValid());
                        times.clear();
                        snapshots.clear();
                        delivery = std::make_unique<QSignalMapper>();
                        delivery->setMapping(job, 1);
                        check(QObject::connect(job, SIGNAL(snapshotChanged()), delivery.get(), SLOT(map())));
                        QObject::connect(delivery.get(), &QSignalMapper::mappedInt, delivery.get(),
                                         [job](int) {
                            times.append(elapsed.nsecsElapsed());
                            // Keep the implicitly shared string, parse after timing.
                            snapshots.append(job->property("snapshot").toString());
                        });
                        if (trace) {
                            check(s->property("totalCount").toInt() == 1);
                            stages = std::make_unique<F5Stages>(elapsed, job, s);
                        }
                        elapsed.start();
                    }
                    if (!click("copyStart")) return;
                    break;
                case 7:
                    if (qgetenv("F01_EXIT_AFTER_SYNC")=="eio") {
                        if (job->property("busy").toBool()) return;
                        const auto result=report();
                        const bool grouped=qgetenv("F01_POLICY")=="normal";
                        check(result["phase"].toInt()==5 && result["failed"].toInt()==(grouped ? 64 : 1));
                        check(result["copied"].toInt()==(grouped ? 0 : 63) && result["processed"].toInt()==64);
                        check(!job->property("canUndo").toBool() && !result["error"].toString().isEmpty());
                        fprintf(stderr,"PASS sync failure stopped after %d confirmed copies\n", grouped ? 0 : 63);
                        qApp->quit();
                        return;
                    }
                    if (qEnvironmentVariableIsSet("SLOW_DESTINATION")) {
                        static int previous = 0;
                        static bool intermediate = false;
                        const int copied = report()["copied"].toInt();
                        check(copied >= previous && copied <= 401);
                        if (copied > 0 && copied < 401) intermediate = true;
                        previous = copied;
                        if (!job->property("busy").toBool()) {
                            check(intermediate && copied == 401);
                            check(report()["windowItems"].toInt(-1)==0);
                            fprintf(stderr,"PASS monotonic progress on slow destination\n");
                        }
                    }
                    if (bench) {
                        if (job->property("busy").toBool()) return;
                        check(report()["copied"].toInt()==5000 && job->property("canUndo").toBool());
                        check(samples->size()>=2);
                        if (stages && !stages->observe(home+"/B")) return;
                        fprintf(stderr,"MEASURE copy windows=%d items=%d\n",
                            report()["copyWindows"].toInt(-1),report()["windowItems"].toInt(-1));
                        const auto wallMs = stages ? stages->pollNs / 1000000 : elapsed.elapsed();
                        stages.reset();
                        fprintf(stderr,"MEASURE copy 5000 files wall_ms=%lld snapshots=%lld\n",
                            static_cast<long long>(wallMs),static_cast<long long>(samples->size()));
                        check(times.size() == samples->size() && snapshots.size() == times.size());
                        delivery.reset();
                        fprintf(stderr, "MEASURE snapshot_ns");
                        for (const auto ns : times) fprintf(stderr, " %lld", static_cast<long long>(ns));
                        fprintf(stderr, "\n");
                        fprintf(stderr, "MEASURE progress");
                        for (const auto &snapshot : snapshots) {
                            const auto row = QJsonDocument::fromJson(snapshot.toUtf8()).object();
                            fprintf(stderr, " %d:%d:%d", row["presentedAt"].toInt(),
                                    row["checkedSources"].toInt(-1), row["processed"].toInt(-1));
                        }
                        fprintf(stderr, "\n");
                        snapshots.clear();
                        samples.reset();
                        qApp->quit();
                        break;
                    }
                    if (sleep) {
                        if (report()["copied"].toInt() < 1) return;
                        check(indexChildRunning());
                        check(job->property("busy").toBool());
                        send(true);
                        step = 19;
                        break;
                    }
                    if (!QFile::exists(home+"/B/first") || find("copyJob")->property("busy").toBool()) return;
                    if (qEnvironmentVariableIsSet("NOTIFY_ACTION")) break;
                    fprintf(stderr,"PASS Orthodox F5 copied to opposite pane\n");
                    qApp->quit();
                    break;
                case 20:
                    if (checkpoint->isEmpty() || report()["pauseStatus"].toString()!="paused") return;
                    check(sleeping() && w->property("sleepPausedCopy").toBool());
                    if (login->held()) return;
                    check(checkpoint->at(0).at(0).toBool() && checkpoint->at(0).at(2).toBool());
                    check(login->count==1 && !indexChildRunning());
                    // Even a direct idle request must not restart a sleeper.
                    check(QMetaObject::invokeMethod(find("indexedSearch"),"idle"));
                    held = report()["copied"].toInt();
                    frame("paused");
                    send(true);
                    break;
                case 21:
                    check(!indexChildRunning());
                    check(checkpoint->size()==1 && report()["copied"].toInt()==held);
                    send(false);
                    break;
                case 22:
                    if (report()["copied"].toInt() <= held || !login->held()) return;
                    check(login->count==2 && indexChildRunning());
                    check(!sleeping() && !job->property("pauseRequested").toBool());
                    check(click("copyPause"));
                    break;
                case 23:
                    if (report()["pauseStatus"].toString() != "paused") return;
                    send(true);
                    break;
                case 24:
                    if (checkpoint->size()<2 || login->held()) return;
                    check(checkpoint->at(1).at(2).toBool() && checkpoint->at(1).at(1)!=checkpoint->at(0).at(1));
                    check(checkpoint->at(1).at(0).toBool() && !w->property("sleepPausedCopy").toBool());
                    send(false);
                    break;
                case 25:
                    if (sleeping()) return;
                    check(job->property("pauseRequested").toBool() && click("copyPause"));
                    break;
                case 26:
                    if (job->property("busy").toBool()) return;
                    check(report()["copied"].toInt()==161);
                    check(login->count==3 && login->held() && indexChildRunning());
                    fprintf(stderr,"PASS idle index process drained and resumed twice\n");
                    fprintf(stderr,"PASS login1 delay descriptor released after drain and rearmed twice\n");
                    checkpoint.reset();
                    fprintf(stderr,"PASS login1 paused transfer, journal checkpoint, resumed and respected manual pause\n");
                    qApp->quit();
                    break;
                case 8:
                    if (qEnvironmentVariable("NOTIFY_ACTION") == "open") {
                        if (path != home+"/B") return;
                        frame("opened");
                        qApp->quit();
                    } else {
                        auto *button = visibleItem(w->contentItem(),"undoCopyButton");
                        if (!button || !button->property("text").toString().contains("Подтверд",Qt::CaseInsensitive)) return;
                        if (qEnvironmentVariableIsSet("LARGE_UNDO")) {
                            if (qEnvironmentVariableIsSet("EXPECT_RECOVERY") || qEnvironmentVariableIsSet("SLOW_DESTINATION")) {
                                const QString root=QString::fromLocal8Bit(qgetenv("FIXTURE"));
                                check(QFile::copy(root+"/state/hics-fm/undo.jsonl",root+"/before-undo.jsonl"));
                                if (qEnvironmentVariableIsSet("SLOW_DESTINATION")) {
                                    QFile ids(root+"/published.tsv");
                                    check(ids.open(QIODevice::NewOnly | QIODevice::WriteOnly));
                                    for (const auto &name : QDir(home+"/B").entryList(QDir::Files)) {
                                        struct stat info{};
                                        check(lstat(QFile::encodeName(home+"/B/"+name).constData(), &info)==0 && S_ISREG(info.st_mode));
                                        const auto line=QString("%1\t%2\t%3\t%4\n").arg(name).arg(major(info.st_dev))
                                            .arg(minor(info.st_dev)).arg(info.st_ino).toUtf8();
                                        check(ids.write(line)==line.size());
                                    }
                                    check(ids.flush());
                                }
                            }
                            if (qEnvironmentVariableIsSet("EXPECT_RECOVERY")) {
                                const auto summary=report();
                                check(summary["copyWindows"].toInt()==6 && summary["windowItems"].toInt()==337);
                                fprintf(stderr,"PASS recovered 337 files in 6 windows after strict prefix\n");
                            } else if (qEnvironmentVariableIsSet("EXPECT_GROUPED")) {
                                const auto summary=report();
                                fprintf(stderr,"MEASURE windows=%d items=%d\n",summary["copyWindows"].toInt(-1),summary["windowItems"].toInt(-1));
                                check(summary["copyWindows"].toInt()==7 && summary["windowItems"].toInt()==401);
                                fprintf(stderr,"PASS automatic 401 files in 7 windows\n");
                            }
                            const int expected = qEnvironmentVariableIsSet("NOTIFY_1024") ? 1024 : 401;
                            check(report()["copied"].toInt()==expected);
                            check(QFile::exists(home+"/B/first"));
                            for (int i=1;i<expected;++i) {
                                auto leaf = QString("/item-%1").arg(i);
                                QFile src(home+"/A"+leaf), dst(home+"/B"+leaf);
                                check(src.open(QIODevice::ReadOnly) && dst.open(QIODevice::ReadOnly));
                                check(src.readAll()==dst.readAll());
                            }
                        }
                        frame("confirm");
                        if (qEnvironmentVariableIsSet("REPLACE_UNDO")) {
                            check(QFile::rename(home+"/B/first",home+"/B/retained"));
                            QFile other(home+"/B/first");
                            check(other.open(QIODevice::NewOnly|QIODevice::WriteOnly));
                            check(other.write("foreign")==7);
                        }
                        check(click("undoCopyButton"));
                    }
                    break;
                case 9:
                    if (qEnvironmentVariableIsSet("REPLACE_UNDO")) {
                        if (job->property("busy").toBool()) return;
                        auto *status = visibleItem(w->contentItem(),"copyReportStatus");
                        if (!status || !job->property("reportError").toBool()) return;
                        check(status->property("text").toString().contains("Отмена остановлена"));
                        frame("refused");
                        qApp->quit();
                        break;
                    }
                    if (QFile::exists(home+"/B/first") || find("copyJob")->property("busy").toBool()) return;
                    check(QFile::exists(home+"/A/first"));
                    qApp->quit();
                    break;
                }
            }
            fprintf(stderr,"stage %d\n",step++);
            return;
        }
    });
    timer->start(qEnvironmentVariableIsSet("COPY_BENCH") ? 20 : 300);
}
Q_COREAPP_STARTUP_FUNCTION(run)
