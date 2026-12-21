#pragma once

#include <QImage>
#include <QQuickImageProvider>
#include <array>
#include <atomic>
#include <cstdint>
#include <memory>

namespace hics {
// Only sanitized PNG results from the sandbox enter this registry. A model
// owns a single ticket. Image requests never wait for a producer or do I/O.
struct PreviewFrame {
    std::uint64_t id;
    QImage pixels;
};
inline constexpr size_t previewSlots = 1024;
inline std::array<std::atomic<std::shared_ptr<const PreviewFrame>>, previewSlots> previewFrames;
inline std::atomic<std::uint64_t> nextPreview{1};

inline std::uint64_t publish_preview(const QString& source) {
    if (!source.startsWith(QLatin1String("data:image/png;base64,"))) return 0;
    auto png = QByteArray::fromBase64(source.mid(22).toLatin1(), QByteArray::AbortOnBase64DecodingErrors);
    QImage pixels = QImage::fromData(png, "PNG");
    if (pixels.isNull()) return 0;
    for (size_t attempt = 0; attempt < previewSlots; ++attempt) {
        const auto id = nextPreview.fetch_add(1, std::memory_order_relaxed);
        if (!id) continue;
        auto& slot = previewFrames[id % previewSlots];
        if (slot.load()) continue;
        std::shared_ptr<const PreviewFrame> empty;
        auto frame = std::make_shared<const PreviewFrame>(PreviewFrame{id, pixels});
        if (slot.compare_exchange_strong(empty, frame)) return id;
    }
    return 0;
}

inline void release_preview(std::uint64_t id) {
    auto& slot = previewFrames[id % previewSlots];
    auto previous = slot.load();
    if (previous && previous->id == id)
        slot.compare_exchange_strong(previous, std::shared_ptr<const PreviewFrame>{});
}

inline QImage preview_pixels(const QString& key) {
    bool ok = false;
    const auto id = key.toULongLong(&ok);
    if (!ok || !id || QString::number(id) != key) return {};
    auto frame = previewFrames[id % previewSlots].load();
    return frame && frame->id == id ? frame->pixels : QImage{};
}

class PreviewTextures final : public QQuickImageProvider {
public:
    PreviewTextures() : QQuickImageProvider(Texture, ForceAsynchronousImageLoading) {}
    QQuickTextureFactory* requestTexture(const QString& id, QSize* size, const QSize&) override {
        const QImage image = preview_pixels(id);
        if (size) *size = image.size();
        return image.isNull() ? nullptr : QQuickTextureFactory::textureFactoryForImage(image);
    }
};
} // namespace hics
