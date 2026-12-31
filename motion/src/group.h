#pragma once
#include <QPointer>
#include <QVariantMap>
#include <QtQml/qqmlregistration.h>
#include <hics/motion/spring.h>
#include <array>
#include <optional>
#include <QRectF>

class MotionGroup : public QObject {
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(QVariantMap snapshot READ snapshot NOTIFY changed FINAL)
    Q_PROPERTY(QString requestId READ requestId NOTIFY changed FINAL)
    Q_PROPERTY(bool running READ running NOTIFY changed FINAL)
public:
    explicit MotionGroup(QObject *parent = nullptr);
    ~MotionGroup() override;
    QVariantMap snapshot() const { return snapshot_; }
    QString requestId() const { return id_; }
    bool running() const { return running_; }
    Q_INVOKABLE QString retarget(const QVariantMap &targets, const QString &caption, int delayMs);
    Q_INVOKABLE QString retargetPath(QRectF initial, QRectF destination);
    Q_INVOKABLE void cancel();

signals:
    void changed();
    void finished(const QString &id, const QString &outcome);

private:
    friend class MotionHost;
    using Time = hics::motion::Clock::time_point;
    using Spring = hics::motion::Spring;
    enum Part { Geometry, Mask, Background, Text, Actions, Count };
    QString submit(Time now);
    void sample(Time now);
    void advance(Time now);
    void publish(Time now);
    void detach();
    void finish(Time now, const QString &result, bool notify = true);
    std::array<Spring, Count> parts_;
    // Window x/y and extent share the group clock and receipt.
    std::optional<std::array<Spring, 4>> path_;
    Time reveal_{};
    Time started_{};
    bool delayed_ = false, running_ = false;
    double textGoal_ = 0;
    QString id_, caption_;
    QVariantMap snapshot_;
    QPointer<QObject> owner_;
};
