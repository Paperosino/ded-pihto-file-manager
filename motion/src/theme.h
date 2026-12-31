#pragma once
#include "policy.h"
#include <QPointer>
#include <QVariantMap>

class MotionTheme : public QObject {
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(MotionTheme *base READ base WRITE setBase NOTIFY changed FINAL)
    Q_PROPERTY(QVariantMap frequencies READ frequencies WRITE setFrequencies NOTIFY changed FINAL)
    Q_PROPERTY(QVariantMap appearance READ appearance WRITE setAppearance NOTIFY changed FINAL)
    Q_PROPERTY(QVariantMap omega READ omega NOTIFY changed FINAL)
    Q_PROPERTY(QVariantMap style READ style NOTIFY changed FINAL)
    Q_PROPERTY(MotionPolicy::Mode restriction READ restriction WRITE setRestriction NOTIFY changed FINAL)
    Q_PROPERTY(MotionPolicy::Mode effectiveRestriction READ effectiveRestriction NOTIFY changed FINAL)
public:
    using QObject::QObject;
    MotionTheme *base() const { return base_; }
    void setBase(MotionTheme *base);
    QVariantMap frequencies() const { return frequencies_; }
    void setFrequencies(QVariantMap values);
    QVariantMap appearance() const { return appearance_; }
    void setAppearance(const QVariantMap &values);
    QVariantMap omega() const;
    Q_INVOKABLE QString exportTokens() const;
    Q_INVOKABLE bool importTokens(const QString &json);
    QVariantMap style() const;
    MotionPolicy::Mode restriction() const { return restriction_; }
    void setRestriction(MotionPolicy::Mode mode);
    MotionPolicy::Mode effectiveRestriction() const;
signals:
    void changed();
private:
    QPointer<MotionTheme> base_;
    QMetaObject::Connection updated_, removed_;
    QVariantMap frequencies_, appearance_;
    MotionPolicy::Mode restriction_ = MotionPolicy::Full;
};
