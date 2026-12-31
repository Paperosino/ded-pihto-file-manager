#include "host.h"
#include "offset.h"
#include <QEvent>
#include <QGuiApplication>
#include <QQuickWindow>
#include <array>
#include <cmath>

class ManualHost : public MotionHost {
public:
    using MotionHost::componentComplete;
    int updates = 0;
    void scheduleUpdate() override {
        ++updates;
        MotionHost::scheduleUpdate();
    }
    mutable int reads = 0;
    Time at{};
    Time readTime() const override {
        ++reads;
        return at;
    }
};

using namespace std::chrono_literals;
using Trace = std::array<hics::motion::State, 12>;

static bool run(int hz, Trace &trace) {
    QQuickWindow window;
    window.show();
    ManualHost host;
    host.setParentItem(window.contentItem());
    host.componentComplete();
    MotionScalar a, b;
    MotionGroup group;
    if (!host.track(&a) || !host.track(&b) || !host.trackGroup(&group))
        return false;
    a.setTarget(1);
    b.setTarget(1);
    group.retarget({{"geometry", 1}, {"mask", 1}, {"text", 1}, {"actions", 1}, {"background", 1}},
                   "ready", 0);
    auto step = [&] {
        host.reads = 0;
        return QMetaObject::invokeMethod(&window, "afterAnimating", Qt::DirectConnection)
            && host.reads == 1 && std::isfinite(a.value()) && std::isfinite(a.velocity())
            && a.value() == b.value() && a.velocity() == b.velocity()
            && a.value() == group.snapshot()["geometry"].toDouble();
    };
    if (!step() || a.value() != 0 || a.velocity() != 0)
        return false;
    for (int i = 1; i <= hz; ++i) {
        const auto ns = 1000000000LL * i / hz;
        host.at = hics::motion::Clock::time_point(std::chrono::nanoseconds(ns));
        if (!step())
            return false;
        if (i == hz / 12) {
            const auto x = a.value(), v = a.velocity();
            const auto frame = group.snapshot();
            if (frame["timeNs"].toLongLong() != ns || !(x > 0 && v > 0) || !step()
                || a.value() != x || a.velocity() != v || host.clockRegressions())
                return false;
            host.at -= 5ms;
            if (!step() || a.value() != x || a.velocity() != v || group.snapshot() != frame
                || host.clockRegressions() != 1)
                return false;
            host.at += 5ms;
        }
        if (i % (hz / 12) == 0)
            trace[i / (hz / 12) - 1] = {a.value(), a.velocity()};
    }
    return host.clockRegressions() == 1 && !a.active() && !b.active() && !group.running()
        && a.value() == 1 && a.velocity() == 0 && host.completedCount() == "3";
}

static bool droppedFrame(std::chrono::milliseconds gap) {
    QQuickWindow window;
    window.show();
    ManualHost host;
    host.setParentItem(window.contentItem());
    host.componentComplete();
    MotionScalar scalar;
    MotionGroup group;
    if (!host.track(&scalar) || !host.trackGroup(&group))
        return false;
    scalar.setTarget(1);
    group.retarget({{"geometry", 1}, {"mask", 1}, {"text", 1}, {"actions", 1}, {"background", 1}},
                   "ready", 0);
    int samples = 0, snapshots = 0;
    QObject::connect(&scalar, &MotionScalar::sampled, [&] { ++samples; });
    QObject::connect(&group, &MotionGroup::changed, [&] { ++snapshots; });
    for (auto elapsed : {40ms, 40ms + gap, 40ms + gap, 41ms + gap}) {
        host.at = hics::motion::Clock::time_point(elapsed);
        samples = snapshots = host.reads = 0;
        if (!QMetaObject::invokeMethod(&window, "afterAnimating", Qt::DirectConnection))
            return false;
        QCoreApplication::sendPostedEvents(nullptr, QEvent::MetaCall);
        // Closed form from rest at time zero, independent of previous samples.
        const double t = std::chrono::duration<double>(elapsed).count();
        const double x = 1 - (1 + 25 * t) * std::exp(-25 * t);
        const double v = 625 * t * std::exp(-25 * t);
        const auto frame = group.snapshot();
        if (samples != 1 || snapshots != 1 || host.reads != 1
            || !(std::abs(scalar.value() - x) <= 1e-12 && std::abs(scalar.velocity() - v) <= 1e-12)
            || frame["geometry"].toDouble() != scalar.value()
            || frame["timeNs"].toLongLong() != elapsed.count() * 1000000)
            return false;
        const auto stats = host.frameStats();
        if (stats["sampledCount"].toInt() != 2 || host.activeCount() != 2)
            return false;
        if (elapsed == 41ms + gap && (stats["frames"].toInt() != 4 || stats["intervalMs"].toDouble() != 1))
            return false;
        if (elapsed == 41ms + gap)
            qInfo() << "gap ms" << gap.count() << "next x/v" << scalar.value() << scalar.velocity();
    }
    return !host.clockRegressions();
}

