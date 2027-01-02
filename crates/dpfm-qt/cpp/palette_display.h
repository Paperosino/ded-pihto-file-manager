// Display-only derivatives. Never mutate the saved HICS snapshot.
#pragma once
#include "palette_roles.h"
#include <QColor>
#include <cmath>

namespace {
QVariantMap builtinDisplay(bool light) {
    auto roles = hicsFallbackColours();
    if (light) {
        roles["primary_paletteKeyColor"] = "#6750a4";
        roles["secondary_paletteKeyColor"] = "#625b71";
        roles["tertiary_paletteKeyColor"] = "#7d5260";
        roles["neutral_paletteKeyColor"] = "#79747e";
        roles["neutral_variant_paletteKeyColor"] = "#49454f";
        roles["background"] = "#fef7ff";
        roles["onBackground"] = "#1d1b20";
        roles["surface"] = "#fef7ff";
        roles["surfaceDim"] = "#ded8e1";
        roles["surfaceBright"] = "#fef7ff";
        roles["surfaceContainerLowest"] = "#ffffff";
        roles["surfaceContainerLow"] = "#f7f2fa";
        roles["surfaceContainer"] = "#f3edf7";
        roles["surfaceContainerHigh"] = "#ece6f0";
        roles["surfaceContainerHighest"] = "#e6e0e9";
        roles["onSurface"] = "#1d1b20";
        roles["surfaceVariant"] = "#e7e0ec";
        roles["onSurfaceVariant"] = "#49454f";
        roles["inverseSurface"] = "#322f35";
        roles["inverseOnSurface"] = "#f5eff7";
        roles["outline"] = "#79747e";
        roles["outlineVariant"] = "#7a747e";
        roles["surfaceTint"] = "#6750a4";
        roles["primary"] = "#6750a4";
        roles["onPrimary"] = "#ffffff";
        roles["primaryContainer"] = "#eadcff";
        roles["onPrimaryContainer"] = "#21005d";
        roles["inversePrimary"] = "#d0bcff";
        roles["secondary"] = "#625b71";
        roles["onSecondary"] = "#ffffff";
        roles["secondaryContainer"] = "#e8def8";
        roles["onSecondaryContainer"] = "#1d192b";
        roles["tertiary"] = "#7d5260";
        roles["onTertiary"] = "#ffffff";
        roles["tertiaryContainer"] = "#ffd8e4";
        roles["onTertiaryContainer"] = "#31111d";
        roles["error"] = "#b3261e";
        roles["onError"] = "#ffffff";
        roles["errorContainer"] = "#f9dedc";
        roles["onErrorContainer"] = "#410e0b";
        roles["success"] = "#2e6b46";
        roles["onSuccess"] = "#ffffff";
        roles["successContainer"] = "#c8efd4";
        roles["onSuccessContainer"] = "#0b2f1b";
        roles["primaryFixed"] = "#eadcff";
        roles["primaryFixedDim"] = "#d0bcff";
        roles["onPrimaryFixed"] = "#21005d";
        roles["onPrimaryFixedVariant"] = "#4f378b";
        roles["secondaryFixed"] = "#e8def8";
        roles["secondaryFixedDim"] = "#ccc2dc";
        roles["onSecondaryFixed"] = "#1d192b";
        roles["onSecondaryFixedVariant"] = "#4a4458";
        roles["tertiaryFixed"] = "#ffd8e4";
        roles["tertiaryFixedDim"] = "#efb8c8";
        roles["onTertiaryFixed"] = "#31111d";
        roles["onTertiaryFixedVariant"] = "#633b48";
    } else {
        roles["onSurface"] = "#f8f4f5";
        roles["onSurfaceVariant"] = "#f8f4f5";
        roles["outlineVariant"] = "#8f7e82";
    }
    return roles;
}

double luminance(const QColor& color) {
    auto linear = [](double x) { return x <= 0.04045 ? x/12.92 : std::pow((x+0.055)/1.055,2.4); };
    return .2126*linear(color.redF()) + .7152*linear(color.greenF()) + .0722*linear(color.blueF());
}

bool readable(const QVariantMap& roles, QStringList* failures = nullptr) {
    struct Pair { const char* ink; const char* layer; double minimum; };
    static constexpr Pair pairs[] = {
        {"onSurface", "surface", 4.5},
        {"onSurface", "background", 4.5},
        {"onSurface", "surfaceDim", 4.5},
        {"onSurface", "surfaceBright", 4.5},
        {"onSurface", "surfaceContainerLowest", 4.5},
        {"onSurface", "surfaceContainerLow", 4.5},
        {"onSurface", "surfaceContainer", 4.5},
        {"onSurface", "surfaceContainerHigh", 4.5},
        {"onSurface", "surfaceContainerHighest", 4.5},
        {"onBackground", "background", 4.5},
        {"onSurfaceVariant", "surface", 4.5},
        {"onSurfaceVariant", "background", 4.5},
        {"onSurfaceVariant", "surfaceContainerLow", 4.5},
        {"onSurfaceVariant", "surfaceContainer", 4.5},
        {"onSurfaceVariant", "surfaceContainerHigh", 4.5},
        {"onSurfaceVariant", "surfaceContainerHighest", 4.5},
        {"onSurfaceVariant", "surfaceVariant", 4.5},
        {"onPrimary", "primary", 4.5},
        {"onSecondary", "secondary", 4.5},
        {"onTertiary", "tertiary", 4.5},
        {"onError", "error", 4.5},
        {"onSuccess", "success", 4.5},
        {"onPrimaryContainer", "primaryContainer", 4.5},
        {"onSecondaryContainer", "secondaryContainer", 4.5},
        {"onTertiaryContainer", "tertiaryContainer", 4.5},
        {"onErrorContainer", "errorContainer", 4.5},
        {"onSuccessContainer", "successContainer", 4.5},
        {"onPrimaryFixed", "primaryFixed", 4.5},
        {"onPrimaryFixed", "primaryFixedDim", 4.5},
        {"onPrimaryFixedVariant", "primaryFixed", 4.5},
        {"onPrimaryFixedVariant", "primaryFixedDim", 4.5},
        {"onSecondaryFixed", "secondaryFixed", 4.5},
        {"onSecondaryFixed", "secondaryFixedDim", 4.5},
        {"onSecondaryFixedVariant", "secondaryFixed", 4.5},
        {"onSecondaryFixedVariant", "secondaryFixedDim", 4.5},
        {"onTertiaryFixed", "tertiaryFixed", 4.5},
        {"onTertiaryFixed", "tertiaryFixedDim", 4.5},
        {"onTertiaryFixedVariant", "tertiaryFixed", 4.5},
        {"onTertiaryFixedVariant", "tertiaryFixedDim", 4.5},
        {"inverseOnSurface", "inverseSurface", 4.5},
        {"inversePrimary", "inverseSurface", 4.5},
        {"onSurface", "primaryContainer", 4.5},
        {"onSurface", "secondaryContainer", 4.5},
        {"primary", "surface", 3.0},
        {"primary", "surfaceContainer", 3.0},
        {"primary", "surfaceContainerHigh", 3.0},
        {"primary", "surfaceContainerHighest", 3.0},
        {"primary", "primaryContainer", 3.0},
        {"primary", "errorContainer", 3.0},
        {"secondary", "surface", 3.0},
        {"tertiary", "surface", 3.0},
        {"error", "surface", 3.0},
        {"success", "surface", 3.0},
        {"outline", "surface", 3.0},
        {"outline", "surfaceContainer", 3.0},
        {"outline", "surfaceContainerHigh", 3.0},
        {"outlineVariant", "surface", 3.0},
        {"outlineVariant", "surfaceContainer", 3.0},
        {"outlineVariant", "surfaceContainerHigh", 3.0},
        {"outlineVariant", "surfaceContainerHighest", 3.0},
        {"term1", "term0", 3.0},
        {"term2", "term0", 3.0},
        {"term3", "term0", 3.0},
        {"term4", "term0", 3.0},
        {"term5", "term0", 3.0},
        {"term6", "term0", 3.0},
        {"term7", "term0", 3.0},
        {"term8", "term0", 3.0},
        {"term9", "term0", 3.0},
        {"term10", "term0", 3.0},
        {"term11", "term0", 3.0},
        {"term12", "term0", 3.0},
        {"term13", "term0", 3.0},
        {"term14", "term0", 3.0},
        {"term15", "term0", 3.0},
    };
    QHash<QString,double> values;
    for (auto it=roles.cbegin(); it!=roles.cend(); ++it)
        values.insert(it.key(), luminance(QColor(it.value().toString())) + .05);
    for (const auto& pair : pairs) {
        const double a = values.value(pair.ink), b = values.value(pair.layer);
        if (!a || !b || std::max(a,b) < pair.minimum * std::min(a,b)) {
            if (!failures) return false;
            if (!failures->contains(pair.ink)) failures->append(pair.ink);
        }
    }
    return !failures || failures->isEmpty();
}

// Try the theme's own foreground first. Validate every pairing again because
// one foreground can be used on multiple surfaces.
void repairForegrounds(QVariantMap& roles) {
    QStringList failures;
    if (readable(roles, &failures)) return;
    for (const auto& ink : failures) {
        const auto original = roles.value(ink);
        const auto peer = ink.startsWith("term") ? QStringLiteral("term15")
                        : ink.endsWith("FixedVariant") ? ink.chopped(7)
                        : QStringLiteral("onSurface");
        for (const auto& candidate : {roles.value(peer), QVariant("#000000"), QVariant("#ffffff")}) {
            roles[ink] = candidate;
            QStringList remaining;
            readable(roles, &remaining);
            if (!remaining.contains(ink)) break;
            roles[ink] = original;
        }
    }
}

QVariantMap displayPalette(QVariantMap roles, int mode, bool systemLight, bool high) {
    const bool saved = mode == 0 && !roles.isEmpty();
    const bool light = saved ? luminance(QColor(roles.value("surface").toString())) > .35
                             : mode == 1 || (mode == 0 && systemLight);
    if (!saved) roles = builtinDisplay(light);
    if (saved && !high) repairForegrounds(roles);
    const auto normal = roles;
    if (high || !readable(roles)) {
        const auto ink = high ? QVariant(light ? "#000000" : "#ffffff") : roles.value("onSurface");
        roles["outline"] = roles["outlineVariant"] = ink;
        if (high) roles["onSurface"] = roles["onSurfaceVariant"] = ink;
        if (saved) repairForegrounds(roles);
        if (!readable(roles)) {
            if (saved) return displayPalette({}, light ? 1 : 2, light, high);
            return normal;
        }
    }
    return roles;
}
} // namespace
