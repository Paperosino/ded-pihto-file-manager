#include "palette_display.h"
#include <QJsonDocument>
#include <QJsonObject>
#include <cstdio>

int main() {
    QJsonObject results;
    const auto dark = builtinDisplay(false), light = builtinDisplay(true);
    if (dark == light || displayPalette({}, 0, true, false) != light ||
        displayPalette({}, 0, false, false) != dark ||
        displayPalette(dark, 1, false, false) != light ||
        displayPalette(light, 2, true, false) != dark) return 1;
    for (const bool day : {false,true}) {
        auto base = day ? light : dark;
        const QString name = day ? "light" : "dark";
        if (!readable(base)) return 2;
        base["shadow"] = "#123456";
        const auto applied = displayPalette(base, 0, !day, false);
        if (applied != base) return 3;
        const auto high = displayPalette(base, 0, !day, true);
        if (high == base || high.value("shadow") != "#123456" ||
            high.value("outline") != high.value("onSurface")) return 4;
        results[name] = QJsonObject::fromVariantMap(applied);
        results[name+"-high"] = QJsonObject::fromVariantMap(high);
        auto muted = base;
        muted["term8"] = muted["term0"];
        muted["onPrimaryFixedVariant"] = muted["primaryFixedDim"];
        muted["outlineVariant"] = muted["surface"];
        const auto corrected = displayPalette(muted, 0, !day, false);
        if (!readable(corrected) || corrected["shadow"] != "#123456" ||
            corrected["primary"] != muted["primary"] || corrected["surface"] != muted["surface"])
            return 6;
        base["onSurface"] = base["surface"];
        if (readable(base)) return 5;
        results[name+"-repaired"] = QJsonObject::fromVariantMap(displayPalette(base,0,!day,false));
    }
    std::puts(QJsonDocument(results).toJson(QJsonDocument::Compact).constData());
}
