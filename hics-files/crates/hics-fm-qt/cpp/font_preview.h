#pragma once
#include <ft2build.h>
#include FT_FREETYPE_H
#include FT_MULTIPLE_MASTERS_H
#include <memory>

// This code runs only after the preview child has installed its guards.
// Do not register an untrusted face in the application's font database.
namespace font_preview {
inline bool signature(const QByteArray &head) {
    return head.startsWith(QByteArrayView("\0\1\0\0", 4)) ||
           head.startsWith("OTTO") || head.startsWith("ttcf");
}

inline QImage sample(const QByteArray &bytes, int width) {
    FT_Library library{};
    if (FT_Init_FreeType(&library)) return {};
    std::unique_ptr<FT_LibraryRec_, decltype(&FT_Done_FreeType)> owner(library, FT_Done_FreeType);
    FT_Face face{};
    if (FT_New_Memory_Face(library, reinterpret_cast<const FT_Byte*>(bytes.constData()),
                           bytes.size(), 0, &face)) return {};
    std::unique_ptr<FT_FaceRec_, decltype(&FT_Done_Face)> holder(face, FT_Done_Face);
    if (!FT_IS_SCALABLE(face) || FT_Select_Charmap(face, FT_ENCODING_UNICODE)) return {};
    if (FT_HAS_MULTIPLE_MASTERS(face)) {
        FT_MM_Var *axes{};
        if (FT_Get_MM_Var(face, &axes)) return {};
        const auto freeAxes = [library](FT_MM_Var *v){ FT_Done_MM_Var(library, v); };
        std::unique_ptr<FT_MM_Var, decltype(freeAxes)> guard(axes, freeAxes);
        if (!axes->num_axis || axes->num_axis > 64) return {};
        FT_Fixed coords[64]{};
        for (FT_UInt i = 0; i < axes->num_axis; ++i) {
            const auto &axis = axes->axis[i];
            if (axis.minimum > axis.maximum) return {};
            coords[i] = axis.tag == FT_MAKE_TAG('w','g','h','t')
                ? std::clamp<FT_Fixed>(400L << 16, axis.minimum, axis.maximum) : axis.def;
        }
        if (FT_Set_Var_Design_Coordinates(face, axes->num_axis, coords)) return {};
    }
    const QString first = QStringLiteral("Aa Bb Cc 0123");
    const QString second = QStringLiteral("Съешь ещё этих мягких булок");
    auto supports = [face](const QString &line) {
        return std::all_of(line.begin(), line.end(), [face](QChar c) {
            return FT_Get_Char_Index(face, c.unicode()) != 0;
        });
    };
    if (!supports(first)) return {};
    const bool two = supports(second);
    QImage image(width, width / 2, QImage::Format_RGB32);
    if (image.isNull()) return {};
    image.fill(Qt::white);
    auto draw = [&](const QString &line, int baseline) {
        constexpr auto flags = FT_LOAD_NO_HINTING | FT_LOAD_NO_BITMAP;
        auto measure = [&](int px) -> qint64 {
            if (FT_Set_Pixel_Sizes(face, 0, px)) return 0;
            qint64 total = 0;
            for (auto c : line) {
                if (FT_Load_Char(face, c.unicode(), flags) ||
                    face->glyph->advance.x < 0 || face->glyph->advance.x > 64 * width) return 0;
                total += face->glyph->advance.x;
            }
            return total;
        };
        auto reference = measure(32);
        if (!reference) return false;
        int px = int(std::clamp<qint64>(32LL * width * 64 * 4 / (5 * reference), 1, width / 5));
        auto length = measure(px);
        if (!length || length > width * 64) return false;
        qint64 pen = (width * 64 - length) / 2;
        bool ink = false;
        for (auto c : line) {
            if (FT_Load_Char(face, c.unicode(), flags)) return false;
            auto g = face->glyph;
            if (g->metrics.width > width * 64 || g->metrics.height > width * 64 ||
                FT_Render_Glyph(g, FT_RENDER_MODE_NORMAL)) return false;
            const auto &b = g->bitmap;
            if (b.pixel_mode != FT_PIXEL_MODE_GRAY || b.width > unsigned(width) ||
                b.rows > unsigned(width) || b.pitch < int(b.width)) return false;
            for (unsigned y = 0; y < b.rows; ++y) {
                const qint64 dy = qint64(baseline) - g->bitmap_top + y;
                if (dy < 0 || dy >= image.height()) continue;
                auto row = reinterpret_cast<QRgb*>(image.scanLine(int(dy)));
                for (unsigned x = 0; x < b.width; ++x) {
                    const qint64 dx = pen / 64 + g->bitmap_left + x;
                    if (dx < 0 || dx >= width) continue;
                    int shade = 255 - b.buffer[size_t(y) * b.pitch + x];
                    if (shade < qRed(row[dx])) {
                        row[dx] = qRgb(shade, shade, shade);
                        ink = true;
                    }
                }
            }
            pen += g->advance.x;
        }
        return ink;
    };
    if (!draw(first, width * (two ? 24 : 30) / 100) ||
        (two && !draw(second, width * 39 / 100))) return {};
    return image;
}
}
