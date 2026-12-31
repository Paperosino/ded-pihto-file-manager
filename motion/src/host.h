#pragma once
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

signals:
    void attachedChanged();

protected:
    void componentComplete() override;

private:
    void bindWindow(QQuickWindow *window);
    void requestFrame();
    void tick();
    QPointer<QObject> driver_;
    QList<QPointer<MotionScalar>> channels_;
    bool sampling_ = false;
};
