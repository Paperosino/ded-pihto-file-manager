#pragma once
#include "scalar.h"
#include "theme.h"

namespace MotionProfile {
Q_NAMESPACE
QML_ELEMENT
enum Name { Feedback, Compact, Spatial, Expansive, Settle };
Q_ENUM_NS(Name)
}

class MotionHost;
class MotionValue : public MotionScalar {
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(bool running READ active NOTIFY runningChanged FINAL)
    Q_PROPERTY(MotionProfile::Name profile READ profile WRITE setProfile NOTIFY profileChanged FINAL)

public:
    explicit MotionValue(QObject *parent = nullptr);
    MotionProfile::Name profile() const { return profile_; }
    void setProfile(MotionProfile::Name profile);
    Q_INVOKABLE void retarget(double value) { setTarget(value); }
    Q_INVOKABLE void snap(double value);
    Q_INVOKABLE void settle() { finish(QStringLiteral("Settled")); }

signals:
    void runningChanged();
    void profileChanged();

private:
    friend class MotionHost;
    void follow(MotionHost *host);
    void refresh();
    MotionTheme tokens_;
    MotionProfile::Name profile_ = MotionProfile::Spatial;
    bool running_ = false;
};
