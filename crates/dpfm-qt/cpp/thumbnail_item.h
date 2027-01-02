#pragma once

#include <QtQml/qqmlregistration.h>
#include <QQuickItem>
#include <QUrl>

namespace hics {
// One sanitized ticket per visible delegate. The render node, not the GUI
// object, owns its page lease. No file paths are resolved by this item.
class ThumbnailItem : public QQuickItem {
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(QString entryId READ entryId WRITE setEntryId NOTIFY entryIdChanged)
    Q_PROPERTY(int thumbClass READ thumbClass WRITE setThumbClass NOTIFY thumbClassChanged)
    Q_PROPERTY(QUrl textureKey READ textureKey WRITE setTextureKey NOTIFY textureKeyChanged)
    Q_PROPERTY(QUrl source READ textureKey NOTIFY textureKeyChanged)
    Q_PROPERTY(bool ready READ ready NOTIFY readyChanged)
    Q_PROPERTY(int status READ status NOTIFY stateChanged)
    Q_PROPERTY(bool atlasSupported READ atlasSupported NOTIFY stateChanged)
    Q_PROPERTY(int atlasPage READ atlasPage NOTIFY stateChanged)
    Q_PROPERTY(int atlasSlot READ atlasSlot NOTIFY stateChanged)
public:
    explicit ThumbnailItem(QQuickItem *parent = nullptr);
    ~ThumbnailItem() override;
    QString entryId() const { return m_entry; }
    QUrl textureKey() const { return m_key; }
    int thumbClass() const { return m_edge; }
    bool ready() const { return m_ready; }
    int status() const { return ready() ? 1 : 0; }
    bool atlasSupported() const { return m_supported; }
    int atlasPage() const { return m_page; }
    int atlasSlot() const { return m_slot; }
    void setEntryId(const QString &entry);
    void setTextureKey(const QUrl &key);
    void setThumbClass(int edge);
signals:
    void entryIdChanged();
    void textureKeyChanged();
    void thumbClassChanged();
    void stateChanged();
    void readyChanged();
protected:
    QSGNode *updatePaintNode(QSGNode *, UpdatePaintNodeData *) override;
    void geometryChange(const QRectF &, const QRectF &) override;
    void releaseResources() override;
private:
    void invalidate();
    void state(bool ready, bool supported, int page, int slot);
    QString m_entry;
    QUrl m_key;
    quint64 m_revision = 0;
    int m_edge = 256;
    bool m_ready = false;
    bool m_supported = false;
    int m_page = -1;
    int m_slot = -1;
};
} // namespace hics
