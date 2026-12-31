#pragma once
#include <QObject>
#include <QPointer>
#include <QtQml/qqmlregistration.h>
#include <hics/motion/spring.h>

class MotionScalar : public QObject {
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(double target READ target WRITE setTarget NOTIFY targetChanged FINAL)
    Q_PROPERTY(double value READ value NOTIFY sampled FINAL)
    Q_PROPERTY(double velocity READ velocity NOTIFY sampled FINAL)
    Q_PROPERTY(bool active READ active NOTIFY sampled FINAL)

public:
    using QObject::QObject;
    double target() const { return spring_.target(); }
    double value() const { return spring_.state().value; }
    double velocity() const { return spring_.state().velocity; }
    bool active() const { return spring_.active(); }
    void setTarget(double goal);
    Q_INVOKABLE void sample();

signals:
    void sampled();
    void targetChanged();

private:
    friend class MotionHost;
    QPointer<QObject> host_;
    hics::motion::Spring spring_{hics::motion::Clock::now()};
};
