#include "preview_texture.h"
#include <algorithm>
#include <array>
#include <cstdlib>
#include <atomic>
#include <cstdint>
#include <memory>

namespace hics {
// Only sanitized PNG results from the sandbox enter this registry. A model
// owns a single ticket. Image requests never wait for a producer or do I/O.
struct PreviewFrame {
    std::uint64_t id;
    QImage pixels;
    QByteArray png;
};
std::array<std::shared_ptr<const PreviewFrame>, previewSlots> previewFrames;
std::atomic<std::uint64_t> nextPreview{1};

std::uint64_t publish_preview(const QString& source) {
    if (!source.startsWith(QLatin1String("data:image/png;base64,"))) return 0;
    auto png = QByteArray::fromBase64(source.mid(22).toLatin1(), QByteArray::AbortOnBase64DecodingErrors);
    QImage pixels = QImage::fromData(png, "PNG");
    if (pixels.isNull()) return 0;
    for (size_t attempt = 0; attempt < previewSlots; ++attempt) {
        const auto id = nextPreview.fetch_add(1, std::memory_order_relaxed);
        if (!id) continue;
        auto& slot = previewFrames[id % previewSlots];
        if (std::atomic_load(&slot)) continue;
        std::shared_ptr<const PreviewFrame> empty;
        auto frame = std::make_shared<const PreviewFrame>(PreviewFrame{id, pixels, png});
        if (std::atomic_compare_exchange_strong(&slot, &empty, frame)) return id;
    }
    return 0;
}

void release_preview(std::uint64_t id) {
    auto& slot = previewFrames[id % previewSlots];
    auto previous = std::atomic_load(&slot);
    if (previous && previous->id == id)
        std::atomic_compare_exchange_strong(&slot, &previous, std::shared_ptr<const PreviewFrame>{});
}

static std::shared_ptr<const PreviewFrame> lookup(const QString& key) {
    bool ok = false;
    const auto id = key.toULongLong(&ok);
    if (!ok || !id || QString::number(id) != key) return {};
    auto frame = std::atomic_load(&previewFrames[id % previewSlots]);
    return frame && frame->id == id ? frame : nullptr;
}

QImage preview_pixels(const QString& key) {
    auto frame = lookup(key);
    return frame ? frame->pixels : QImage{};
}

// Only the asynchronous texture provider calls this. Align decoded pixels at
// the top left without resampling. Missing coverage is distinct from black.
QImage preview_difference(const QString& key) {
    const auto parts = key.split(QLatin1Char('/'));
    if (parts.size() != 3 || parts.front() != QLatin1String("diff")) return {};
    const auto left = lookup(parts.at(1));
    const auto right = lookup(parts.at(2));
    if (!left || !right) return {};
    const auto size = left->pixels.size().expandedTo(right->pixels.size());
    if (qint64(size.width()) * size.height() > 4096 * 4096) return {};
    const auto a = left->pixels.convertToFormat(QImage::Format_ARGB32);
    const auto b = right->pixels.convertToFormat(QImage::Format_ARGB32);
    QImage output(size, QImage::Format_RGB32);
    if (a.isNull() || b.isNull() || output.isNull()) return {};
    for (int y = 0; y < size.height(); ++y) {
        auto* dst = reinterpret_cast<QRgb*>(output.scanLine(y));
        for (int x = 0; x < size.width(); ++x) {
            if (!a.valid(x, y) || !b.valid(x, y)) {
                dst[x] = a.valid(x, y) != b.valid(x, y) ? qRgb(255, 255, 255) : qRgb(0, 0, 0);
                continue;
            }
            const auto one = a.pixel(x, y);
            const auto two = b.pixel(x, y);
            const int alpha = std::abs(qAlpha(one) - qAlpha(two));
            dst[x] = qRgb(std::max(alpha, std::abs(qRed(one) - qRed(two))),
                          std::max(alpha, std::abs(qGreen(one) - qGreen(two))),
                          std::max(alpha, std::abs(qBlue(one) - qBlue(two))));
        }
    }
    return output;
}

DeferredPreview* preview_offer(const QString& source) {
    const auto prefix = QStringLiteral("image://hics/");
    if (!source.startsWith(prefix)) return nullptr;
    auto frame = lookup(source.mid(prefix.size()));
    return frame ? new DeferredPreview(frame->pixels, frame->png) : nullptr;
}

} // namespace hics
