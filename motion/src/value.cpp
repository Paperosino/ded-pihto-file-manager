#include "value.h"
#include "host.h"
#include <cmath>

MotionValue::MotionValue(QObject *parent) : MotionScalar(parent) {
    connect(&tokens_, &MotionTheme::changed, this, &MotionValue::refresh);
    connect(this, &MotionScalar::sampled, this, [this] {
        if (running_ != active()) {
            running_ = active();
            emit runningChanged();
        }
    });
}

void MotionValue::follow(MotionHost *host) {
    connect(host, &MotionHost::themeChanged, this, [this, host] { tokens_.setBase(host->theme()); });
    connect(host, &QObject::destroyed, this, [this] {
        if (!host_)
            tokens_.setBase(nullptr);
    });
    tokens_.setBase(host->theme());
}

void MotionValue::refresh() {
    static const char *keys[] = {"feedback", "compact", "spatial", "expansive", "settle"};
    setFrequency(tokens_.omega().value(keys[profile_]).toDouble());
}

void MotionValue::setProfile(MotionProfile::Name profile) {
    if (profile == profile_ || profile < MotionProfile::Feedback || profile > MotionProfile::Settle)
        return;
    profile_ = profile;
    QPointer<MotionValue> guard(this);
    refresh();
    if (guard)
        emit profileChanged();
}

void MotionValue::snap(double value) {
    if (disposing_ || !std::isfinite(value) || value < 0 || value > 1)
        return;
    if (value == target()) {
        skip();
        return;
    }
    const auto now = timestamp();
    spring_.snapFraction(now, value);
    presented_ = spring_.state();
    deadline_.restart(now);
    QPointer<MotionValue> guard(this);
    if (auto *owner = static_cast<MotionHost *>(host_.data())) {
        owner->begin(this, true);
    } else {
        emit sampled();
    }
    if (guard)
        emit targetChanged();
}