static bool settles(MotionScalar &channel, double goal, double distance, double speed) {
    QQuickWindow window;
    window.show();
    ManualHost host;
    host.setParentItem(window.contentItem());
    host.componentComplete();
    if (!host.track(&channel))
        return false;
    int samples = 0;
    QObject::connect(&channel, &MotionScalar::sampled, &host, [&] { ++samples; });
    channel.setTarget(goal);
    bool fastNearGoal = false;
    auto frame = [&] {
        host.at += 1ms;
        host.updates = 0;
        return QMetaObject::invokeMethod(&window, "afterAnimating", Qt::DirectConnection);
    };
    for (int ms = 1; ms <= 1000; ++ms) {
        if (!frame())
            return false;
        const double t = ms / 1000.0;
        const double error = std::abs(goal) * (1 + 25*t) * std::exp(-25*t);
        const double velocity = std::abs(goal) * 625*t * std::exp(-25*t);
        if (error <= distance && velocity > speed)
            fastNearGoal = true;
        if (error > distance || velocity > speed) {
            if (!channel.active() || host.updates != 1)
                return false;
            continue;
        }
        if (!fastNearGoal || channel.active() || channel.value() != goal || channel.velocity() != 0
            || host.updates || host.completedCount() != "1")
            return false;
        const auto count = samples;
        for (int n = 0; n < 60; ++n)
            if (!frame() || host.updates || samples != count || channel.active())
                return false;
        qInfo() << "settled" << goal << "at ms" << ms << "idle frames" << 60;
        return true;
    }
    return false;
}

// The last displayed sample is deliberately stale. Neither the old pixels nor
// the supplied initial rectangle may determine the next trajectory.
static bool reverseBetweenFrames() {
    QQuickWindow window;
    window.show();
    ManualHost host;
    host.setParentItem(window.contentItem());
    host.componentComplete();
    MotionScalar scalar;
    MotionGroup path;
    if (!host.track(&scalar) || !host.trackGroup(&path))
        return false;
    const QRectF from(220, 30, 180, 40), to(20, 90, 60, 120);
    const auto request = path.morphPath(from, to, 25);
    scalar.setTarget(1);
    auto frame = [&](auto elapsed) {
        host.at = hics::motion::Clock::time_point(elapsed);
        return QMetaObject::invokeMethod(&window, "afterAnimating", Qt::DirectConnection);
    };
    if (request.isEmpty() || !frame(17ms))
        return false;
    const auto stale = path.snapshot()["windowRect"].toRectF();
    const double displayed = scalar.value();
    // Positive root of (1 + 25t) exp(-25t) = 1/2 rounded to nanoseconds.
    constexpr auto half = 67133880ns;
    const double t = std::chrono::duration<double>(half).count();
    const double x = 1 - (1 + 25*t)*std::exp(-25*t);
    const double v = 625*t*std::exp(-25*t);
    if (std::abs(x-0.5)>1e-8 || displayed>=0.1)
        return false;
    host.at = hics::motion::Clock::time_point(half);
    scalar.setTarget(0);
    const auto reversed = path.morphPath(stale, from, 25);
    if (reversed.isEmpty() || reversed==request || scalar.value()!=displayed)
        return false;
    auto matches = [&](auto elapsed, double value, double speed) {
        const auto snapshot = path.snapshot();
        const auto rect = snapshot["windowRect"].toRectF();
        const auto origin = snapshot["originVelocity"].toPointF();
        const auto size = snapshot["sizeVelocity"].toPointF();
        auto axis = [&](double position, double velocity, double start, double span) {
            return std::abs(position-start-span*value)<1e-8
                && std::abs(velocity-span*speed)<1e-8;
        };
        return snapshot["timeNs"].toLongLong()==elapsed.count()
            && axis(rect.x(),origin.x(),220,-200) && axis(rect.y(),origin.y(),30,60)
            && axis(rect.width(),size.x(),180,-120) && axis(rect.height(),size.y(),40,80);
    };
    if (!matches(half,x,v))
        return false;
    for (auto delta : {16ms, 48ms, 120ms}) {
        const double dt = std::chrono::duration<double>(delta).count();
        const double expected = (x + (v+25*x)*dt)*std::exp(-25*dt);
        const double speed = (v - 25*(v+25*x)*dt)*std::exp(-25*dt);
        if (!frame(half+delta) || !matches(half+delta,expected,speed)
            || std::abs(scalar.value()-expected)>1e-10 || std::abs(scalar.velocity()-speed)>1e-10)
            return false;
    }
    qInfo() << "reverse between frames" << displayed << x << v << scalar.value();
    return frame(half+1s) && !scalar.active() && scalar.value()==0
        && matches(half+1s,0,0);
}

