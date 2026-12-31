#pragma once
#include "deadline.h"
#include <QObject>
#include <QPointer>
#include <QtQml/qqmlregistration.h>
#include <hics/motion/spring.h>

class MotionScalar : public QObject {
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(MotionPolicy::Purpose purpose READ purpose WRITE setPurpose NOTIFY purposeChanged FINAL)
    Q_PROPERTY(double frequency READ frequency WRITE setFrequency NOTIFY frequencyChanged FINAL)
    Q_PROPERTY(double target READ target WRITE setTarget NOTIFY targetChanged FINAL)
    Q_PROPERTY(double value READ value NOTIFY sampled FINAL)
    Q_PROPERTY(double velocity READ velocity NOTIFY sampled FINAL)
    Q_PROPERTY(bool active READ active NOTIFY sampled FINAL)

    Q_PROPERTY(QString requestId READ requestId NOTIFY requestIdChanged FINAL)

public:
    ~MotionScalar() override;
    MotionPolicy::Purpose purpose() const { return deadline_.purpose; }
    void setPurpose(MotionPolicy::Purpose purpose);
    QString requestId() const { return id_; }
    Q_INVOKABLE void cancel();
    Q_INVOKABLE void skip();
    explicit MotionScalar(QObject *parent = nullptr) : QObject(parent) {}
    double frequency() const { return spring_.frequency(); }
    void setFrequency(double frequency);
    double target() const { return spring_.target(); }
    double value() const { return presented_.value; }
    double velocity() const { return presented_.velocity; }
    bool active() const { return spring_.active(); }
    void setTarget(double goal);
    Q_INVOKABLE void sample();

signals:
    void purposeChanged();
    void requestIdChanged();
    void sampled();
    void frequencyChanged();
    void targetChanged();

protected:
    MotionScalar(hics::motion::Unit unit, QObject *parent, double frequency = 25.0)
        : QObject(parent), spring_(hics::motion::Clock::now(), unit, frequency) {}

private:
    friend class MotionHost;
    friend class MotionValue;
    friend class MotionDragArea;
    void releaseGesture(double value, double velocity, bool endpoint);
    MotionDeadline deadline_;
    hics::motion::Clock::time_point timestamp() const;
    void sampleAt(hics::motion::Clock::time_point now);
    void finish(const QString &outcome);
    void complete(const QString &outcome);
    QString id_;
    bool pending_ = false;
    bool disposing_ = false;
    QPointer<QObject> host_;
    // Integrate every command, expose only the most recent presentation sample.
    hics::motion::State presented_;
    hics::motion::Spring spring_{hics::motion::Clock::now()};
};

class MotionCoordinate : public MotionScalar {
    Q_OBJECT
    QML_ELEMENT

public:
    explicit MotionCoordinate(QObject *parent = nullptr)
        : MotionScalar(hics::motion::Unit::LogicalPixel, parent) {}
};

// Only this channel may continue visually under Reduced.
class MotionOpacity : public MotionScalar {
    Q_OBJECT
    QML_ELEMENT

public:
    using MotionScalar::MotionScalar;
};
