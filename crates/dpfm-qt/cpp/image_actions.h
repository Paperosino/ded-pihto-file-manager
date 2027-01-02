#pragma once
#include <QPainter>
#include <QPdfWriter>
#include <QtEndian>

// Called inside the preview sandbox. Input is a sequence of big-endian u32
// lengths followed by encoded images, in user order. Never accept pathnames.
namespace {
QImage actionRaster(QFile &input, int degrees, int edge) {
    const auto header = input.read(4);
    if (header.size() != 4) return {};
    const auto size = qFromBigEndian<quint32>(header.constData());
    if (!size || size > 64U * 1024 * 1024) return {};
    auto bytes = input.read(size);
    if (bytes.size() != size) return {};
    QBuffer buffer(&bytes);
    if (!buffer.open(QIODevice::ReadOnly)) return {};
    QImageReader reader(&buffer);
    const QByteArray format = bytes.startsWith("\x89PNG\r\n\x1a\n") ? "png"
        : bytes.startsWith("\xff\xd8\xff") ? "jpeg" : "";
    if (format.isEmpty()) return {};
    reader.setAutoDetectImageFormat(false);
    reader.setFormat(format);
    reader.setAutoTransform(true);
    const QSize original = reader.size();
    if (original.isEmpty() || qint64(original.width()) * original.height() > 32000000)
        return {};
    auto pixels = reader.read();
    if (pixels.isNull()) return {};
    if (pixels.colorSpace().isValid()) pixels.convertToColorSpace(QColorSpace::SRgb);
    if (degrees) pixels = pixels.transformed(QTransform().rotate(degrees));
    if (edge && std::max(pixels.width(), pixels.height()) > edge)
        pixels = pixels.scaled(edge, edge, Qt::KeepAspectRatio, Qt::SmoothTransformation);
    if (pixels.isNull()) return {};
    // Copy pixels only. Do not retain location tags or reapply an EXIF rotation.
    pixels = pixels.convertToFormat(QImage::Format_RGBA8888);
    QImage clean(pixels.size(), QImage::Format_RGBA8888);
    if (clean.isNull()) return {};
    for (int y = 0; y < clean.height(); ++y)
        std::copy_n(pixels.constScanLine(y), clean.width() * 4, clean.scanLine(y));
    clean.setColorSpace(QColorSpace::SRgb);
    return clean;
}

bool actionPdf(QFile &input, QIODevice &output, int degrees, int edge) {
    QPdfWriter pdf(&output);
    pdf.setResolution(144);
    QPainter painter;
    int pages = 0;
    while (!input.atEnd()) {
        if (++pages > 64 || output.pos() > maxOutput) return false;
        const auto image = actionRaster(input, degrees, edge);
        if (image.isNull()) return false;
        const auto layout = image.width() > image.height()
            ? QPageLayout::Landscape : QPageLayout::Portrait;
        if (!pdf.setPageOrientation(layout)) return false;
        if (pages == 1 ? !painter.begin(&pdf) : !pdf.newPage()) return false;
        const QSize area(pdf.width(), pdf.height());
        QRect page(QPoint(), image.size().scaled(area, Qt::KeepAspectRatio));
        page.moveCenter(QRect(QPoint(), area).center());
        painter.drawImage(page, image);
    }
    return pages && painter.end();
}

int imageAction(QFile &input, qint64 size, const QStringList &args) {
    if (args.size() != 5 || size < 5 || size > maxImageInput) return error("invalid_action");
    bool valid = false;
    const int degrees = args[3].toInt(&valid);
    if (!valid || degrees < 0 || degrees > 270 || degrees % 90) return error("invalid_angle");
    const int edge = args[4].toInt(&valid);
    if (!valid || edge < 0 || edge > 32768) return error("invalid_size");
    QByteArray bytes;
    QBuffer output(&bytes);
    if (!output.open(QIODevice::WriteOnly)) return error("output_failed");
    if (args[2] == "pdf") {
        if (!actionPdf(input, output, degrees, edge)) return error("pdf_failed");
    } else {
        const auto image = actionRaster(input, degrees, edge);
        if (image.isNull() || !input.atEnd()) return error("invalid_image");
        if (args[2] == "jpeg") {
            QImage opaque(image.size(), QImage::Format_RGB32);
            if (opaque.isNull()) return error("output_failed");
            opaque.fill(Qt::white);
            QPainter painter(&opaque);
            painter.drawImage(0, 0, image);
            if (!painter.end() || !opaque.save(&output, "JPEG", 95)) return error("jpeg_failed");
        } else if (args[2] != "png" || !image.save(&output, "PNG")) {
            return error("png_failed");
        }
    }
    if (bytes.isEmpty() || bytes.size() > maxOutput - 2) return error("output_too_large");
    return writeAll(QByteArray("A\n") + bytes) ? 0 : 121;
}
}
