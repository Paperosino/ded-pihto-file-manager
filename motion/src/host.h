#pragma once
#include <QHash>
#include <QPointer>
#include <QQuickItem>
#include <QtQml/qqmlregistration.h>
#include "scalar.h"

class MotionHost : public QQuickItem {
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(bool attached READ attached NOTIFY attachedChanged FINAL)

public:
    using QQuickItem::QQuickItem;
    ~MotionHost() override;
    bool attached() const { return !driver_.isNull(); }
    Q_INVOKABLE bool track(MotionScalar *channel);

    Q_INVOKABLE bool trackKeyed(MotionScalar *channel, const QString &scope,
                                const QString &containerId, const QString &objectId,
                                const QString &generation, const QString &group);
    Q_INVOKABLE MotionScalar *lookup(const QString &scope, const QString &containerId,
                                    const QString &objectId, const QString &generation,
                                    const QString &group) const;

signals:
    void attachedChanged();

protected:
    void componentComplete() override;

private:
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
};
