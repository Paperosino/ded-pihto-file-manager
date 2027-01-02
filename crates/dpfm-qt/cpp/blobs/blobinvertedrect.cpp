#include "blobinvertedrect.h"

#include <QSGGeometry>
#include <QSGGeometryNode>
#include <QSGNode>

#include <algorithm>
#include <cstring>

#include "blobgroup.h"
#include "blobmaterial.h"

namespace dpfm::blobs {

namespace {
/// Two triangles per side of the rectangular band around the hole.
void setFrameIndices(quint16* idx) {
    const quint16 frame[] = { 0, 1, 4, 1, 5, 4, 1, 2, 5, 2, 6, 5, 2, 3, 6, 3, 7, 6, 3, 0, 7, 0, 4, 7 };
    std::copy(frame, frame + 24, idx);
}
} // namespace

BlobInvertedRect::BlobInvertedRect(QQuickItem* parent)
    : BlobShape(parent) {}

BlobInvertedRect::~BlobInvertedRect() = default;

qreal BlobInvertedRect::borderLeft() const {
    return mBorderLeft;
}

void BlobInvertedRect::setBorderLeft(qreal v) {
    if (qFuzzyCompare(mBorderLeft, v))
        return;
    mBorderLeft = v;
    emit borderLeftChanged();
    update();
}

qreal BlobInvertedRect::borderRight() const {
    return mBorderRight;
}

void BlobInvertedRect::setBorderRight(qreal v) {
    if (qFuzzyCompare(mBorderRight, v))
        return;
    mBorderRight = v;
    emit borderRightChanged();
    update();
}

qreal BlobInvertedRect::borderTop() const {
    return mBorderTop;
}

void BlobInvertedRect::setBorderTop(qreal v) {
    if (qFuzzyCompare(mBorderTop, v))
        return;
    mBorderTop = v;
    emit borderTopChanged();
    update();
}

qreal BlobInvertedRect::borderBottom() const {
    return mBorderBottom;
}

void BlobInvertedRect::setBorderBottom(qreal v) {
    if (qFuzzyCompare(mBorderBottom, v))
        return;
    mBorderBottom = v;
    emit borderBottomChanged();
    update();
}

bool BlobInvertedRect::isInvertedRect() const {
    return true;
}

void BlobInvertedRect::updatePolish() {
    // The frame always covers the whole group: every shape is merged into it, so the
    // rect list must include siblings that do not intersect the thin border band.
    if (!group())
        return;
    const auto pad = static_cast<float>(group()->smoothing());
    const float padding =
        std::max(pad, static_cast<float>(group()->shadowSize() + std::abs(group()->shadowOffset())));
    const QPointF scene = mapToScene(QPointF(0, 0));
    mLocalPaddedRect = { 0, 0, width(), height() };
    mCachedPaddedX = static_cast<float>(scene.x());
    mCachedPaddedY = static_cast<float>(scene.y());
    mCachedPaddedW = static_cast<float>(width());
    mCachedPaddedH = static_cast<float>(height());
    Q_UNUSED(padding);

    mCachedRects.clear();
    mCachedMyIndex = -1;
    for (BlobShape* other : group()->shapes()) {
        // Only real shapes merge into the frame; nested frames are not supported.
        if (!other || other == this || other->isInvertedRect())
            continue;
        if (!other->isVisible() || other->width() <= 0 || other->height() <= 0)
            continue;
        if (mCachedRects.size() >= kMaxRects)
            break;
        BlobRectData r;
        other->writeRectDataForGroup(r, other->mapToScene(QPointF(0, 0)));
        mCachedRects.append(r);
    }
    for (qsizetype i = 0; i < mCachedRects.size(); ++i) {
        quint32 mask = 0;
        for (qsizetype j = 0; j < mCachedRects.size(); ++j) {
            if (j != i)
                mask |= (1u << static_cast<quint32>(j));
        }
        mCachedRects[i].excludeMask = mask;
    }
}

void BlobInvertedRect::cornerRadii(float out[4]) const {
    BlobShape::cornerRadii(out);
}

QSGNode* BlobInvertedRect::updatePaintNode(QSGNode* oldNode, UpdatePaintNodeData*) {
    if (!group()) {
        delete oldNode;
        return nullptr;
    }
    const float pad = static_cast<float>(group()->smoothing());
    const float inset = pad * 2.0f;
    const float holeLeft = static_cast<float>(mBorderLeft) + inset;
    const float holeTop = static_cast<float>(mBorderTop) + inset;
    const float holeRight = static_cast<float>(width() - mBorderRight) - inset;
    const float holeBot = static_cast<float>(height() - mBorderBottom) - inset;
    if (holeLeft >= holeRight || holeTop >= holeBot)
        return BlobShape::updatePaintNode(oldNode, nullptr);

    auto* node = static_cast<QSGGeometryNode*>(oldNode);
    if (!node || node->geometry()->vertexCount() != 8) {
        delete oldNode;
        node = new QSGGeometryNode;
        auto* geometry =
            new QSGGeometry(QSGGeometry::defaultAttributes_TexturedPoint2D(), 8, 24, QSGGeometry::UnsignedShortType);
        geometry->setDrawingMode(QSGGeometry::DrawTriangles);
        node->setGeometry(geometry);
        node->setFlag(QSGNode::OwnsGeometry);
        setFrameIndices(geometry->indexDataAsUShort());
        auto* material = new BlobMaterial;
        material->setFlag(QSGMaterial::Blending);
        node->setMaterial(material);
        node->setFlag(QSGNode::OwnsMaterial);
    }

    const auto x0 = 0.0f;
    const auto y0 = 0.0f;
    const float x1 = static_cast<float>(width());
    const float y1 = static_cast<float>(height());
    auto* v = node->geometry()->vertexDataAsTexturedPoint2D();
    v[0].set(x0, y0, 0.0f, 0.0f);
    v[1].set(x1, y0, 1.0f, 0.0f);
    v[2].set(x1, y1, 1.0f, 1.0f);
    v[3].set(x0, y1, 0.0f, 1.0f);
    v[4].set(holeLeft, holeTop, holeLeft / x1, holeTop / y1);
    v[5].set(holeRight, holeTop, holeRight / x1, holeTop / y1);
    v[6].set(holeRight, holeBot, holeRight / x1, holeBot / y1);
    v[7].set(holeLeft, holeBot, holeLeft / x1, holeBot / y1);
    node->markDirty(QSGNode::DirtyGeometry);

    auto* material = static_cast<BlobMaterial*>(node->material());
    material->mPaddedX = mCachedPaddedX;
    material->mPaddedY = mCachedPaddedY;
    material->mPaddedW = mCachedPaddedW;
    material->mPaddedH = mCachedPaddedH;
    material->mSmoothFactor = pad;
    material->mMyIndex = mCachedMyIndex;
    material->mColor = group()->color();
    material->mShadowColor = group()->shadowColor();
    material->mShadowSize = static_cast<float>(group()->shadowSize());
    material->mShadowOffset = static_cast<float>(group()->shadowOffset());
    material->mHasInverted = 1;
    material->mInvertedRadius = static_cast<float>(radius());
    const float innerCx = (holeLeft + holeRight) * 0.5f;
    const float innerCy = (holeTop + holeBot) * 0.5f;
    material->mInvertedOuter[0] = x1 * 0.5f;
    material->mInvertedOuter[1] = y1 * 0.5f;
    material->mInvertedOuter[2] = x1 * 0.5f;
    material->mInvertedOuter[3] = y1 * 0.5f;
    material->mInvertedInner[0] = innerCx;
    material->mInvertedInner[1] = innerCy;
    material->mInvertedInner[2] = (holeRight - holeLeft) * 0.5f;
    material->mInvertedInner[3] = (holeBot - holeTop) * 0.5f;
    const int count = std::min<int>(static_cast<int>(mCachedRects.size()), kMaxRects);
    material->mRectCount = count;
    for (int i = 0; i < count; ++i)
        material->mRects[i] = mCachedRects[i];
    node->markDirty(QSGNode::DirtyMaterial);
    return node;
}

} // namespace dpfm::blobs