static bool redirect() {
    QQuickWindow window;
    window.resize(640, 380);
    window.show();
    ManualHost host;
    host.setParentItem(window.contentItem());
    host.componentComplete();
    MotionGroup group;
    if (!host.trackGroup(&group))
        return false;
    QQuickItem layer(window.contentItem());
    layer.setPosition({40, 30});
    const auto first = layer.mapRectToScene({8.125, 12, 72, 60});
    const auto last = layer.mapRectToScene({window.width() - 210.0, 130, 140, 90});
    const auto id = group.retargetPath(first, last);
    auto step = [&](auto elapsed) {
        host.at = hics::motion::Clock::time_point(elapsed);
        return QMetaObject::invokeMethod(&window, "afterAnimating", Qt::DirectConnection);
    };
    auto rect = [&] { return group.snapshot()["windowRect"].toRectF(); };
    auto features = [](QRectF r) {
        return std::array{r.left(), r.top(), r.right(), r.bottom(), r.center().x(), r.center().y()};
    };
    if (id.isEmpty() || rect() != first || !step(60ms - 1us))
        return false;
    const auto before = features(rect());
    if (!step(60ms))
        return false;
    const auto frame = group.snapshot();
    const auto at = features(rect());
    const auto v = frame["originVelocity"].toPointF(), size = frame["sizeVelocity"].toPointF();
    const auto velocity = features(QRectF(v, QSizeF(size.x(), size.y())));
    window.resize(390, 510);
    layer.setPosition({9, 41});
    const auto goal = layer.mapRectToScene({17, window.height() - 170.0, 56, 44});
    const auto next = group.retargetPath(layer.mapRectToScene({1, 2, 3, 4}), goal);
    const auto updated = group.snapshot();
    if (next.isEmpty() || next == id || host.outcome(id) != "Superseded"
        || features(rect()) != at || updated["originVelocity"].toPointF() != v
        || updated["sizeVelocity"].toPointF() != size || !step(60ms + 1us))
        return false;
    const auto after = features(rect());
    double maxError = 0;
    for (size_t i = 0; i < at.size(); ++i) {
        const double left = (at[i] - before[i]) * 1e6;
        const double right = (after[i] - at[i]) * 1e6;
        if (!(std::abs(velocity[i]) > 1 && std::abs(left - velocity[i]) < 0.3
              && std::abs(right - velocity[i]) < 0.3))
            return false;
        maxError = std::max({maxError, std::abs(left - velocity[i]), std::abs(right - velocity[i])});
    }
    qInfo() << "redirect max one-sided velocity error px/s" << maxError;
    return step(1s) && rect() == goal && !group.running() && host.outcome(next) == "Settled";
}

class SlowScalar : public MotionScalar {
public:
    SlowScalar() : MotionScalar(hics::motion::Unit::Fraction, nullptr, 0.001) {}
};

static bool deadline(MotionPolicy::Purpose purpose) {
    QQuickWindow window;
    window.show();
    ManualHost host;
    host.setParentItem(window.contentItem());
    host.componentComplete();
    SlowScalar slow;
    MotionScalar normal;
    MotionGroup group, path;
    if (!host.track(&slow) || !host.track(&normal) || !host.trackGroup(&group) || !host.trackGroup(&path))
        return false;
    slow.setPurpose(purpose);
    group.setPurpose(purpose);
    path.setPurpose(purpose);
    slow.setTarget(1);
    normal.setTarget(1);
    const auto id = slow.requestId();
    const QVariantMap goals{{"geometry", 1}, {"mask", 1}, {"text", 1}, {"actions", 1}, {"background", 1}};
    const auto caption = group.retarget(goals, "late", 5000);
    const QRectF goal(1e20, 2, 20, 30);
    const auto route = path.retargetPath({}, goal);
    auto step = [&](auto elapsed) {
        host.at = hics::motion::Clock::time_point(elapsed);
        host.updates = 0;
        return QMetaObject::invokeMethod(&window, "afterAnimating", Qt::DirectConnection);
    };
    if (!step(1499ms) || !slow.active() || !group.running() || !path.running()
        || host.outcome(normal.requestId()) != "Settled")
        return false;
    slow.setTarget(1);
    if (group.retarget(goals, "late", 5000) != caption || path.retargetPath({}, goal) != route
        || slow.requestId() != id || !step(1500ms))
        return false;
    if (purpose != MotionPolicy::Transition)
        return step(2000ms) && slow.active() && group.running() && path.running()
            && host.completedCount() == "1" && host.updates == 1;
    if (host.updates || slow.active() || slow.value() != 1 || slow.velocity() != 0
        || path.running() || path.snapshot()["windowRect"].toRectF() != goal
        || group.running() || group.snapshot()["text"].toDouble() != 1
        || host.outcome(id) != "Skipped" || host.outcome(route) != "Skipped"
        || host.outcome(caption) != "Skipped" || host.completedCount() != "4")
        return false;
    if (!step(1600ms) || host.updates || host.completedCount() != "4")
        return false;
    slow.setTarget(0);
    const auto old = slow.requestId();
    if (!step(3000ms))
        return false;
    slow.setTarget(0.5);
    return host.outcome(old) == "Superseded" && step(3100ms) && slow.active()
        && step(4600ms) && !slow.active() && slow.value() == 0.5 && host.updates == 0
        && host.completedCount() == "6";
}

