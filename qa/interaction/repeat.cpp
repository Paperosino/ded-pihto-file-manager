#include <QGuiApplication>
#include <QQuickWindow>
#include <QQuickItem>
#include <QAbstractItemModel>
#include <QTimer>
#include <QTest>
#include <QElapsedTimer>

static void check(bool result, const char* message) {
    if (!result) {
        fprintf(stderr,"FAIL %s\n",message);
        exit(1);
    }
}

static void cadence(QObject *gate) {
    auto pass = [gate](double now, int key=Qt::Key_Down, int mods=0, bool repeat=true) {
        bool blocked=false;
        check(QMetaObject::invokeMethod(gate,"blocked",Q_RETURN_ARG(bool,blocked),
              Q_ARG(int,key),Q_ARG(int,mods),Q_ARG(bool,repeat),Q_ARG(double,now)), "gate method");
        return !blocked;
    };
    int last=-100, counts[3]={};
    for(int ms=0;ms<1900;++ms) {
        if(!pass(ms)) continue;
        check(ms-last>=17,"repeat faster than 60 Hz");
        last=ms;
        ++counts[ms<450?0:ms<900?1:2];
    }
    check(counts[0]==6 && counts[1]==12 && counts[2]>=58 && counts[2]<=60,"acceleration");
    check(pass(1900,Qt::Key_Up) && !pass(1901,Qt::Key_Up),"reverse");
    check(pass(1902,Qt::Key_Up,Qt::ShiftModifier),"modifier");
    check(pass(1903,Qt::Key_Up,Qt::ShiftModifier,false),"fresh press");
    check(pass(2900,Qt::Key_Up,Qt::ShiftModifier) && !pass(2920,Qt::Key_Up,Qt::ShiftModifier),"idle reset");
    puts("PASS repeat cadence acceleration reversal modifiers idle");
}

static void probe() {
    auto timer=new QTimer(qApp);
    QObject::connect(timer,&QTimer::timeout,timer,[] {
        for(auto window:QGuiApplication::allWindows()) {
            auto w=qobject_cast<QQuickWindow*>(window);
            if(!w || !w->isVisible()) continue;
            auto view=w->findChild<QQuickItem*>("folderView");
            auto model=w->findChild<QAbstractItemModel*>("folderModel");
            if(!view || !model || model->rowCount()!=100 || model->property("busy").toBool()) continue;
            auto index=[view]{return view->property("currentIndex").toInt();};
            auto key=[w](Qt::Key k){QTest::keyClick(w,k);};
            static int step=0;
            if(step++==0) {
                for(auto child:view->children()) {
                    if(child->metaObject()->indexOfMethod("blocked(int,int,bool,double)")>=0) {
                        cadence(child);
                        view->forceActiveFocus();
                        key(Qt::Key_End);
                        return;
                    }
                }
                check(false,"missing repeat gate");
            }
            if(step==2) {
                check(index()==99,"End");
                key(Qt::Key_Down);
                check(index()==99,"bottom clamp");
                key(Qt::Key_Home);
                return;
            }
            check(index()==0,"Home");
            key(Qt::Key_Up);
            check(index()==0,"top clamp");
            key(Qt::Key_Down);
            check(index()==1,"initial movement");
            QElapsedTimer clock;
            clock.start();
            for(int i=0;i<200;++i) {
                QKeyEvent e(QEvent::KeyPress,Qt::Key_Down,Qt::NoModifier,{},true);
                QCoreApplication::sendEvent(w,&e);
            }
            check(clock.elapsed()<70 && index()==1,"repeat burst moved cursor");
            key(Qt::Key_Down);
            check(index()==2,"distinct press");
            key(Qt::Key_Up);
            check(index()==1,"reverse movement");
            puts("PASS repeat list 100 rows Home End bounds burst fresh reverse");
            QCoreApplication::exit();
            return;
        }
    });
    timer->start(200);
}
Q_COREAPP_STARTUP_FUNCTION(probe)
