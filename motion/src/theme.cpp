#include "theme.h"
#include <QFile>
#include <QJsonDocument>
#include <algorithm>
#include <cmath>
#include <limits>
#include <QDebug>

static const QVariantMap &defaults() {
    static const QVariantMap values = [] {
        QFile file(QStringLiteral(":/hics/motion/tokens-v1.json"));
        if (!file.open(QIODevice::ReadOnly))
            qFatal("Missing built-in motion tokens");
        return QJsonDocument::fromJson(file.readAll()).toVariant().toMap().value("omega").toMap();
    }();
    return values;
}

void MotionTheme::setBase(MotionTheme *parentTheme) {
    if (parentTheme == base_)
        return;
    for (auto *ancestor = parentTheme; ancestor; ancestor = ancestor->base())
        if (ancestor == this)
            return;
    disconnect(updated_);
    disconnect(removed_);
    base_ = parentTheme;
    if (base_) {
        updated_ = connect(base_, &MotionTheme::changed, this, &MotionTheme::changed);
        removed_ = connect(base_, &QObject::destroyed, this, &MotionTheme::changed);
    }
    emit changed();
}

void MotionTheme::setFrequencies(QVariantMap values) {
    for (auto it = values.begin(); it != values.end(); ++it) {
        const double value = it.value().toDouble();
        if (!defaults().contains(it.key()) || !std::isfinite(value) || value <= 0 || value > std::numeric_limits<float>::max()) {
            qWarning() << "Invalid motion frequency" << it.key();
            return;
        }
        it.value() = value;
    }
    if (values != frequencies_) {
        frequencies_ = values;
        emit changed();
    }
}

void MotionTheme::setAppearance(const QVariantMap &values) {
    if (values != appearance_) {
        appearance_ = values;
        emit changed();
    }
}

QVariantMap MotionTheme::omega() const {
    auto values = base_ ? base_->omega() : defaults();
    values.insert(frequencies_);
    return values;
}

QVariantMap MotionTheme::style() const {
    auto values = base_ ? base_->style() : QVariantMap{};
    values.insert(appearance_);
    return values;
}

void MotionTheme::setRestriction(MotionPolicy::Mode mode) {
    if (mode >= MotionPolicy::Full && mode <= MotionPolicy::Off && mode != restriction_) {
        restriction_ = mode;
        emit changed();
    }
}

MotionPolicy::Mode MotionTheme::effectiveRestriction() const {
    return base_ ? std::max(restriction_, base_->effectiveRestriction()) : restriction_;
}
