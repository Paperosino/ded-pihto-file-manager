#include "blobmaterial.h"

#include <cstring>

#include <cstdio>
#include <cstdlib>

namespace dpfm::blobs {

using Qt::StringLiterals::operator""_s;

static_assert(sizeof(decltype(BlobRectData::excludeMask)) == sizeof(float),
    "BlobMaterial packs excludeMask into a float slot via memcpy");

namespace {
// std140 uniform layout shared with shaders/dpfm_blob.{vert,frag}.
//
// Qt sizes the uniform buffer from the shader reflection. With 16 rects the frag
// reflection reports 448 bytes, so the last rect shares its tail with the shadow
// uniforms: the CPU copy must be clipped to the block the buffer really has, never
// written past it (memcpy beyond the QByteArray corrupted the heap).
constexpr int kMatrixOffset = 0;
constexpr int kOpacityOffset = 64;
constexpr int kPaddedOffset = 68;
constexpr int kSmoothOffset = 84;
constexpr int kRectCountOffset = 88;
constexpr int kMyIndexOffset = 92;
constexpr int kColorOffset = 96;
constexpr int kHasInvertedOffset = 112;
constexpr int kInvertedRadiusOffset = 116;
constexpr int kInvertedOuterOffset = 128;
constexpr int kInvertedInnerOffset = 144;
constexpr int kRectDataOffset = 160;
constexpr int kRectStride = 80;
// Bytes available for rectData are whatever the block has after it.
} // namespace

QSGMaterialType* BlobMaterial::type() const {
    static QSGMaterialType s_type;
    return &s_type;
}

QSGMaterialShader* BlobMaterial::createShader(QSGRendererInterface::RenderMode mode) const {
    Q_UNUSED(mode);
    return new BlobMaterialShader;
}

int BlobMaterial::compare(const QSGMaterial* other) const {
    if (this < other)
        return -1;
    if (this > other)
        return 1;
    return 0;
}

BlobMaterialShader::BlobMaterialShader() {
    setShaderFileName(VertexStage, u":/hics/files/blob/dpfm_blob.vert.qsb"_s);
    setShaderFileName(FragmentStage, u":/hics/files/blob/dpfm_blob.frag.qsb"_s);
}

namespace {
/// Copy only what the uniform buffer actually holds.
void copy_if_fits(QByteArray* buf, int offset, const void* source, int bytes) {
    if (offset < 0 || bytes <= 0 || offset + bytes > buf->size())
        return;
    std::memcpy(buf->data() + offset, source, static_cast<size_t>(bytes));
}
} // namespace

bool BlobMaterialShader::updateUniformData(RenderState& state, QSGMaterial* newMaterial, QSGMaterial* oldMaterial) {
    Q_UNUSED(oldMaterial);
    auto* mat = static_cast<BlobMaterial*>(newMaterial);
    QByteArray* buf = state.uniformData();
    // Qt sizes the uniform buffer from the shader reflection. The minimum block holds
    // matrix, opacity, group state and at least one rect slot; every write below is
    // additionally bounds-checked against the buffer the renderer actually provided.
    if (buf->size() < kRectDataOffset + kRectStride)
        return false;

    if (state.isMatrixDirty()) {
        const QMatrix4x4 m = state.combinedMatrix();
        std::memcpy(buf->data() + kMatrixOffset, m.constData(), 64);
    }
    if (state.isOpacityDirty()) {
        const float opacity = state.opacity();
        std::memcpy(buf->data() + kOpacityOffset, &opacity, 4);
    }

    std::memcpy(buf->data() + kPaddedOffset, &mat->mPaddedX, 4);
    std::memcpy(buf->data() + kPaddedOffset + 4, &mat->mPaddedY, 4);
    std::memcpy(buf->data() + kPaddedOffset + 8, &mat->mPaddedW, 4);
    std::memcpy(buf->data() + kPaddedOffset + 12, &mat->mPaddedH, 4);
    std::memcpy(buf->data() + kSmoothOffset, &mat->mSmoothFactor, 4);
    std::memcpy(buf->data() + kRectCountOffset, &mat->mRectCount, 4);
    std::memcpy(buf->data() + kMyIndexOffset, &mat->mMyIndex, 4);

    const float color[4] = { mat->mColor.redF(), mat->mColor.greenF(), mat->mColor.blueF(), mat->mColor.alphaF() };
    std::memcpy(buf->data() + kColorOffset, color, 16);

    std::memcpy(buf->data() + kHasInvertedOffset, &mat->mHasInverted, 4);
    std::memcpy(buf->data() + kInvertedRadiusOffset, &mat->mInvertedRadius, 4);
    std::memcpy(buf->data() + kInvertedOuterOffset, mat->mInvertedOuter, 16);
    std::memcpy(buf->data() + kInvertedInnerOffset, mat->mInvertedInner, 16);

    const int blockSize = static_cast<int>(buf->size());
    // Only whole rect slots that fit inside the real block are uploaded.
    const int fits = (blockSize - kRectDataOffset) / kRectStride;
    const int count = qBound(0, qMin(mat->mRectCount, qMin(kMaxRects, fits)), fits);
    for (int i = 0; i < count; ++i) {
        const auto& r = mat->mRects[i];
        const int base = kRectDataOffset + i * kRectStride;
        // The shader reinterprets props.x back into an int bitmask.
        float maskAsFloat = 0;
        std::memcpy(&maskAsFloat, &r.excludeMask, sizeof(float));
        const float d0[4] = { r.cx, r.cy, r.hw, r.hh };
        const float d1[4] = { maskAsFloat, r.offsetX, r.offsetY, r.minEig };
        const float d3[4] = { r.screenHalfX, r.screenHalfY, 0.0f, 0.0f };
        copy_if_fits(buf, base, d0, 16);
        copy_if_fits(buf, base + 16, d1, 16);
        copy_if_fits(buf, base + 32, r.invDeform, 16);
        copy_if_fits(buf, base + 48, d3, 16);
        copy_if_fits(buf, base + 64, r.radius, 16);
    }

    const float shadowColor[4] = { mat->mShadowColor.redF(), mat->mShadowColor.greenF(),
        mat->mShadowColor.blueF(), mat->mShadowColor.alphaF() };
    const float shadowData[4] = { mat->mShadowSize, mat->mShadowOffset, 0, 0 };
    // Shadow uniforms sit directly after the rect array (whatever count it has).
    const int shadowBase = kRectDataOffset + count * kRectStride;
    copy_if_fits(buf, shadowBase, shadowColor, 16);
    copy_if_fits(buf, shadowBase + 16, shadowData, 16);
    return true;
}

} // namespace dpfm::blobs