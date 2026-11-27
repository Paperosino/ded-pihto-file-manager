#include "blobgroup.h"

#include "blobshape.h"

#include <algorithm>

namespace dpfm::blobs {

BlobGroup::BlobGroup(QObject* parent)
    : QObject(parent) {}

BlobGroup::~BlobGroup() {
    for (auto* shape : std::as_const(mShapes)) {
        if (shape)
            shape->setGroup(nullptr);
    }
}

qreal BlobGroup::smoothing() const {
    return mSmoothing;
}

void BlobGroup::setSmoothing(qreal s) {
    if (qFuzzyCompare(mSmoothing, s))
        return;
    mSmoothing = s;
    emit smoothingChanged();
    markDirty();
}

QColor BlobGroup::color() const {
    return mColor;
}

void BlobGroup::setColor(const QColor& c) {
    if (mColor == c)
        return;
    mColor = c;
    emit colorChanged();
    markDirty();
}

bool BlobGroup::cornerFill() const {
    return mCornerFill;
}

void BlobGroup::setCornerFill(bool e) {
    if (mCornerFill == e)
        return;
    mCornerFill = e;
    emit cornerFillChanged();
    markDirty();
}

QColor BlobGroup::shadowColor() const {
    return mShadowColor;
}

void BlobGroup::setShadowColor(const QColor& color) {
    if (mShadowColor == color)
        return;
    mShadowColor = color;
    emit shadowChanged();
    markDirty();
}

qreal BlobGroup::shadowSize() const {
    return mShadowSize;
}

void BlobGroup::setShadowSize(qreal size) {
    if (qFuzzyCompare(mShadowSize, size))
        return;
    mShadowSize = size;
    emit shadowChanged();
    markDirty();
}

qreal BlobGroup::shadowOffset() const {
    return mShadowOffset;
}

void BlobGroup::setShadowOffset(qreal offset) {
    if (qFuzzyCompare(mShadowOffset, offset))
        return;
    mShadowOffset = offset;
    emit shadowChanged();
    markDirty();
}

int BlobGroup::activeShapeCount() const {
    int active = 0;
    for (auto* shape : mShapes) {
        if (shape && shape->isVisible() && shape->width() > 0 && shape->height() > 0)
            ++active;
    }
    return std::min(active, kMaxRects);
}

void BlobGroup::addShape(BlobShape* shape) {
    if (!shape || mShapes.contains(shape))
        return;
    mShapes.append(shape);
    emit shapesChanged();
    markDirty();
}

void BlobGroup::removeShape(BlobShape* shape) {
    if (!mShapes.removeOne(shape))
        return;
    emit shapesChanged();
    markDirty();
}

const QList<BlobShape*>& BlobGroup::shapes() const {
    return mShapes;
}

void BlobGroup::markDirty() {
    for (auto* shape : std::as_const(mShapes)) {
        if (shape)
            shape->update();
    }
}

} // namespace dpfm::blobs