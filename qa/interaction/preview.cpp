#include "preview_texture.h"
#include <QBuffer>
#include <QGuiApplication>
#include <QRandomGenerator>
#include <cstdio>
#include <memory>

int main(int argc, char **argv) {
  QGuiApplication app(argc, argv);
  QImage original(1024, 768, QImage::Format_RGB32);
  QRandomGenerator bits(81234);
  for (int y = 0; y < original.height(); ++y) {
    auto row = reinterpret_cast<QRgb *>(original.scanLine(y));
    for (int x = 0; x < original.width(); ++x)
      row[x] = bits.generate() | 0xff000000u;
  }
  QByteArray png;
  QBuffer out(&png);
  if (!out.open(QIODevice::WriteOnly) || !original.save(&out, "PNG") ||
      png.size() <= 1024 * 1024)
    return 1;
  const auto id = hics::publish_preview("data:image/png;base64," +
                                        QString::fromLatin1(png.toBase64()));
  const auto uri = QStringLiteral("image://hics/") + QString::number(id);
  std::unique_ptr<hics::DeferredPreview> offer(hics::preview_offer(uri));
  if (!offer || hics::preview_offer("file:///bad") ||
      hics::preview_offer(uri + "?stale"))
    return 2;
  hics::release_preview(id);
  if (hics::preview_offer(uri) || !offer->hasImage() ||
      !offer->hasFormat("image/png") || offer->hasUrls() || offer->hasText() ||
      offer->requests())
    return 3;
  if (offer->data("image/png") != png || offer->requests() != 1)
    return 4;
  if (offer->imageData().value<QImage>() != original || offer->requests() != 2)
    return 5;
  puts("PASS deferred PNG over 1 MiB exact bytes and pixels after release");
}
