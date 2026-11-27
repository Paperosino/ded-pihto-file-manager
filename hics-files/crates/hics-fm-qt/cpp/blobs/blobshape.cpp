#include "blobshape.h"

#include "blobgroup.h"

#include <QSGGeometry>
#include <QSGGeometryNode>
#include <QSGSimpleRectNode>

#include "../blob_raster.h"
#include <QColor>
#include <QQuickWindow>

#include <algorithm>
#include <cmath>
#include <cstring>
#include <cstdio>
#include <QtGlobal>

namespace dpfm::blobs {

namespace {

/// Margin added around a shape so the fillet and the shadow fit inside its draw quad.
float deformPadding(float /*deformation*/, float /*hw*/, float /*hh*/) {
    // dpfm blobs do not deform under pointer motion (VIS-173 keeps bounded shapes);
    // the hook stays so a future dock-like feedback can be added without touching layout.
    return 0.0f;
}

float cpuSdBox(float px, float py, float cx, float cy, float hw, float hh) {
    const float dx = std::abs(px - cx) - hw;
    const float dy = std::abs(py - cy) - hh;
    const float mdx = std::max(dx, 0.0f);
    const float mdy = std::max(dy, 0.0f);
    return std::sqrt(mdx * mdx + mdy * mdy) + std::min(std::max(dx, dy), 0.0f);
}

float cpuSmoothstep(float edge0, float edge1, float x) {
    if (edge1 == edge0)
        return x < edge0 ? 0.0f : 1.0f;
    const float t = std::clamp((x - edge0) / (edge1 - edge0), 0.0f, 1.0f);
    return t * t * (3.0f - 2.0f * t);
}

/// Continuous two-sided window: a corner is squared only near a neighbour's edge.
float cornerFillFactor(float sd, float smoothFactor) {
    const float outside = cpuSmoothstep(0.0f, smoothFactor, sd);
    const float inside = cpuSmoothstep(0.0f, -smoothFactor, sd);
    return std::max(outside, inside);
}

// Corner order matches BlobRectData::radius: TR, BR, BL, TL.
void rectCorners(const BlobRectData& r, float outX[4], float outY[4]) {
    outX[0] = r.cx + r.hw;
    outY[0] = r.cy - r.hh;
    outX[1] = r.cx + r.hw;
    outY[1] = r.cy + r.hh;
    outX[2] = r.cx - r.hw;
    outY[2] = r.cy + r.hh;
    outX[3] = r.cx - r.hw;
    outY[3] = r.cy - r.hh;
}

} // namespace

BlobShape::BlobShape(QQuickItem* parent)
    : QQuickItem(parent) {
    setFlag(ItemHasContents);
    // The shape paints only the membrane; it never takes pointer input itself.
    setAcceptedMouseButtons(Qt::NoButton);
}

BlobGroup* BlobShape::group() const {
    return mGroup;
}

void BlobShape::setGroup(BlobGroup* g) {
    if (mGroup == g)
        return;
    if (mGroup)
        mGroup->removeShape(this);
    mGroup = g;
    if (mGroup)
        mGroup->addShape(this);
    emit groupChanged();
    mPolishPending = true;
    update();
}

qreal BlobShape::radius() const {
    return mRadius;
}

void BlobShape::setRadius(qreal r) {
    if (qFuzzyCompare(mRadius, r))
        return;
    mRadius = r;
    emit radiusChanged();
    update();
}

qreal BlobShape::topLeftRadius() const {
    return mTopLeftRadius;
}

void BlobShape::setTopLeftRadius(qreal r) {
    if (qFuzzyCompare(mTopLeftRadius, r))
        return;
    mTopLeftRadius = r;
    emit topLeftRadiusChanged();
    update();
}

qreal BlobShape::topRightRadius() const {
    return mTopRightRadius;
}

void BlobShape::setTopRightRadius(qreal r) {
    if (qFuzzyCompare(mTopRightRadius, r))
        return;
    mTopRightRadius = r;
    emit topRightRadiusChanged();
    update();
}

qreal BlobShape::bottomLeftRadius() const {
    return mBottomLeftRadius;
}

void BlobShape::setBottomLeftRadius(qreal r) {
    if (qFuzzyCompare(mBottomLeftRadius, r))
        return;
    mBottomLeftRadius = r;
    emit bottomLeftRadiusChanged();
    update();
}

qreal BlobShape::bottomRightRadius() const {
    return mBottomRightRadius;
}

void BlobShape::setBottomRightRadius(qreal r) {
    if (qFuzzyCompare(mBottomRightRadius, r))
        return;
    mBottomRightRadius = r;
    emit bottomRightRadiusChanged();
    update();
}

void BlobShape::componentComplete() {
    QQuickItem::componentComplete();
    if (mGroup)
        mGroup->addShape(this);
}

void BlobShape::itemChange(ItemChange change, const ItemChangeData& data) {
    QQuickItem::itemChange(change, data);
    if (change == ItemSceneChange || change == ItemVisibleHasChanged || change == ItemParentHasChanged) {
        if (mGroup)
            mGroup->markDirty();
    }
}

void BlobShape::geometryChange(const QRectF& newGeometry, const QRectF& oldGeometry) {
    QQuickItem::geometryChange(newGeometry, oldGeometry);
    mPolishPending = true;
    if (mGroup)
        mGroup->markDirty();
}

void BlobShape::updatePolish() {
    mPolishPending = false;
    if (!mGroup) {
        mCachedRects.clear();
        mCachedMyIndex = -2;
        return;
    }
    const auto pad = static_cast<float>(mGroup->smoothing());
    const float padding =
        std::max(pad, static_cast<float>(mGroup->shadowSize() + std::abs(mGroup->shadowOffset())));
    updatePaddedBounds(padding);

    QVector<BlobShape*> rectShapes;
    collectNearbyRects(padding, rectShapes);

    for (qsizetype i = 0; i < mCachedRects.size(); ++i) {
        quint32 mask = 0;
        for (qsizetype j = 0; j < mCachedRects.size(); ++j) {
            if (j != i)
                mask |= (1u << static_cast<quint32>(j));
        }
        mCachedRects[i].excludeMask = mask;
    }
    applyCornerFill(pad, rectShapes);
}

QRectF BlobShape::localPaddedRect(float pad) const {
    const auto hw = static_cast<float>(width()) * 0.5f;
    const auto hh = static_cast<float>(height()) * 0.5f;
    const auto totalPad = static_cast<double>(pad + deformPadding(1.0f, hw, hh));
    return { -totalPad, -totalPad, width() + 2.0 * totalPad, height() + 2.0 * totalPad };
}

void BlobShape::updatePaddedBounds(float pad) {
    const QPointF scene = mapToScene(QPointF(0, 0));
    mLocalPaddedRect = localPaddedRect(pad);
    mCachedPaddedX = static_cast<float>(scene.x() + mLocalPaddedRect.x());
    mCachedPaddedY = static_cast<float>(scene.y() + mLocalPaddedRect.y());
    mCachedPaddedW = static_cast<float>(mLocalPaddedRect.width());
    mCachedPaddedH = static_cast<float>(mLocalPaddedRect.height());
}

void BlobShape::writeRectData(BlobRectData& r, const QPointF& scenePos) const {
    r.cx = static_cast<float>(scenePos.x() + width() / 2.0);
    r.cy = static_cast<float>(scenePos.y() + height() / 2.0);
    r.hw = static_cast<float>(width() / 2.0);
    r.hh = static_cast<float>(height() / 2.0);
    cornerRadii(r.radius);
    r.offsetX = 0;
    r.offsetY = 0;
    r.invDeform[0] = 1;
    r.invDeform[1] = 0;
    r.invDeform[2] = 0;
    r.invDeform[3] = 1;
    r.minEig = 1.0f;
    r.screenHalfX = r.hw;
    r.screenHalfY = r.hh;
}

void BlobShape::collectNearbyRects(float pad, QVector<BlobShape*>& rectShapes) {
    mCachedRects.clear();
    mCachedMyIndex = -2;
    const QRectF myPadded(static_cast<double>(mCachedPaddedX), static_cast<double>(mCachedPaddedY),
        static_cast<double>(mCachedPaddedW), static_cast<double>(mCachedPaddedH));

    rectShapes.reserve(kMaxRects);
    mCachedRects.reserve(kMaxRects);

    for (BlobShape* other : mGroup->shapes()) {
        if (!other || mCachedRects.size() >= kMaxRects)
            break;
        if (!other->isVisible() || other->width() <= 0 || other->height() <= 0)
            continue;
        const QPointF otherScene = other->mapToScene(QPointF(0, 0));
        const QRectF otherPadded(otherScene.x() - pad, otherScene.y() - pad,
            other->width() + 2.0 * pad, other->height() + 2.0 * pad);
        if (!myPadded.intersects(otherPadded))
            continue;
        if (other == this)
            mCachedMyIndex = static_cast<int>(mCachedRects.size());
        BlobRectData r;
        other->writeRectData(r, otherScene);
        mCachedRects.append(r);
        rectShapes.append(other);
    }
}

void BlobShape::cornerRadii(float out[4]) const {
    const auto maxR = static_cast<float>(std::min(width(), height())) * 0.5f;
    auto pick = [maxR](qreal specific, qreal fallback) {
        const qreal value = specific >= 0 ? specific : fallback;
        return std::min(static_cast<float>(value), maxR);
    };
    out[0] = pick(mTopRightRadius, mRadius);
    out[1] = pick(mBottomRightRadius, mRadius);
    out[2] = pick(mBottomLeftRadius, mRadius);
    out[3] = pick(mTopLeftRadius, mRadius);
}

bool BlobShape::isInvertedRect() const {
    return false;
}

void BlobShape::applyCornerFill(float smoothFactor, const QVector<BlobShape*>& rectShapes, qsizetype shapeIndex) {
    Q_UNUSED(rectShapes);
    constexpr float kMinR = 2.0f;
    const bool cornerFill = mGroup ? mGroup->cornerFill() : true;
    const qsizetype self = shapeIndex >= 0 ? qMin(shapeIndex, mCachedRects.size() - 1) : 0;
    for (qsizetype i = self; i < mCachedRects.size() && i == self; ++i) {
        float cornerX[4];
        float cornerY[4];
        rectCorners(mCachedRects[i], cornerX, cornerY);
        float factors[4] = { 1.0f, 1.0f, 1.0f, 1.0f };
        if (cornerFill) {
            for (qsizetype j = 0; j < mCachedRects.size(); ++j) {
                if (j == i)
                    continue;
                const auto& rj = mCachedRects[j];
                for (int k = 0; k < 4; ++k) {
                    const float sd = cpuSdBox(cornerX[k], cornerY[k], rj.cx, rj.cy, rj.hw, rj.hh);
                    factors[k] = std::min(factors[k], cornerFillFactor(sd, smoothFactor));
                }
            }
        }
        auto& ri = mCachedRects[i];
        for (int k = 0; k < 4; ++k)
            ri.radius[k] = std::max(ri.radius[k] * factors[k], kMinR);
    }
}

QSGNode* BlobShape::updatePaintNode(QSGNode* oldNode, UpdatePaintNodeData*) {
    // Item::update() queues a polish pass; if the item was never dirtied (a shape that
    // only appeared once its window was shown), the cached rect list would be empty.
    // updatePolish() only runs after an explicit update()/geometry change; a shape that
    // appeared with its window may be painted first, so refresh the cached rect list here.
    updatePolish();
    if (!mGroup) {
        delete oldNode;
        return nullptr;
    }
    // Software rasterizer: no shader pipeline, so paint the shape itself. Hit testing and
    // layout are unchanged; only the merged fillet is unavailable (VIS-188 fallback).
    if (!hics::blob_shader_available(window())) {
        // VIS-188: without a shader pipeline the membrane degrades to plain filled
        // rectangles with the same colour. QSGSimpleRectNode is the built-in node the
        // software adaptation paints reliably (custom geometry nodes need a shader).
        auto* rect = static_cast<QSGSimpleRectNode*>(oldNode);
        if (!rect) {
            delete oldNode;
            rect = new QSGSimpleRectNode;
        }
        rect->setRect(0, 0, static_cast<float>(width()), static_cast<float>(height()));
        rect->setColor(mGroup->color());
        mUsingFallback = true;
        return rect;
    }
    // A previous frame may have used the fallback node; rebuild the shader node.
    if (mUsingFallback) {
        delete oldNode;
        oldNode = nullptr;
        mUsingFallback = false;
    }
    auto* node = static_cast<QSGGeometryNode*>(oldNode);
    if (!node) {
        node = new QSGGeometryNode;
        auto* geometry = new QSGGeometry(QSGGeometry::defaultAttributes_TexturedPoint2D(), 4);
        geometry->setDrawingMode(QSGGeometry::DrawTriangleStrip);
        node->setGeometry(geometry);
        node->setFlag(QSGNode::OwnsGeometry);
        auto* material = new BlobMaterial;
        material->setFlag(QSGMaterial::Blending);
        node->setMaterial(material);
        node->setFlag(QSGNode::OwnsMaterial);
    }
    auto* geometry = node->geometry();
    auto* v = geometry->vertexDataAsTexturedPoint2D();
    const auto x0 = static_cast<float>(mLocalPaddedRect.x());
    const auto y0 = static_cast<float>(mLocalPaddedRect.y());
    const float x1 = x0 + static_cast<float>(mLocalPaddedRect.width());
    const float y1 = y0 + static_cast<float>(mLocalPaddedRect.height());
    v[0].set(x0, y0, 0.0f, 0.0f);
    v[1].set(x1, y0, 1.0f, 0.0f);
    v[2].set(x0, y1, 0.0f, 1.0f);
    v[3].set(x1, y1, 1.0f, 1.0f);
    node->markDirty(QSGNode::DirtyGeometry);

    auto* material = static_cast<BlobMaterial*>(node->material());
    material->mPaddedX = mCachedPaddedX;
    material->mPaddedY = mCachedPaddedY;
    material->mPaddedW = mCachedPaddedW;
    material->mPaddedH = mCachedPaddedH;
    material->mSmoothFactor = static_cast<float>(mGroup->smoothing());
    material->mMyIndex = mCachedMyIndex;
    material->mColor = mGroup->color();
    material->mShadowColor = mGroup->shadowColor();
    material->mShadowSize = static_cast<float>(mGroup->shadowSize());
    material->mShadowOffset = static_cast<float>(mGroup->shadowOffset());
    const int count = std::min<int>(static_cast<int>(mCachedRects.size()), kMaxRects);
    material->mRectCount = count;
    for (int i = 0; i < count; ++i)
        material->mRects[i] = mCachedRects[i];
    node->markDirty(QSGNode::DirtyMaterial);
    return node;
}

} // namespace dpfm::blobs