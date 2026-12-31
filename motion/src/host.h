#pragma once
#include <QHash>
#include <optional>
#include <QPointer>
#include <QQuickItem>
#include <QtQml/qqmlregistration.h>
#include "scalar.h"
#include "group.h"
#include "policy.h"
#include "theme.h"

class MotionHost : public QQuickItem {
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(MotionPolicy::Mode policy READ policy WRITE setPolicy NOTIFY policyChanged FINAL)
    Q_PROPERTY(MotionTheme *theme READ theme WRITE setTheme NOTIFY themeChanged FINAL)
    Q_PROPERTY(QQuickItem *visualLayer READ visualLayer CONSTANT FINAL)
    Q_PROPERTY(bool snapshotsAllowed READ snapshotsAllowed WRITE setSnapshotsAllowed NOTIFY snapshotsAllowedChanged FINAL)
    Q_PROPERTY(int activeCount READ activeCount NOTIFY activeCountChanged FINAL)
    Q_PROPERTY(QVariantMap frameStats READ frameStats NOTIFY frameStatsChanged FINAL)
    Q_PROPERTY(bool attached READ attached NOTIFY attachedChanged FINAL)

public:
    explicit MotionHost(QQuickItem *parent = nullptr);
    QQuickItem *visualLayer() const { return layer_; }
    bool snapshotsAllowed() const { return snapshotsAllowed_; }
    void setSnapshotsAllowed(bool allowed);
    int activeCount() const { return static_cast<int>(issued_ - completed_); }
    QVariantMap frameStats() const;
    Q_INVOKABLE void finishVisuals();
    ~MotionHost() override;
    MotionPolicy::Mode policy() const { return policy_; }
    MotionTheme *theme() const { return theme_; }
    void setTheme(MotionTheme *theme);
    void setPolicy(MotionPolicy::Mode mode);
    bool attached() const { return !driver_.isNull(); }
    Q_INVOKABLE bool track(MotionScalar *channel);
    Q_INVOKABLE bool trackGroup(MotionGroup *group);

    Q_INVOKABLE bool trackKeyed(MotionScalar *channel, const QString &scope,
                                const QString &containerId, const QString &objectId,
                                const QString &generation, const QString &group);
    Q_INVOKABLE MotionScalar *lookup(const QString &scope, const QString &containerId,
                                    const QString &objectId, const QString &generation,
                                    const QString &group) const;

    Q_INVOKABLE quint64 clockRegressions() const { return regressions_; }
    Q_INVOKABLE QString outcome(const QString &id) const;
    Q_INVOKABLE QString issuedCount() const { return QString::number(issued_); }
    Q_INVOKABLE QString completedCount() const { return QString::number(completed_); }

signals:
    void requestFinished(const QString &id, const QString &outcome);
    void activeCountChanged();
    void beforeMotionSample();
    void frameStatsChanged();
    void attachedChanged();
    void policyChanged();
    void themeChanged();
    void snapshotsAllowedChanged();

protected:
    using Time = hics::motion::Clock::time_point;
    virtual Time readTime() const { return hics::motion::Clock::now(); }
    void componentComplete() override;
    virtual void scheduleUpdate();
    void geometryChange(const QRectF &geometry, const QRectF &previous) override;

private:
    friend class MotionScalar;
    friend class MotionValue;
    friend class MotionGroup;
    Time timestamp();
    std::optional<Time> frameTime_, lastTime_;
    void notifyActivity();
    QPointer<QQuickItem> layer_;
    bool snapshotsAllowed_ = true;
    int reportedActive_ = 0;
    quint64 frames_ = 0;
    std::optional<Time> lastSample_;
    double intervalMs_ = 0;
    int sampledCount_ = 0;
    quint64 regressions_ = 0;
    QList<QPointer<MotionGroup>> groups_;
    void begin(MotionScalar *channel, bool instant = false);
    struct Receipt {
        QString id, result;
        QPointer<MotionGroup> group;
    };
    void record(QString id, QString result, MotionGroup *group = nullptr);
    void deliver();
    QList<Receipt> pendingReceipts_;
    bool delivering_ = false;
    quint64 issued_ = 0, completed_ = 0;
    QList<QPair<QString, QString>> history_;
    bool closing_ = false;
    void bindWindow(QQuickWindow *window);
    void requestFrame();
    void tick();
    QPointer<QObject> driver_;
    struct Key {
        QString scope, containerId, objectId, generation, group;
        bool operator==(const Key &) const = default;
        friend size_t qHash(const Key &key, size_t seed = 0) noexcept {
            return qHashMulti(seed, key.scope, key.containerId, key.objectId, key.generation, key.group);
        }
    };
    bool insert(MotionScalar *channel, const Key &key);
    QHash<Key, QPointer<MotionScalar>> channels_;
    quint64 nextLocal_ = 0;
    bool sampling_ = false;
    void resolvePolicy();
    QPointer<MotionTheme> theme_;
    QMetaObject::Connection themeUpdate_, themeRemoved_;
    MotionPolicy::Mode requested_ = MotionPolicy::Full;
    MotionPolicy::Mode policy_ = MotionPolicy::Full;
};
