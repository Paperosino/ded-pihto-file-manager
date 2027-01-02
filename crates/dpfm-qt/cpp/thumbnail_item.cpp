#include "thumbnail_item.h"
#include "preview_texture.h"

#include <QPainter>
#include <QQuickWindow>
#include <QSGImageNode>
#include <QSGSimpleTextureNode>
#include <rhi/qrhi.h>
#include <algorithm>
#include <array>
#include <memory>
#include <unordered_map>

namespace hics {
namespace {
constexpr int cell = 256;
constexpr int columns = 8;
constexpr int capacity = columns * columns;
constexpr QSize extent(cell * columns, cell * columns);

QPoint origin(int slot) { return {slot % columns * cell, slot / columns * cell}; }

// Render-thread only. The texture's identity stays fixed while new tickets
// arrive. Upload just the changed rectangles before the next sampled draw.
class AtlasTexture final : public QSGTexture {
public:
    // Two logical 2048-square pages can share one binding. No frame-sized
    // compositing pass: each dirty cell is still uploaded exactly once.
    AtlasTexture(QRhi *rhi, int pages)
        : dimensions(extent.width(), extent.height() * pages),
          gpu(rhi->newTexture(QRhiTexture::RGBA8, dimensions)) {
        if (gpu && !gpu->create())
            gpu.reset();
    }
    qint64 comparisonKey() const override { return reinterpret_cast<qintptr>(gpu.get()); }
    QRhiTexture *rhiTexture() const override { return gpu.get(); }
    QSize textureSize() const override { return dimensions; }
    bool hasAlphaChannel() const override { return true; }
    bool hasMipmaps() const override { return false; }
    void commitTextureOperations(QRhi *, QRhiResourceUpdateBatch *batch) override {
        if (!dirty) return;
        QList<QRhiTextureUploadEntry> uploads;
        for (int i = 0; i < 2 * capacity; ++i) {
            if (pending[i].isNull()) continue;
            QRhiTextureSubresourceUploadDescription part(pending[i]);
            part.setDestinationTopLeft(origin(i));
            uploads.emplaceBack(0, 0, part);
            pending[i] = {};
        }
        dirty = false;
        if (uploads.isEmpty()) return;
        QRhiTextureUploadDescription description;
        description.setEntries(uploads.begin(), uploads.end());
        batch->uploadTexture(gpu.get(), description);
    }
    std::array<QImage, 2 * capacity> pending;
    bool dirty = false;
private:
    const QSize dimensions;
    std::unique_ptr<QRhiTexture> gpu;
};

struct Page {
    std::shared_ptr<AtlasTexture> texture;
    int base = 0;
    std::array<bool, capacity> used{};
};

struct Atlas {
    std::array<std::unique_ptr<Page>, 2> pages;
    std::unique_ptr<Page> allocate(QRhi *rhi, int index) const {
        auto result = std::make_unique<Page>();
        const auto &other = pages[1 - index];
        if (other && other->texture->textureSize().height() == 2 * extent.height()) {
            result->texture = other->texture;
        } else if (!other && rhi->resourceLimit(QRhi::TextureSizeMax) >= 2 * extent.height()) {
            result->texture = std::make_shared<AtlasTexture>(rhi, 2);
            if (!result->texture->rhiTexture()) result->texture.reset();
        }
        if (result->texture) {
            result->base = index * capacity;
        } else {
            result->texture = std::make_shared<AtlasTexture>(rhi, 1);
            if (!result->texture->rhiTexture()) return {};
        }
        return result;
    }

