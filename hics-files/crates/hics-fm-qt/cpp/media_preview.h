#pragma once
#include <QTransform>
#include <array>
#include <cmath>
#include <libraw/libraw.h>
#include <memory>
#include <omp.h>
#include <poppler/cpp/poppler-document.h>
#include <poppler/cpp/poppler-page-renderer.h>
#include <poppler/cpp/poppler-page.h>
extern "C" {
#include <libavcodec/avcodec.h>
#include <libavformat/avformat.h>
#include <libavutil/display.h>
#include <libswscale/swscale.h>
}

namespace media {
// All codecs operate on descriptor zero after the same filter as the raster
// worker. No URL, probing of playlists, or secondary input is permitted.
QImage document(uchar *data, int size, QSize target) {
  std::unique_ptr<poppler::document> doc(poppler::document::load_from_raw_data(
      reinterpret_cast<char *>(data), size));
  if (!doc || doc->is_locked() || doc->pages() < 1)
    return {};
  std::unique_ptr<poppler::page> first(doc->create_page(0));
  if (!first)
    return {};
  auto box = first->page_rect();
  if (!(box.width() > 0 && box.height() > 0))
    return {};
  const double dpi = std::min({288., 72. * target.width() / box.width(),
                               72. * target.height() / box.height()});
  if (!std::isfinite(dpi) || dpi <= 0)
    return {};
  std::fprintf(stderr, "first page %.3f dpi\n", dpi);
  poppler::page_renderer renderer;
  renderer.set_image_format(poppler::image::format_argb32);
  auto page = renderer.render_page(first.get(), dpi, dpi);
  if (!page.is_valid())
    return {};
  return QImage(reinterpret_cast<const uchar *>(page.const_data()),
                page.width(), page.height(), page.bytes_per_row(),
                QImage::Format_ARGB32)
      .copy();
}
QImage camera(uchar *data, int size) {
  omp_set_num_threads(1);
  LibRaw raw;
  if (raw.open_buffer(data, size) != LIBRAW_SUCCESS)
    return {};
  if (raw.unpack_thumb() == LIBRAW_SUCCESS) {
    auto &t = raw.imgdata.thumbnail;
    if (t.tformat == LIBRAW_THUMBNAIL_JPEG && t.tlength <= 16 * 1024 * 1024) {
      QByteArray bytes = QByteArray::fromRawData(t.thumb, int(t.tlength));
      QBuffer src(&bytes);
      src.open(QIODevice::ReadOnly);
      QImageReader reader(&src, "jpeg");
      reader.setAutoDetectImageFormat(false);
      if (reader.size().isValid()) {
        if (reader.size().width() > 1600 || reader.size().height() > 1200)
          reader.setScaledSize(
              reader.size().scaled(1600, 1200, Qt::KeepAspectRatio));
        auto image = reader.read();
        if (!image.isNull())
          return image;
      }
    }
  }
  auto &params = raw.imgdata.params;
  params.half_size = 1;
  params.output_bps = 8;
  params.use_camera_wb = 1;
  auto &s = raw.imgdata.sizes;
  if (!s.raw_width || !s.raw_height ||
      qint64(s.raw_width) * s.raw_height > 64000000)
    return {};
  if (raw.unpack() != LIBRAW_SUCCESS || raw.dcraw_process() != LIBRAW_SUCCESS)
    return {};
  std::unique_ptr<libraw_processed_image_t, decltype(&LibRaw::dcraw_clear_mem)>
      img(raw.dcraw_make_mem_image(), LibRaw::dcraw_clear_mem);
  if (!img || img->type != LIBRAW_IMAGE_BITMAP || img->colors != 3 ||
      img->bits != 8 || img->data_size < quint64(img->width) * img->height * 3)
    return {};
  return QImage(img->data, img->width, img->height, img->width * 3,
                QImage::Format_RGB888)
      .copy();
}

struct Input {
  qint64 size, offset = 0;
  qint64 remaining = INT64_MAX;
  AVIOContext *io = nullptr;
  AVFormatContext *fmt = nullptr;
  ~Input() {
    avformat_close_input(&fmt);
    if (io) {
      av_freep(&io->buffer);
      avio_context_free(&io);
    }
  }
  static int read(void *ctx, uint8_t *dst, int n) {
    auto &in = *static_cast<Input *>(ctx);
    if (in.remaining <= 0 || n <= 0)
      return AVERROR(EIO);
    auto count = ::pread(0, dst, size_t(std::min<qint64>(n, in.remaining)), in.offset);
    if (count <= 0)
      return count == 0 ? AVERROR_EOF : AVERROR(errno);
    in.remaining -= count;
    in.offset += count;
    return int(count);
  }
  static int64_t seek(void *ctx, int64_t pos, int whence) {
    auto &in = *static_cast<Input *>(ctx);
    whence &= ~AVSEEK_FORCE;
    if (whence == AVSEEK_SIZE)
      return in.size;
    if (whence != SEEK_END && whence != SEEK_SET && whence != SEEK_CUR)
      return AVERROR(EINVAL);
    auto base = whence == SEEK_SET   ? 0
                : whence == SEEK_END ? in.size
                                     : in.offset;
    if (pos < -base || pos > in.size - base)
      return AVERROR(EINVAL);
    return in.offset = base + pos;
  }
  bool open() {
    auto *buf = static_cast<uint8_t *>(av_malloc(65536));
    if (!buf)
      return false;
    io = avio_alloc_context(buf, 65536, 0, this, read, nullptr, seek);
    if (!io) {
      av_free(buf);
      return false;
    }
    fmt = avformat_alloc_context();
    if (!fmt)
      return false;
    fmt->pb = io;
    fmt->flags |= AVFMT_FLAG_CUSTOM_IO;
    fmt->format_whitelist =
        av_strdup("mov,mp4,m4a,3gp,3g2,mj2,matroska,webm,avi,mp3,flac,wav,ogg");
    fmt->protocol_whitelist = av_strdup("");
    fmt->max_streams = 32;
    fmt->probesize = 2 * 1024 * 1024;
    fmt->max_analyze_duration = 2000000;
    return fmt->format_whitelist && fmt->protocol_whitelist &&
           avformat_open_input(&fmt, nullptr, nullptr, nullptr) >= 0 &&
           avformat_find_stream_info(fmt, nullptr) >= 0;
  }
};

// Decode the transfer curve to relative linear luminance, compress highlights
// with Reinhard and encode for an SDR display.
int sdr(double v, bool pq) {
  double linear;
  if (pq) {
    double t = std::pow(v, 32. / 2523);
    linear = 100 * std::pow(std::max(t - 3424. / 4096, 0.) /
                                (2413. / 128 - 2392. / 128 * t),
                            16384. / 2610);
  } else
    linear =
        10 * (v <= .5
                  ? v * v / 3
                  : (std::exp((v - .55991073) / .17883277) + .28466892) / 12);
  return int(255 * std::pow(linear / (1 + linear), 1 / 2.2) + .5);
}
QImage raster(AVFrame *f, AVStream *st, QSize target) {
  if (f->width <= 0 || f->height <= 0 ||
      qint64(f->width) * f->height > 64000000)
    return {};
  const auto *side = av_packet_side_data_get(st->codecpar->coded_side_data,
                                             st->codecpar->nb_coded_side_data,
                                             AV_PKT_DATA_DISPLAYMATRIX);
  double angle = side && side->size >= 36
                     ? -av_display_rotation_get(
                           reinterpret_cast<const int32_t *>(side->data))
                     : 0;
  if (!std::isfinite(angle))
    angle = 0;
  if (std::abs(std::sin(angle * M_PI / 180)) > .99)
    target.transpose();
  auto dest = QSize(f->width, f->height)
                  .scaled(target, Qt::KeepAspectRatio)
                  .expandedTo(QSize(1, 1));
  QImage out(dest, QImage::Format_RGB888);
  if (out.isNull())
    return {};
  SwsContext *s = sws_getContext(f->width, f->height, AVPixelFormat(f->format),
                                 out.width(), out.height(), AV_PIX_FMT_RGB24,
                                 SWS_BILINEAR, nullptr, nullptr, nullptr);
  if (!s)
    return {};
  uint8_t *pixels[] = {out.bits(), nullptr, nullptr, nullptr};
  int stride[] = {int(out.bytesPerLine()), 0, 0, 0};
  int rows = sws_scale(s, f->data, f->linesize, 0, f->height, pixels, stride);
  sws_freeContext(s);
  if (rows != out.height())
    return {};
  auto trc = f->color_trc == AVCOL_TRC_UNSPECIFIED ? st->codecpar->color_trc
                                                   : f->color_trc;
  if (trc == AVCOL_TRC_SMPTE2084 || trc == AVCOL_TRC_ARIB_STD_B67) {
    uchar lut[256];
    for (int i = 0; i < 256; ++i)
      lut[i] = uchar(sdr(i / 255., trc == AVCOL_TRC_SMPTE2084));
    for (int y = 0; y < rows; ++y) {
      auto *line = out.scanLine(y);
      for (int x = 0; x < out.width() * 3; ++x)
        line[x] = lut[line[x]];
    }
  }
  return out.transformed(QTransform().rotate(angle));
}
struct Codec {
  AVCodecContext *ctx = nullptr;
  AVFrame *frame = av_frame_alloc();
  AVPacket *packet = av_packet_alloc();
  ~Codec() {
    av_packet_free(&packet);
    av_frame_free(&frame);
    avcodec_free_context(&ctx);
  }
  bool open(AVStream *st) {
    auto *decoder = avcodec_find_decoder(st->codecpar->codec_id);
    if (!decoder || !frame || !packet)
      return false;
    ctx = avcodec_alloc_context3(decoder);
    if (!ctx || avcodec_parameters_to_context(ctx, st->codecpar) < 0)
      return false;
    ctx->thread_count = 1;
    ctx->max_pixels = 64000000;
    return avcodec_open2(ctx, decoder, nullptr) >= 0;
  }
};
QImage spectrum(const std::vector<double> &samples) {
  if (samples.size() < 256)
    return {};
  QImage out(256, 128, QImage::Format_RGB32);
  for (int x = 0; x < 256; x++) {
    auto start = size_t(x) * (samples.size() - 256) / 255;
    for (int k = 0; k < 128; k++) {
      double re = 0, im = 0, phase = 2 * M_PI * k / 256;
      double c = std::cos(phase), s = std::sin(phase), a = 1, b = 0;
      for (int j = 0; j < 256; j++) {
        double v =
            samples[start + j] * (.5 - .5 * std::cos(2 * M_PI * j / 255));
        re += v * a;
        im += v * b;
        double n = a * c - b * s;
        b = b * c + a * s;
        a = n;
      }
      double l = std::clamp(std::log1p(std::hypot(re, im) * 100) / 8., 0., 1.);
      out.setPixel(
          x, 127 - k,
          qRgb(int(38 + 214 * l), int(18 + 176 * l * l), int(65 + 128 * l)));
    }
  }
  return out;
}
QImage clip(qint64 length, QSize target, int position) {
  Input input{length};
  if (position >= 0) input.remaining = 16 * 1024 * 1024;
  if (!input.open())
    return {};
  auto *fmt = input.fmt;
  int video = -1, audio = -1, cover = -1;
  for (unsigned i = 0; i < fmt->nb_streams; i++) {
    auto *st = fmt->streams[i];
    if (st->disposition & AV_DISPOSITION_ATTACHED_PIC)
      cover = int(i);
    else if (st->codecpar->codec_type == AVMEDIA_TYPE_VIDEO && video < 0)
      video = int(i);
    else if (st->codecpar->codec_type == AVMEDIA_TYPE_AUDIO && audio < 0)
      audio = int(i);
  }
  if (position >= 0 && (video < 0 || fmt->duration <= 0)) return {};
  if (video < 0 && cover >= 0) {
    auto *st = fmt->streams[cover];
    Codec c;
    if (c.open(st) && avcodec_send_packet(c.ctx, &st->attached_pic) >= 0 &&
        avcodec_receive_frame(c.ctx, c.frame) >= 0)
      return raster(c.frame, st, target);
  }
  int index = video >= 0 ? video : audio;
  if (index < 0)
    return {};
  auto *stream = fmt->streams[index];
  Codec c;
  if (!c.open(stream))
    return {};
  int64_t at = AV_NOPTS_VALUE;
  if (video >= 0 && (position >= 0 || fmt->duration >= 2 * AV_TIME_BASE)) {
    auto delta =
        av_rescale_q(position < 0 ? fmt->duration / 10 : av_rescale(fmt->duration, position, 10000), AV_TIME_BASE_Q, stream->time_base);
    auto start = stream->start_time == AV_NOPTS_VALUE ? 0 : stream->start_time;
    if (delta < 0 || start > INT64_MAX - delta)
      return {};
    at = start + delta;
    if (av_seek_frame(fmt, index, at, AVSEEK_FLAG_BACKWARD) < 0)
      return {};
  }
  std::vector<double> samples;
  QImage last;
  for (int i = 0; i < (position < 0 ? 4096 : 512); ++i) {
    av_packet_unref(c.packet);
    const int readResult = av_read_frame(fmt, c.packet);
    if (position >= 0 && readResult < 0 && readResult != AVERROR_EOF) return {};
    bool eof = readResult < 0;
    if (!eof && c.packet->stream_index != index)
      continue;
    if (avcodec_send_packet(c.ctx, eof ? nullptr : c.packet) < 0)
      break;
    while (avcodec_receive_frame(c.ctx, c.frame) >= 0) {
      auto *f = c.frame;
      if (video >= 0) {
        if (position >= 0) {
          const auto stamp = f->best_effort_timestamp;
          if (stamp == AV_NOPTS_VALUE) continue;
          if (stamp > at && !last.isNull()) return last;
          last = raster(f, stream, target);
          if (stamp >= at) return last;
          continue;
        }
        if (at == AV_NOPTS_VALUE ||
            f->best_effort_timestamp == AV_NOPTS_VALUE ||
            f->best_effort_timestamp >= at)
          return raster(f, stream, target);
        continue;
      }
      auto format = AVSampleFormat(f->format);
      int step = av_sample_fmt_is_planar(format) ? 1 : f->ch_layout.nb_channels;
      if (step <= 0 || !f->data[0])
        return {};
      for (int j = 0; j < f->nb_samples && samples.size() < 96000; j++) {
        auto n = size_t(j) * step;
        switch (av_get_packed_sample_fmt(format)) {
        case AV_SAMPLE_FMT_FLT:
          samples.push_back(reinterpret_cast<float *>(f->data[0])[n]);
          break;
        case AV_SAMPLE_FMT_S16:
          samples.push_back(reinterpret_cast<int16_t *>(f->data[0])[n] /
                            32768.);
          break;
        case AV_SAMPLE_FMT_S32:
          samples.push_back(reinterpret_cast<int32_t *>(f->data[0])[n] /
                            2147483648.);
          break;
        default:
          return {};
        }
        if (!std::isfinite(samples.back()))
          return {};
      }
      if (samples.size() >= 96000)
        return spectrum(samples);
    }
    if (eof && position >= 0) return last;
    if (eof)
      break;
  }
  return spectrum(samples);
}
int render(QFile &file, qint64 size, QSize target, bool thumb, int position) {
  if (size <= 0)
    return error("invalid_media");
  QImage image;
  const auto sig = file.peek(12);
  if (position >= 0) {
    target = QSize(320, 180);
    image = clip(size, target, position);
  } else if (sig.startsWith("%PDF-") || sig.startsWith("II") || sig.startsWith("MM")) {
    if (size > 512 * 1024 * 1024)
      return error("image_input_too_large");
    auto *data = file.map(0, size);
    if (!data)
      return error("read_failed");
    image = sig.startsWith("%PDF-") ? document(data, int(size), target)
                                    : camera(data, int(size));
    file.unmap(data);
  } else
    image = clip(size, target, -1);
  if (image.isNull())
    return error("invalid_media");
  auto original = image.size();
  if (image.width() > target.width() || image.height() > target.height())
    image = image.scaled(target, Qt::KeepAspectRatio, Qt::SmoothTransformation);
  QByteArray png;
  QBuffer output(&png);
  if (!output.open(QIODevice::WriteOnly) || !image.save(&output, "PNG") ||
      png.size() > (thumb ? 512 * 1024 : maxOutput) - 128)
    return error("decode_failed");
  auto dims = thumb ? QByteArray("D:") + QByteArray::number(original.width()) +
                          ":" + QByteArray::number(original.height()) + "\n"
                    : QByteArray();
  return writeAll(dims + "P\n" + png) ? 0 : 121;
}
} // namespace media
