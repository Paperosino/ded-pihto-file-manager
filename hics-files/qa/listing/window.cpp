#include <QUrl>
#include <QAbstractItemModel>
#include <QElapsedTimer>
#include <QFile>
#include <QGuiApplication>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTimer>
#include <algorithm>
#include <cstdio>
#include <cstdlib>

static void check(bool valid, const char *reason) {
    if (!valid) {
        fprintf(stderr, "FAIL metadata window: %s\n", reason);
        std::_Exit(42);
    }
}
static qint64 rss(const char *field = "VmRSS:") {
    QFile f("/proc/self/status");
    check(f.open(QIODevice::ReadOnly), "RSS unavailable");
    for (auto line : f.readAll().split('\n'))
        if (line.startsWith(field)) return line.simplified().split(' ').at(1).toLongLong();
    return -1;
}

static void probe() {
    auto timer = new QTimer(qApp);
    QObject::connect(timer, &QTimer::timeout, timer, [timer] {
        static QElapsedTimer clock;
        static int stage = 0, delivered = 0, batches = 0;
        static qint64 baseline = 0, frame = 0, deliveredPeak = 0;
        static QString selected;
        static quint64 originalId=0;
        static bool moved=false, priority=false;
        static QVector<qint64> intervals;
        static qint64 previous=0;
        static const int n = qEnvironmentVariableIntValue("COUNT");
        static const bool lazy = n > 5000 && qEnvironmentVariableIntValue("FIELD") == 0;
        for (auto *window : QGuiApplication::allWindows()) {
            auto *w = qobject_cast<QQuickWindow *>(window);
            if (!w || !w->isVisible()) continue;
            auto *m = w->findChild<QAbstractItemModel *>("folderModel");
            if (!m) continue;
            const auto roles = m->roleNames();
            auto role = [m,roles](int i,const char *name) {
                const auto key = roles.key(name,-1);
                check(key >= 0,"missing role");
                return m->index(i,0).data(key);
            };
            if (stage==1 && lazy && n>=10000 && delivered>=5120 && !moved) {
                auto list = w->findChild<QQuickItem *>("listViewport");
                check(list && QMetaObject::invokeMethod(list,"positionViewAtIndex",Q_ARG(int,700),Q_ARG(int,0)),"scroll");
                moved=true;
            }
            if (m->property("busy").toBool()) continue;
            if (stage == 0) {
                if (m->rowCount()!=1) continue;
                QObject::connect(m,&QAbstractItemModel::dataChanged,timer,
                    [role](const QModelIndex &a,const QModelIndex &b,const QList<int>&) {
                    if(moved && a.row()<=700 && b.row()>=700 &&
                       role(700,"sizeBytes").toString()==QString::number(700%11) &&
                       role(1200,"sizeBytes").toString().isEmpty()) priority=true;
                });
                QObject::connect(w,&QQuickWindow::frameSwapped,timer,[w] {
                    if (delivered && !frame) frame=clock.nsecsElapsed();
                    if (stage==3) {
                        auto now=clock.nsecsElapsed();
                        if(previous) intervals.append(now-previous);
                        previous=now;
                        if(intervals.size()==100) {
                            std::sort(intervals.begin(), intervals.end());
                            printf("MEASURE 100 scroll frames p99_ns=%lld\n",static_cast<long long>(intervals.at(98)));
                            stage=4;
                            return;
                        }
                        auto list=w->findChild<QQuickItem *>("listViewport");
                        check(list && list->setProperty("contentY",list->property("contentY").toReal()+43),"scroll step");
                        w->update();
                    }
                });
                QObject::connect(m,&QAbstractItemModel::rowsInserted,timer,
                    [m,role](const QModelIndex &,int first,int last){
                    if (stage!=1) return;
                    check(first==delivered && last>=first && last-first<1024,"noncontiguous batch");
                    for (int i=first;i<=last;++i)
                        check(role(i,"mime").toString()==(role(i,"sizeBytes").toString()=="0" ? "application/x-zerosize":"text/plain"),"wrong MIME at delivery");
                    if (!first) {
                        fprintf(stderr,"sort=%d head=%s tail=%s\n",m->property("sortField").toInt(),
                            qPrintable(role(0,"name").toString()),qPrintable(role(200,"sizeBytes").toString()));
                        check(last>=200,"short initial batch");
                        for(int i=0;i<200;++i) {
                            check(!role(i,"sizeBytes").toString().isEmpty(),"missing visible size");
                            check(!role(i,"mime").toString().isEmpty(),"stale MIME fingerprint");
                        }
                        check(role(200,"sizeBytes").toString().isEmpty()==lazy,"threshold or eager sort");
                    }
                    delivered=last+1;
                    ++batches;
                });
                baseline=rss();
                check(baseline>0,"invalid initial RSS");
                clock.start();
                stage=1;
                bool ok=false;
                const auto path=qEnvironmentVariable("HOME")+"/items";
                check(QMetaObject::invokeMethod(m,"openDirectory",Q_RETURN_ARG(bool,ok),Q_ARG(QString,path)) && ok,"navigation");
                return;
            }
            if(stage==1) {
                check(delivered==n && m->rowCount()==n,"row count");
                check(m->property("sortField").toInt()==qEnvironmentVariableIntValue("FIELD"),"wrong sort");
                deliveredPeak=rss("VmHWM:");
                selected=role(24,"entryUri").toString();
                check(!selected.isEmpty(),"missing URI");
                check(QMetaObject::invokeMethod(m,"selectRow",Q_ARG(int,24),Q_ARG(int,0)),"select");
                stage=2;
                return;
            }
            if(stage==5 || stage==6) {
                if(m->property("refreshing").toBool() || m->rowCount()!=n) return;
                const auto path=qEnvironmentVariable("HOME")+"/items/zz-renamed.txt";
                if(QUrl(role(n-1,"entryUri").toString()).toLocalFile()!=path) return;
                const auto current=role(n-1,"entryId").toULongLong();
                if(stage==5) {
                    check(current==originalId && role(n-1,"isSelected").toBool(),"lost selected rename");
                    // Retain the old inode outside the watched directory so reuse is impossible.
                    check(QFile::rename(path,qEnvironmentVariable("HOME")+"/held"),"hold source");
                    QFile replacement(path);
                    check(replacement.open(QIODevice::WriteOnly|QIODevice::NewOnly)
                          && replacement.write("replacement")==11,"create replacement");
                    replacement.close();
                    stage=6;
                    check(QMetaObject::invokeMethod(m,"refresh"),"refresh replacement");
                    return;
                }
                if(role(n-1,"sizeBytes").toString()!="11") return;
                check(current && current!=originalId && !role(n-1,"isSelected").toBool(),"replacement inherited selection");
                puts("PASS selected rename and same-path replacement");
                stage=4;
                return;
            }
            if(stage==3) return;
            if(stage==4) {
                timer->stop();
                QCoreApplication::quit();
                return;
            }
            if (m->property("refreshing").toBool() || !frame ||
                role(n-1,"sizeBytes").toString().isEmpty()) return;
            if(lazy && n>=10000) {
                check(priority,"scrolled row did not precede background refresh");
                puts("PASS viewport metadata before full refresh");
            }
            check(m->rowCount()==n,"refresh lost rows");
            if (qEnvironmentVariableIntValue("FIELD")==2) check(!lazy,"time sort needs complete keys");
            check(role(24,"entryUri").toString()==selected && role(24,"isSelected").toBool(),"selection changed");
            for(int i=0;i<n;++i) {
                const auto name=QUrl(role(i,"entryUri").toString()).fileName();
                bool parsed=false;
                const int number=name.left(6).toInt(&parsed);
                check(parsed && number>=0 && number<n,"unexpected name");
                check(role(i,"sizeBytes").toString()==QString::number(number%11),"wrong final size");
                check(role(i,"mime").toString()==(number%11 ? "text/plain":"application/x-zerosize"),"wrong final MIME");
                if(qEnvironmentVariableIntValue("FIELD")==2) {
                    check(role(i,"modified").toLongLong()==1700000000+n-number,"wrong timestamp");
                    check(number==n-1-i,"wrong chronological order");
                }
                if(lazy) check(number==i,"wrong name order");
                else if (qEnvironmentVariableIntValue("FIELD")==1 && i)
                    check(role(i-1,"size").toLongLong()<=number%11,"wrong size order");
            }
            check(w->grabWindow().save(qEnvironmentVariable("FRAME")),"frame");
            const auto peak=rss("VmHWM:");
            check(deliveredPeak>0 && peak>=deliveredPeak && rss()>0,"invalid memory trace");
            printf("MEASURE memory rows=%d baseline_kib=%lld delivery_hwm_kib=%lld final_hwm_kib=%lld\n",
                   n,static_cast<long long>(baseline),static_cast<long long>(deliveredPeak),static_cast<long long>(peak));
            printf("PASS metadata window rows=%d batches=%d lazy=%d frame_ns=%lld rss_delta_kib=%lld\n",
                   n,batches,int(lazy),static_cast<long long>(frame),static_cast<long long>(rss()-baseline));
            if(n==10000 && lazy) {
                originalId=role(24,"entryId").toULongLong();
                check(originalId && QFile::rename(QUrl(selected).toLocalFile(),
                    qEnvironmentVariable("HOME")+"/items/zz-renamed.txt"),"rename selected");
                stage=5;
                check(QMetaObject::invokeMethod(m,"refresh"),"refresh rename");
                return;
            }
            if(n==100000) {
                stage=3;
                w->update();
                return;
            }
            timer->stop();
            QCoreApplication::quit();
            return;
        }
    });
    timer->start(5);
}
Q_COREAPP_STARTUP_FUNCTION(probe)
