#pragma once
#include <QQuickItem>
#include <QtQml/qqmlregistration.h>

class MotionDriver : public QQuickItem {
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(bool active READ active NOTIFY sampleChanged FINAL)
    Q_PROPERTY(QPointF position READ position NOTIFY sampleChanged FINAL)
    Q_PROPERTY(int pointerId READ pointerId NOTIFY sampleChanged FINAL)
    Q_PROPERTY(quint64 timestamp READ timestamp NOTIFY sampleChanged FINAL)
public:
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
    void sampleChanged();
    void began(QPointF point, quint64 ms, int id);
    void moved(QPointF point, quint64 ms, int id);
    void released(QPointF point, quint64 ms, int id);
    void cancelled(QPointF point, quint64 ms, int id);
protected:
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
    Source source_ = Idle;
    int id_ = -1;
    QPointF position_;
    quint64 time_ = 0;
};