static bool reducedOpacity() {
    QQuickWindow window;
    window.show();
    ManualHost host;
    host.setParentItem(window.contentItem());
    host.componentComplete();
    host.setPolicy(MotionPolicy::Reduced);
    MotionOpacity opacity;
    MotionCoordinate position;
    MotionOffset offset;
    MotionGroup path;
    offset.setChannel(&opacity);
    if (offset.channel() || !host.track(&opacity) || !host.track(&position) || !host.trackGroup(&path))
        return false;
    auto frame = [&](auto elapsed) {
        host.at = hics::motion::Clock::time_point(elapsed);
        host.updates = 0;
        return QMetaObject::invokeMethod(&window, "afterAnimating", Qt::DirectConnection);
    };
    position.setTarget(120);
    const QRectF target(120, 80, 55, 60);
    path.retargetPath({0, 0, 10, 10}, target);
    if (position.active() || position.value() != 120 || path.running() || host.updates
        || path.snapshot()["windowRect"].toRectF() != target)
        return false;
    opacity.setTarget(1);
    if (!opacity.active() || !host.updates || !frame(40ms) || opacity.value() != 0.5
        || !frame(79ms) || !opacity.active() || !(opacity.value() > 0.98 && opacity.value() < 1)
        || !frame(80ms) || opacity.active() || opacity.value() != 1 || opacity.velocity() || host.updates)
        return false;
    opacity.setTarget(0);
    if (!frame(120ms) || opacity.value() != 0.5)
        return false;
    const auto old = opacity.requestId();
    opacity.setTarget(1);
    if (host.outcome(old) != "Superseded" || !frame(160ms) || opacity.value() != 0.75)
        return false;
    host.setPolicy(MotionPolicy::Off);
    if (opacity.active() || opacity.value() != 1 || host.outcome(opacity.requestId()) != "Skipped")
        return false;
    opacity.setTarget(0);
    host.setPolicy(MotionPolicy::Full);
    return frame(300ms) && !host.updates && opacity.value() == 0 && !opacity.active()
        && host.completedCount() == host.issuedCount();
}

int main(int argc, char **argv) {
    QGuiApplication app(argc, argv);
    for (auto purpose : {MotionPolicy::Transition, MotionPolicy::Gesture,
                         MotionPolicy::WaitingForData, MotionPolicy::LongOperation})
        if (!deadline(purpose))
            return 8;
    if (!reducedOpacity())
        return 9;
    if (!reverseBetweenFrames())
        return 10;
    if (!redirect())
        return 7;
    MotionScalar fraction;
    MotionCoordinate coordinate;
    if (!settles(fraction, 1, 0.002, 0.02) || !settles(coordinate, -125, 0.25, 2))
        return 5;
    using namespace hics::motion;
    for (auto unit : {Unit::Fraction, Unit::LogicalPixel}) {
        Spring slow({}, unit, 1.0);
        if (slow.retarget({}, 1) != Step::running
            || slow.advance(Clock::time_point(1ms)) != Step::running)
            return 6;
    }
    for (auto gap : {16ms, 80ms, 250ms})
        if (!droppedFrame(gap))
            return 4;
    Trace base{}, candidate{};
    if (!run(60, base))
        return 1;
    for (int hz : {120, 144}) {
        if (!run(hz, candidate))
            return 2;
        double dx = 0, dv = 0;
        for (size_t i = 0; i < base.size(); ++i) {
            dx = std::max(dx, std::abs(base[i].value - candidate[i].value));
            dv = std::max(dv, std::abs(base[i].velocity - candidate[i].velocity));
        }
        qInfo() << hz << "Hz vs 60 Hz max error" << dx << dv;
        if (dx > 1e-12 || dv > 1e-12)
            return 3;
    }
}
