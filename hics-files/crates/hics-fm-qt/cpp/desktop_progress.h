#pragma once
#include <QObject>
#include <QTimer>
#include <QString>

namespace hics {
// One coalescing progress channel for the mutually exclusive local transfer jobs.
// The boundary accepts only a translated application title, operation label and fraction.
class DesktopProgress final : public QObject {
    Q_OBJECT
public:
    explicit DesktopProgress(QObject* parent);
    ~DesktopProgress() override;
    Q_INVOKABLE void update(bool active, double fraction, const QString& title, const QString& label);
private:
    void publish();
    void notify();
    void launcher(bool visible);
    void finish();
    QTimer timer;
    QString titleText, labelText, owner;
    uint id = 0;
    int percent = 0;
    bool running = false, shown = false, pending = false;
    quint64 generation = 0;
};
}
