#pragma once
#include <QPointer>
#include <QQuickPaintedItem>
#include <QtQml/qqmlregistration.h>

// Per presentation. Resource limits do not change the user's motion policy.
class MotionEffects : public QObject {
    Q_OBJECT
    QML_ELEMENT
public:
    enum Level { Full, NoShadow, SimpleMask, Plain };
    Q_ENUM(Level)
    Q_PROPERTY(Level level READ level NOTIFY changed FINAL)
    Q_PROPERTY(qint64 maxSurfaceBytes READ budget WRITE setBudget NOTIFY changed FINAL)
    using QObject::QObject;
    Level level() const { return level_; }
    qint64 budget() const { return budget_; }
    quint64 generation() const { return generation_; }
    void setBudget(qint64 value) {
        if (value < 0 || value == budget_) return;
        budget_ = value;
        ++generation_;
        emit changed();
    }
    Q_INVOKABLE void unavailable() {
        if (level_ == Plain) return;
        level_ = static_cast<Level>(level_ + 1);
        ++generation_;
        emit changed();
    }
    Q_INVOKABLE void retry() {
        ++generation_;
        level_ = Full;
        emit changed();
    }
signals:
    void changed();
private:
    Level level_ = Full;
    qint64 budget_ = 0; // zero disables only the additional caller limit
    quint64 generation_ = 0;
};

class MotionPaintedSurface : public QQuickPaintedItem {
    Q_OBJECT
    QML_ANONYMOUS
    Q_PROPERTY(MotionEffects *effects READ effects WRITE setEffects NOTIFY effectsChanged FINAL)
public:
    using QQuickPaintedItem::QQuickPaintedItem;
    MotionEffects *effects() const { return effects_; }
    void setEffects(MotionEffects *effects);
signals:
    void effectsChanged();
protected:
    QSGNode *updatePaintNode(QSGNode *old, UpdatePaintNodeData *data) override;
    void rejectSurface();
    virtual int simultaneousLayers() const { return 1; }
    virtual QSGNode *emergencyBackground() { return nullptr; }
private:
    QPointer<MotionEffects> effects_;
    QMetaObject::Connection changed_;
};