    // Waiters subscribe only when full. Destroying the pulse on release
    // wakes them through queued GUI connections, without a polling timer.
    std::unique_ptr<QObject> pulse;
};

std::shared_ptr<Atlas> pagesFor(QQuickWindow *window) {
    // Basic rendering can share a thread across windows, threaded rendering
    // can use one per window. Never share GPU resources across these domains.
    static thread_local std::unordered_map<QQuickWindow *, std::weak_ptr<Atlas>> registry;
    for (auto it = registry.begin(); it != registry.end();) {
        if (it->second.expired()) it = registry.erase(it);
        else ++it;
    }
    auto &entry = registry[window];
    if (auto existing = entry.lock()) return existing;
    auto created = std::make_shared<Atlas>();
    entry = created;
    return created;
}

struct Picture final : QSGNode {
    explicit Picture(quint64 revision) : revision(revision) {}
    ~Picture() override {
        // Destroy the non-owning image node before returning the slot.
        if (auto *child = firstChild()) {
            removeChildNode(child);
            delete child;
        }
        if (page >= 0) {
            auto &storage = atlas->pages[page];
            storage->texture->pending[storage->base + slot] = {};
            storage->used[slot] = false;
            // Drop the logical page. Shared storage lives until its last page goes away.
            if (std::find(storage->used.begin(), storage->used.end(), true) == storage->used.end())
                storage.reset();
            atlas->pulse.reset();
        }
    }

    bool install(QQuickWindow *window, const QImage &pixels, int edge, ThumbnailItem *item) {
        size = pixels.size();
        auto *rhi = window->rhi();
        if (!rhi || rhi->resourceLimit(QRhi::TextureSizeMax) < extent.width()) {
            // Software adaptation does not implement QSGSimpleTextureNode.
            std::unique_ptr<QSGImageNode> image(window->createImageNode());
            if (!image) return false;
            auto *texture = window->createTextureFromImage(pixels);
            if (!texture) return false;
            image->setOwnsTexture(true);
            image->setTexture(texture);
            image->setSourceRect(QRectF(QPointF(), size));
            image->setFiltering(QSGTexture::Linear);
            appendChildNode(image.release());
            return true;
        }

        atlas = pagesFor(window);
        for (int p = 0; p < int(atlas->pages.size()); ++p) {
            auto &storage = atlas->pages[p];
            if (!storage) storage = atlas->allocate(rhi, p);
            if (!storage) return false;
            for (int i = 0; i < capacity; ++i) {
                if (storage->used[i]) continue;
                // Full cells have no room for a guard texel. Keep native resolution
                // and sample nearest there so adjacent cells cannot bleed.
                const int bound = edge;
                QImage tile = pixels;
                if (tile.width() > bound || tile.height() > bound)
                    tile = tile.scaled(bound, bound, Qt::KeepAspectRatio, Qt::SmoothTransformation);
                if (tile.isNull()) return false;
                const int guard = qMax(tile.width(), tile.height()) <= cell - 2 ? 1 : 0;
                const QPoint offset(guard, guard);
                QImage padded(tile.size() + QSize(2 * guard, 2 * guard),
                              QImage::Format_RGBA8888_Premultiplied);
                if (padded.isNull()) return false;
                padded.fill(Qt::transparent);
                QPainter painter(&padded);
                // Atlas coordinates are physical texels, even for @2x sources.
                painter.drawImage(QRect(offset, tile.size()), tile, tile.rect());
                painter.end();
                const int physical = storage->base + i;
                storage->texture->pending[physical] = std::move(padded);
                storage->texture->dirty = true;
                storage->used[i] = true;
                page = p;
                slot = i;
                auto *image = new QSGSimpleTextureNode();
                image->setOwnsTexture(false);
                image->setTexture(storage->texture.get());
                image->setFiltering(guard ? QSGTexture::Linear : QSGTexture::Nearest);
                image->setSourceRect(QRectF(origin(physical) + offset, tile.size()));
                appendChildNode(image);
                return true;
            }
        }
        if (!atlas->pulse) atlas->pulse = std::make_unique<QObject>();
        QObject::connect(atlas->pulse.get(), &QObject::destroyed, item, &QQuickItem::update,
                         Qt::ConnectionType(Qt::QueuedConnection | Qt::UniqueConnection));
        return false;
    }

