#pragma once

#include <QImage>
#include <QMimeData>
#include <QQuickImageProvider>
#include <cstdint>

namespace hics {
inline constexpr size_t previewSlots = 1024;
std::uint64_t publish_preview(const QString& source);
void release_preview(std::uint64_t id);
QImage preview_pixels(const QString& key);

// Retain only the sanitized representation, never an original path or a live model.
class DeferredPreview final : public QMimeData {
public:
    DeferredPreview(QImage image, QByteArray png)
        : m_image(std::move(image)), m_png(std::move(png)) {}
    QStringList formats() const override {
        return {QStringLiteral("image/png"), QStringLiteral("application/x-qt-image")};
    }
    qsizetype requests() const { return m_requests; }
protected:
    QVariant retrieveData(const QString& format, QMetaType) const override {
        if (format == QStringLiteral("image/png")) { ++m_requests; return m_png; }
        if (format == QStringLiteral("application/x-qt-image")) { ++m_requests; return m_image; }
        return {};
    }
private:
    const QImage m_image;
    const QByteArray m_png;
    mutable qsizetype m_requests = 0;
};
DeferredPreview* preview_offer(const QString& source);

QImage preview_difference(const QString& key);

class PreviewTextures final : public QQuickImageProvider {
public:
    PreviewTextures() : QQuickImageProvider(Texture, ForceAsynchronousImageLoading) {}
    QQuickTextureFactory* requestTexture(const QString& id, QSize* size, const QSize&) override {
        const QImage image = id.startsWith(QLatin1String("diff/"))
            ? preview_difference(id) : preview_pixels(id);
        if (size) *size = image.size();
        return image.isNull() ? nullptr : QQuickTextureFactory::textureFactoryForImage(image);
    }
};
} // namespace hics
