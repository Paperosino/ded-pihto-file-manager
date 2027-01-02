#pragma once

#include <qcolor.h>
#include <qqmlengine.h>
#include <qsgmaterial.h>
#include <qsgmaterialshader.h>

namespace dpfm::blobs {

/// Maximum number of merged rectangles in one SDF group.
///
/// The blob fragment shader keeps a fixed `vec4 rectData[16]` uniform array
/// (five vec4 slots per rectangle), so this number must match the declaration
/// in `shaders/dpfm_blob.frag`. A group never silently drops shapes: the
/// renderer clamps to this budget and callers must keep one membrane small
/// (VIS-186: no unbounded blob groups, never one group per file list).
inline constexpr int kMaxRects = 16;

/// Per-rectangle data uploaded for one draw call, in scene coordinates.
struct BlobRectData {
    float cx = 0, cy = 0, hw = 0, hh = 0;
    float offsetX = 0, offsetY = 0;
    float minEig = 1.0f;
    // Inverse of the 2x2 deformation matrix, column-major for GLSL.
    float invDeform[4] = { 1, 0, 0, 1 };
    // Screen-space axis-aligned half extents of the deformed rectangle.
    float screenHalfX = 0, screenHalfY = 0;
    // Effective per-corner radii (tr, br, bl, tl), pre-computed on the CPU.
    float radius[4] = { 0, 0, 0, 0 };
    // Bits of indices that must not be smooth-merged with this rectangle.
    quint32 excludeMask = 0;
};

/// Scene-graph material that carries the whole group state to the SDF shader.
class BlobMaterial : public QSGMaterial {
public:
    [[nodiscard]] QSGMaterialType* type() const override;
    [[nodiscard]] QSGMaterialShader* createShader(QSGRendererInterface::RenderMode mode) const override;
    int compare(const QSGMaterial* other) const override;

    float mPaddedX = 0;
    float mPaddedY = 0;
    float mPaddedW = 0;
    float mPaddedH = 0;
    float mSmoothFactor = 32.0f;
    int mRectCount = 0;
    int mMyIndex = -2;
    QColor mColor{ 0x44, 0x88, 0xff };
    int mHasInverted = 0;
    float mInvertedRadius = 0;
    float mInvertedOuter[4] = {};
    float mInvertedInner[4] = {};
    BlobRectData mRects[kMaxRects] = {};
    QColor mShadowColor{ Qt::transparent };
    float mShadowSize = 0;
    float mShadowOffset = 0;
};

/// Shader wrapper for `dpfm_blob.vert.qsb` / `dpfm_blob.frag.qsb`.
class BlobMaterialShader : public QSGMaterialShader {
public:
    BlobMaterialShader();
    bool updateUniformData(RenderState& state, QSGMaterial* newMaterial, QSGMaterial* oldMaterial) override;
};

} // namespace dpfm::blobs