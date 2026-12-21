#pragma once
#include <png.h>
#include <vector>

// No owning locals across libpng's longjmp. The caller owns both workspaces.
struct PngRows {
  struct Sum {
    quint64 red = 0, green = 0, blue = 0, alpha = 0, count = 0;
  };
  std::vector<png_byte> row;
  std::vector<Sum> sums;
  QImage output;

  bool read(png_structp png, png_infop info, QFile &file, QSize source) {
    if (setjmp(png_jmpbuf(png)))
      return false;
    png_set_read_fn(png, &file,
                    [](png_structp p, png_bytep dst, png_size_t len) {
                      auto *input = static_cast<QFile *>(png_get_io_ptr(p));
                      if (input->read(reinterpret_cast<char *>(dst),
                                      qint64(len)) != qint64(len))
                        png_error(p, "short input");
                    });
    png_set_chunk_malloc_max(png, 1024 * 1024);
    png_set_chunk_cache_max(png, 64);
    png_read_info(png, info);
    const int w = source.width(), h = source.height();
    if (int(png_get_image_width(png, info)) != w ||
        int(png_get_image_height(png, info)) != h)
      return false;
    const int type = png_get_color_type(png, info);
    if (png_get_bit_depth(png, info) == 16)
      png_set_strip_16(png);
    png_set_expand(png);
    if (!(type & PNG_COLOR_MASK_COLOR))
      png_set_gray_to_rgb(png);
    if (!(type & PNG_COLOR_MASK_ALPHA) &&
        !png_get_valid(png, info, PNG_INFO_tRNS))
      png_set_add_alpha(png, 255, PNG_FILLER_AFTER);
    int passes = png_set_interlace_handling(png);
    png_read_update_info(png, info);
    if (png_get_rowbytes(png, info) != size_t(w) * 4)
      return false;
    png_charp name;
    int compression;
    png_bytep profile;
    png_uint_32 length;
    if (png_get_iCCP(png, info, &name, &compression, &profile, &length))
      output.setColorSpace(QColorSpace::fromIccProfile(
          QByteArray(reinterpret_cast<char *>(profile), length)));
    for (int pass = 0; pass < passes; ++pass) {
      for (int y = 0; y < h; ++y) {
        png_read_row(png, row.data(), nullptr);
        if (passes > 1 && !PNG_ROW_IN_INTERLACE_PASS(y, pass))
          continue;
        auto *line =
            sums.data() + (qint64(y) * output.height() / h) * output.width();
        for (int x = passes == 1 ? 0 : PNG_PASS_START_COL(pass); x < w;
             x += passes == 1 ? 1 : PNG_PASS_COL_OFFSET(pass)) {
          auto &s = line[qint64(x) * output.width() / w];
          const auto *v = row.data() + 4 * x;
          s.red += v[0] * v[3];
          s.green += v[1] * v[3];
          s.blue += v[2] * v[3];
          s.alpha += v[3];
          ++s.count;
        }
      }
    }
    png_read_end(png, nullptr);
    return true;
  }

  QImage decode(QFile &file, QSize source, QSize target) {
    if (!file.seek(0) || source.width() > 131072 || source.height() > 131072)
      return {};
    output = QImage(target, QImage::Format_RGBA8888);
    if (output.isNull())
      return {};
    row.resize(size_t(source.width()) * 4);
    sums.resize(size_t(target.width()) * target.height());
    auto *png = png_create_read_struct(PNG_LIBPNG_VER_STRING, nullptr, nullptr,
                                       nullptr);
    if (!png)
      return {};
    auto *info = png_create_info_struct(png);
    bool ok = info && read(png, info, file, source);
    png_destroy_read_struct(&png, &info, nullptr);
    if (!ok)
      return {};
    auto *pixel = output.bits();
    for (const auto &s : sums) {
      if (!s.count)
        return {};
      const quint64 weight = std::max<quint64>(1, s.alpha);
      for (auto channel : {s.red, s.green, s.blue})
        *pixel++ = uchar((channel + weight / 2) / weight);
      *pixel++ = uchar((s.alpha + s.count / 2) / s.count);
    }
    return output;
  }
};
