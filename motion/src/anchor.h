#pragma once
#include <QPointer>
#include <QQuickItem>
#include <QQuickWindow>
#include <QtQml/qqmlregistration.h>

class MotionAnchor : public QObject {
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(QQuickItem *item READ item WRITE setItem NOTIFY itemChanged FINAL)
    Q_PROPERTY(QString motionKey MEMBER key_ NOTIFY motionKeyChanged FINAL)
    Q_PROPERTY(QString generation MEMBER generation_ NOTIFY generationChanged FINAL)
    Q_PROPERTY(QQuickWindow *window READ window NOTIFY windowChanged FINAL)
public:
    explicit MotionAnchor(QObject *parent = nullptr);
    QQuickItem *item() const { return item_; }
    QQuickWindow *window() const { return item_ ? item_->window() : nullptr; }
    void setItem(QQuickItem *item);
    Q_INVOKABLE void invalidate();
    Q_INVOKABLE QVariantMap resolve() const;
    Q_INVOKABLE bool isCurrent(const QVariantMap &snapshot) const;

signals:
    void itemChanged();
    void motionKeyChanged();
    void generationChanged();
    void windowChanged();

private:
    QPointer<QQuickItem> item_;
    QString key_, generation_, token_;
    QMetaObject::Connection destroyed_, moved_;
};
