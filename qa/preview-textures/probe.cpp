#include "preview_texture.h"
#include <QBuffer>
#include <QGuiApplication>
#include <QThread>
#include <algorithm>
#include <QSemaphore>
#include <chrono>
#include <cstdio>
#include <thread>
#include <vector>

using namespace hics;
using Clock = std::chrono::steady_clock;

static void require(bool condition, const char* reason) {
    if (!condition) qFatal("%s", reason);
}

static QString sample(QColor color) {
    QImage image(256, 128, QImage::Format_RGB32);
    image.fill(color);
    QByteArray png;
    QBuffer out(&png);
    require(out.open(QIODevice::WriteOnly) && image.save(&out, "PNG"), "invalid fixture");
    return "data:image/png;base64," + QString::fromLatin1(png.toBase64());
}

int main(int argc, char** argv) {
    QGuiApplication app(argc, argv);
    PreviewTextures provider;
    require(provider.flags().testFlag(QQmlImageProviderBase::ForceAsynchronousImageLoading),
            "provider not asynchronous");
    const auto red = sample(Qt::red);
    const auto green = sample(Qt::green);
    require(!publish_preview("file:///never") && !publish_preview("data:image/png;base64,!!"),
            "invalid input accepted");
    auto id = publish_preview(red);
    require(id, "first publication failed");
    auto key = QString::number(id);
    QSize size;
    std::unique_ptr<QQuickTextureFactory> held(provider.requestTexture(key, &size, {}));
    require(held && size == QSize(256, 128), "unavailable texture");
    release_preview(id);
    require(!provider.requestTexture(key, nullptr, {}), "stale ticket");
    for (const auto& bad : {QString("file:///x"), QString("../1"), QString("0"), QString("01")})
        require(!provider.requestTexture(bad, nullptr, {}), "invalid lookup");
    std::vector<std::uint64_t> ids;
    for (size_t i = 0; i < previewSlots; ++i) {
        auto token = publish_preview(green);
        require(token, "early slot eviction");
        ids.push_back(token);
    }
    require(!publish_preview(red), "overflow displaced a live owner");
    release_preview(id);
    require(preview_pixels(QString::number(ids.back())).pixelColor(0,0) == QColor(Qt::green)
            && held->image().pixelColor(0,0) == QColor(Qt::red)
            && !provider.requestTexture(key, nullptr, {}), "slot reuse changed an earlier image");
    for (auto token : ids) release_preview(token);
    std::puts("PASS bounded lifetime, stale release and retained pixels");
    constexpr int workers = 4, iterations = 2048;
    std::array<qint64, workers> maxima{};
    QSemaphore ready, start;
    std::vector<std::thread> threads;
    const auto shared = publish_preview(red);
    const auto common = QString::number(shared);
    for (int i = 0; i < workers; ++i) {
        threads.emplace_back([&, i] {
            const auto local = publish_preview(green);
            const auto name = QString::number(local);
            ready.release();
            start.acquire();
            for (int j = 0; j < iterations; ++j) {
                QSize dims;
                const auto& lookup = (j % 2) ? common : name;
                auto before = Clock::now();
                std::unique_ptr<QQuickTextureFactory> factory(provider.requestTexture(lookup, &dims, {}));
                qint64 ns = std::chrono::duration_cast<std::chrono::nanoseconds>(Clock::now()-before).count();
                maxima[i] = std::max(maxima[i], ns);
                require(factory && dims == QSize(256, 128) &&
                        factory->image().pixelColor(1,1) == QColor(j % 2 ? Qt::red : Qt::green),
                        "parallel texture mismatch");
            }
            release_preview(local);
        });
    }
    ready.acquire(workers);
    start.release(workers);
    for (auto& thread : threads) thread.join();
    release_preview(shared);
    auto worst = *std::max_element(maxima.begin(), maxima.end());
    std::printf("requestTexture calls=%d max_ns=%lld\n", workers*iterations, static_cast<long long>(worst));
    std::fflush(stdout);
    require(worst <= 1000000, "requestTexture exceeded 1 ms");
    std::puts("PASS parallel texture budget");
}