    void fit(const QRectF &bounds) {
        QSizeF scaled = size.scaled(bounds.size(), Qt::KeepAspectRatio);
        QRectF rect(QPointF(), scaled);
        rect.moveCenter(bounds.center());
        if (page < 0)
            static_cast<QSGImageNode *>(firstChild())->setRect(rect);
        else
            static_cast<QSGSimpleTextureNode *>(firstChild())->setRect(rect);
    }
    const quint64 revision;
    QSizeF size;
    std::shared_ptr<Atlas> atlas;
    int page = -1;
    int slot = -1;
};
} // namespace

ThumbnailItem::ThumbnailItem(QQuickItem *parent) : QQuickItem(parent) {
    setFlag(ItemHasContents);
    connect(this, &QQuickItem::windowChanged, this, &ThumbnailItem::invalidate);
}

ThumbnailItem::~ThumbnailItem() {
    // QQuickItem can emit windowChanged while detaching in its destructor.
    disconnect(this, &QQuickItem::windowChanged, this, &ThumbnailItem::invalidate);
}

void ThumbnailItem::setEntryId(const QString &entry) {
    if (m_entry == entry) return;
    m_entry = entry;
    invalidate();
    emit entryIdChanged();
}

void ThumbnailItem::setTextureKey(const QUrl &key) {
    if (m_key == key) return;
    m_key = key;
    invalidate();
    emit textureKeyChanged();
}

void ThumbnailItem::setThumbClass(int edge) {
    edge = qBound(1, edge, cell);
    if (m_edge == edge) return;
    m_edge = edge;
    invalidate();
    emit thumbClassChanged();
}

void ThumbnailItem::invalidate() {
    ++m_revision;
    update();
    state(false, false, -1, -1);
}

void ThumbnailItem::releaseResources() {
    ++m_revision;
    state(false, false, -1, -1);
}

void ThumbnailItem::geometryChange(const QRectF &rect, const QRectF &old) {
    QQuickItem::geometryChange(rect, old);
    if (rect.size() != old.size()) update();
}

void ThumbnailItem::state(bool ready, bool supported, int page, int slot) {
    if (ready == m_ready && supported == m_supported && page == m_page && slot == m_slot) return;
    const bool changed = ready != m_ready;
    m_ready = ready;
    m_supported = supported;
    m_page = page;
    m_slot = slot;
    emit stateChanged();
    if (changed) emit readyChanged();
}

QSGNode *ThumbnailItem::updatePaintNode(QSGNode *old, UpdatePaintNodeData *) {
    auto *node = static_cast<Picture *>(old);
    const auto revision = m_revision;
    const auto bounds = boundingRect();
    if (node && node->revision == revision && !bounds.isEmpty()) {
        node->fit(bounds);
        return node;
    }
    delete node;
    std::unique_ptr<Picture> picture;
    const auto source = m_key.toString(QUrl::FullyEncoded);
    const auto prefix = QLatin1String("image://hics/");
    if (window() && !bounds.isEmpty() && !m_entry.isEmpty() && source.startsWith(prefix)) {
        // preview_pixels only resolves a live, canonical numeric ticket.
        const auto pixels = preview_pixels(source.mid(prefix.size()));
        if (!pixels.isNull()) {
            picture = std::make_unique<Picture>(revision);
            if (picture->install(window(), pixels, m_edge, this))
                picture->fit(bounds);
            else
                picture.reset();
        }
    }
    // Never call QML on the render thread. A queued completion for a previous
    // delegate generation must not hide the current placeholder.
    const int page = picture ? picture->page : -1;
    const int slot = picture ? picture->slot : -1;
    QMetaObject::invokeMethod(this, [this, revision, ok = bool(picture), page, slot] {
        if (revision == m_revision) state(ok, page >= 0, page, slot);
    }, Qt::QueuedConnection);
    return picture.release();
}
} // namespace hics
