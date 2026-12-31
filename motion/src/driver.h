#pragma once
#include <QQuickItem>
#include <QPointer>
#include <QtQml/qqmlregistration.h>

class MotionDriver : public QQuickItem {
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(bool active READ active NOTIFY sampleChanged FINAL)
    Q_PROPERTY(QPointF position READ position NOTIFY sampleChanged FINAL)
    Q_PROPERTY(int pointerId READ pointerId NOTIFY sampleChanged FINAL)
    Q_PROPERTY(quint64 timestamp READ timestamp NOTIFY sampleChanged FINAL)
public:
    enum Routing { Raw, Horizontal, Vertical, AnyDirection };
    Q_ENUM(Routing)
    Q_PROPERTY(Routing routing READ routing WRITE setRouting NOTIFY routingChanged FINAL)
    Q_PROPERTY(bool dragging READ dragging NOTIFY sampleChanged FINAL)
    Routing routing() const { return routing_; }
    void setRouting(Routing routing);
    bool dragging() const { return dragging_; }
    Q_INVOKABLE bool takeSystemDrag();
    explicit MotionDriver(QQuickItem *parent = nullptr);
    bool active() const { return source_ != Idle; }
    QPointF position() const { return position_; }
    int pointerId() const { return id_; }
    quint64 timestamp() const { return time_; }
    Q_INVOKABLE bool begin(QPointF point, quint64 ms, int id);
    Q_INVOKABLE bool update(QPointF point, quint64 ms, int id);
    Q_INVOKABLE bool release(QPointF point, quint64 ms, int id);
    Q_INVOKABLE bool cancel(QPointF point, quint64 ms, int id);
signals:
    void routingChanged();
    void sampleChanged();
    void began(QPointF point, quint64 ms, int id);
    void moved(QPointF point, quint64 ms, int id);
    void released(QPointF point, quint64 ms, int id);
    void cancelled(QPointF point, quint64 ms, int id);
protected:
    bool eventFilter(QObject *watched, QEvent *event) override;
    void mousePressEvent(QMouseEvent *event) override;
    void mouseMoveEvent(QMouseEvent *event) override;
    void mouseReleaseEvent(QMouseEvent *event) override;
    void mouseUngrabEvent() override;
    void touchEvent(QTouchEvent *event) override;
    void touchUngrabEvent() override;
private:
    enum Source { Idle, External, Mouse, Touch };
    enum Phase { Start, Move, End, Abort };
    bool accept(Source source, Phase phase, QPointF point, quint64 ms, int id);
    void ungrab(Source source);
    void mouse(QMouseEvent *event, Phase phase);
    Routing routing_ = Raw;
    QPointF origin_;
    bool dragging_ = false;
    QPointer<QQuickWindow> watched_;
    Source source_ = Idle;
    int id_ = -1;
    QPointF position_;
    quint64 time_ = 0;
};
