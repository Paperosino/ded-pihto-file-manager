#pragma once

#include <QImage>
#include <QQuickImageProvider>
#include <cstdint>

namespace hics {
inline constexpr size_t previewSlots = 1024;
std::uint64_t publish_preview(const QString& source);
void release_preview(std::uint64_t id);
QImage preview_pixels(const QString& key);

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
