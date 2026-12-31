#include "host.h"
#include "reply.h"
#include <QElapsedTimer>
#include <QGuiApplication>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
#include <array>
#include <memory>

class CountedHost : public MotionHost {
public:
    using MotionHost::componentComplete;
    int requests = 0;
    void scheduleUpdate() override {
        ++requests;
        MotionHost::scheduleUpdate();
    }
};

static bool deadlines(QQuickWindow &window) {
    auto timers = [&] {
        return window.findChildren<QTimer *>("motionReplyDeadlines", Qt::FindDirectChildrenOnly);
    };
    std::array<std::unique_ptr<MotionReply>,256> jobs;
    for (auto &job : jobs)
        job = std::make_unique<MotionReply>();
    if (!timers().isEmpty()) return false;
    int calls = 0;
    bool bad = false;
    QObject observer;
    for (size_t i=0; i<jobs.size(); ++i) {
        auto &job = jobs[i];
        const auto id = job->begin(window.contentItem());
        if (!job->defer(id,60000)) return false;
        QObject::connect(job.get(), &MotionReply::due, &observer, [&, i, id](QString ticket) {
            ++calls;
            if (ticket!=id || i!=0 || !jobs[0]) { bad = true; return; }
            if (calls==1) {
                jobs[1].reset();
                jobs[2]->cancel();
                bad = !jobs[0]->defer(ticket,0);
            } else {
                bad = !jobs[0]->accept(ticket);
            }
        });
        if (i<3 && !job->defer(id,i==0 ? 0 : 20)) return false;
    }
    if (timers().size()!=1 || !timers().first()->isActive()) return false;
    if (!QTest::qWaitFor([&] { return calls>=2; },1000)) return false;
    if (!timers().first()->isActive()) return false;
    for (auto &job : jobs) job.reset();
    QTest::qWait(40);
    qInfo()<<"256 recipients, due"<<calls<<"timers"<<timers().size();
    return !bad && calls==2 && timers().size()==1 && !timers().first()->isActive();
}

int main(int argc, char **argv) {
    QGuiApplication app(argc,argv);
    QQuickWindow empty, active;
    CountedHost idle, moving;
    auto attach = [](QQuickWindow &window, CountedHost &host) {
        window.resize(160,120);
        host.setParentItem(window.contentItem());
        host.componentComplete();
        window.show();
        return QTest::qWaitForWindowExposed(&window) && host.attached();
    };
    if (!attach(empty,idle) || !attach(active,moving)) return 1;
    if (!deadlines(active)) return 2;
    MotionScalar channel;
    if (!moving.track(&channel)) return 3;
    channel.setTarget(1);
    if (!QTest::qWaitFor([&]{return !channel.active();},2500) || channel.value()!=1
        || moving.requests==0 || moving.activeCount()!=0 || idle.requests!=0) return 4;
    const auto requests = moving.requests;
    const auto stats = moving.frameStats();
    channel.setTarget(1);
    QElapsedTimer elapsed;
    elapsed.start();
    QTest::qWait(5001);
    qInfo()<<"elapsed ms"<<elapsed.elapsed()<<"empty requests"<<idle.requests
           <<"moving requests"<<requests<<"extra"<<moving.requests-requests;
    if (elapsed.elapsed()<5000 || idle.requests || moving.requests!=requests
        || moving.frameStats()!=stats) return 5;
    channel.setTarget(0);
    return moving.requests<=requests || !QTest::qWaitFor([&]{ return !channel.active(); },2500)
        || channel.value()!=0 || idle.requests!=0;
}
