#pragma once
#include <QObject>
#include <QVariantMap>
#include <QFileSystemWatcher>
#include <QFutureWatcher>
#include <QTimer>
class HicsPalette final : public QObject {
    Q_OBJECT
    Q_PROPERTY(QVariantMap colours READ colours NOTIFY coloursChanged)
public:
    explicit HicsPalette(QObject* parent = nullptr);
    QVariantMap colours() const { return m_colours; }
signals:
    void coloursChanged();
private:
    void reload();
    QString m_path;
    QVariantMap m_colours;
    QFileSystemWatcher m_files;
    QFutureWatcher<QVariantMap> m_read;
    QTimer m_debounce;
    bool m_reading = false;
    bool m_dirty = false;
};
