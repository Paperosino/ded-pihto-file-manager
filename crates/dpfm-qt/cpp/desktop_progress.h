#pragma once
#include <QObject>
#include <QTimer>
#include <QString>
#include <QDBusUnixFileDescriptor>

namespace hics {
// One system-bus subscription per QML engine. Keep it independent of the
// session bus used for desktop notifications.
class SleepMonitor final : public QObject {
    Q_OBJECT
public:
    explicit SleepMonitor(QObject* parent);
    Q_INVOKABLE void checkpointReady(int cycle);
Q_SIGNALS:
    void suspending(int cycle);
    void resumed();
private Q_SLOTS:
    void prepareForSleep(bool sleeping);
private:
    void armDelay();
    QDBusUnixFileDescriptor inhibitor;
    QTimer deadline;
    quint64 request = 0;
    int cycle = 0;
    bool asleep = false;
};


// One coalescing progress channel for the mutually exclusive local transfer jobs.
// The boundary accepts only a translated application title, operation label and fraction.
class DesktopProgress final : public QObject {
    Q_OBJECT
public:
    explicit DesktopProgress(QObject* parent);
    ~DesktopProgress() override;
    Q_INVOKABLE void update(bool active, double fraction, const QString& title, const QString& label);
private:
    void retireCompletion();
    uint completionId = 0;
    quint64 completionEpoch = 0;
    QString completionOwner;
    bool undoAvailable = false, openAvailable = false;
public:
    Q_INVOKABLE void complete(const QString& title, const QString& body, const QString& open,
                              const QString& undo, bool canUndo);
    Q_INVOKABLE void invalidateCompletion();
Q_SIGNALS:
    void completionAction(bool undo);
private Q_SLOTS:
    void invoked(uint id, const QString& key);
    void closed(uint id, uint reason);
private:
    void ensureOwnerWatch();
    bool watchingOwner = false;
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
