#pragma once
#include <QObject>
#include <QVariantMap>
#include <QFileSystemWatcher>
#include <QFutureWatcher>
#include <QTimer>
class HicsPalette final : public QObject {
    Q_OBJECT
    Q_PROPERTY(bool shellSession READ shellSession CONSTANT)
    Q_PROPERTY(QVariantMap colours READ colours NOTIFY coloursChanged)
public:
    static QString schemePath(const QString& state);
    explicit HicsPalette(QObject* parent = nullptr);
    bool shellSession() const { return m_shellSession; }
    QVariantMap colours() const { return m_colours; }
    Q_INVOKABLE QVariantMap display(int mode, bool light, bool high) const;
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
    bool m_shellSession = false;
    bool m_saved = false;
    bool m_dirty = false;
};
