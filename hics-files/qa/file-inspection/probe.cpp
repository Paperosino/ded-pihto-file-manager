#include <QGuiApplication>
#include <QQuickWindow>
#include <QQuickItem>
#include <QTimer>
#include <QTest>
#include <QImage>

static void start() {
    auto timer=new QTimer(qApp);
    QTimer::singleShot(20000,qApp,[]{std::_Exit(98);});
    QObject::connect(timer,&QTimer::timeout,timer,[]{
        static int step=0;
        for(auto window:QGuiApplication::allWindows()) {
            auto w=qobject_cast<QQuickWindow*>(window);
            if(!w || !w->isVisible()) continue;
            auto model=w->findChild<QObject*>("folderModel");
            auto view=w->findChild<QQuickItem*>("folderView");
            if(!view || !model || model->property("busy").toBool() || model->property("totalCount").toInt()!=1) continue;
            auto check=[](bool ok){if(!ok){fprintf(stderr,"FAIL step %d\n",step);std::_Exit(30+step);}};
            if(!step){
                if(qEnvironmentVariableIsSet("NARROW")) w->resize(640,480);
                view->forceActiveFocus();
                check(QMetaObject::invokeMethod(model,"selectRow",Q_ARG(int,0),Q_ARG(int,0)));
            } else if(step==1) {
                QTest::keyClick(w,Qt::Key_Return,Qt::AltModifier);
            } else {
                auto dialog=w->findChild<QObject*>("propertiesDialog");
                auto meta=w->findChild<QObject*>("propertiesModel");
                if(!dialog || !dialog->property("opened").toBool() || !meta || meta->property("busy").toBool()) return;
                auto item=[&](const char *name){return w->findChild<QQuickItem*>(name);};
                auto button=item("propertiesChecksumButton");
                auto result=item("propertiesChecksum");
                auto shared=item("propertiesSharedBlocks");
                auto scroll=item("propertiesScroll");
                check(button && result && shared && scroll && button->isVisible());
                auto flick=scroll->property("contentItem").value<QQuickItem*>();
                check(flick);
                auto reveal=[&](QQuickItem* it){
                    double offset=it->mapToItem(flick,QPointF()).y()+flick->property("contentY").toDouble();
                    flick->setProperty("contentY",qBound(0.,offset-32.,qMax(0.,flick->property("contentHeight").toDouble()-flick->height())));
                };
                auto inside=[&](QQuickItem* it){
                    auto r=it->mapRectToItem(flick,it->boundingRect());
                    return it->isVisible() && r.width()>0 && r.height()>0 && flick->boundingRect().adjusted(-1,-1,1,1).contains(r);
                };
                if(step==2){
                    check(meta->property("checksum").toString().isEmpty() && !result->isVisible() && !meta->property("checking").toBool());
                    check(shared->isVisible()==qEnvironmentVariableIsSet("SHARED"));
                    reveal(shared->isVisible()?shared:button);
                } else if(step==3){
                    if(shared->isVisible()){
                        check(inside(shared) && !shared->property("value").toString().isEmpty());
                        check(w->grabWindow().save("shared.png"));
                    }
                    reveal(button);
                } else if(step==4){
                    check(inside(button));
                    if(qEnvironmentVariableIsSet("KEYBOARD")){
                        button->forceActiveFocus();
                        QTest::keyClick(w,Qt::Key_Space);
                    } else {
                        auto point=button->mapToScene(button->boundingRect().center()).toPoint();
                        QTest::mouseMove(w,point);
                        QTest::mouseClick(w,Qt::LeftButton,Qt::NoModifier,point);
                    }
                } else if(step==5){
                    if(!result->isVisible())return;
                    check(result->property("value").toString()==qEnvironmentVariable("EXPECTED"));
                    reveal(button);
                } else {
                    check(inside(result) && inside(button));
                    check(w->grabWindow().save("checksum.png"));
                    fprintf(stderr,"PASS file properties shared=%d input=%s crc=%s\n",shared->isVisible(),
                        qEnvironmentVariableIsSet("KEYBOARD")?"keyboard":"mouse",qgetenv("EXPECTED").constData());
                    qApp->quit();
                }
            }
            fprintf(stderr,"stage %d\n",step++);
            return;
        }
    });
    timer->start(200);
}
Q_COREAPP_STARTUP_FUNCTION(start)
