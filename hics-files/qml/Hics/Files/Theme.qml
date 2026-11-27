pragma Singleton
import QtQuick
QtObject {
    id: themeRoot
    readonly property FontLoader bodyFont: FontLoader { source: "qrc:/hics/files/fonts/GoogleSansFlex.ttf" }
    readonly property FontLoader symbolFont: FontLoader { source: "qrc:/hics/files/fonts/MaterialSymbolsRounded.ttf" }
    readonly property string fontFamily: bodyFont.name
    readonly property string symbolFamily: symbolFont.name
    readonly property bool reducedMotion: hicsReducedMotion
    readonly property int effectsDuration: reducedMotion ? 0 : 200
    readonly property int fastEffectsDuration: reducedMotion ? 0 : 150
    readonly property list<real> fastEffectsCurve: [0.31, 0.94, 0.34, 1, 1, 1]
    readonly property list<real> effectsCurve: [0.34, 0.8, 0.34, 1, 1, 1]
    readonly property list<int> iconSizes: [16, 24, 32, 48, 64]
    readonly property list<int> rowHeights: [22, 26, 32, 40, 48]
    readonly property int defaultZoom: 2
    readonly property int radiusLarge: 16
    readonly property int radiusMedium: 12
    readonly property int radiusSmall: 8

    function role(name, fallback) { return hicsPalette.colours[name] || fallback }
    property alias primary_paletteKeyColor: themeRoot.mPrimary_paletteKeyColor
    readonly property color mPrimary_paletteKeyColor: role("primary_paletteKeyColor", "#a8627b")
    property alias secondary_paletteKeyColor: themeRoot.mSecondary_paletteKeyColor
    readonly property color mSecondary_paletteKeyColor: role("secondary_paletteKeyColor", "#8e6f78")
    property alias tertiary_paletteKeyColor: themeRoot.mTertiary_paletteKeyColor
    readonly property color mTertiary_paletteKeyColor: role("tertiary_paletteKeyColor", "#986e4c")
    property alias neutral_paletteKeyColor: themeRoot.mNeutral_paletteKeyColor
    readonly property color mNeutral_paletteKeyColor: role("neutral_paletteKeyColor", "#807477")
    property alias neutral_variant_paletteKeyColor: themeRoot.mNeutral_variant_paletteKeyColor
    readonly property color mNeutral_variant_paletteKeyColor: role("neutral_variant_paletteKeyColor", "#837377")
    property alias background: themeRoot.mBackground
    readonly property color mBackground: role("background", "#191114")
    property alias onBackground: themeRoot.mOnBackground
    readonly property color mOnBackground: role("onBackground", "#efdfe2")
    property alias surface: themeRoot.mSurface
    readonly property color mSurface: role("surface", "#191114")
    property alias surfaceDim: themeRoot.mSurfaceDim
    readonly property color mSurfaceDim: role("surfaceDim", "#191114")
    property alias surfaceBright: themeRoot.mSurfaceBright
    readonly property color mSurfaceBright: role("surfaceBright", "#403739")
    property alias surfaceContainerLowest: themeRoot.mSurfaceContainerLowest
    readonly property color mSurfaceContainerLowest: role("surfaceContainerLowest", "#130c0e")
    property alias surfaceContainerLow: themeRoot.mSurfaceContainerLow
    readonly property color mSurfaceContainerLow: role("surfaceContainerLow", "#22191c")
    property alias surfaceContainer: themeRoot.mSurfaceContainer
    readonly property color mSurfaceContainer: role("surfaceContainer", "#261d20")
    property alias surfaceContainerHigh: themeRoot.mSurfaceContainerHigh
    readonly property color mSurfaceContainerHigh: role("surfaceContainerHigh", "#31282a")
    property alias surfaceContainerHighest: themeRoot.mSurfaceContainerHighest
    readonly property color mSurfaceContainerHighest: role("surfaceContainerHighest", "#3c3235")
    property alias onSurface: themeRoot.mOnSurface
    readonly property color mOnSurface: role("onSurface", "#efdfe2")
    property alias surfaceVariant: themeRoot.mSurfaceVariant
    readonly property color mSurfaceVariant: role("surfaceVariant", "#514347")
    property alias onSurfaceVariant: themeRoot.mOnSurfaceVariant
    readonly property color mOnSurfaceVariant: role("onSurfaceVariant", "#d5c2c6")
    property alias inverseSurface: themeRoot.mInverseSurface
    readonly property color mInverseSurface: role("inverseSurface", "#efdfe2")
    property alias inverseOnSurface: themeRoot.mInverseOnSurface
    readonly property color mInverseOnSurface: role("inverseOnSurface", "#372e30")
    property alias outline: themeRoot.mOutline
    readonly property color mOutline: role("outline", "#9e8c91")
    property alias outlineVariant: themeRoot.mOutlineVariant
    readonly property color mOutlineVariant: role("outlineVariant", "#514347")
    property alias shadow: themeRoot.mShadow
    readonly property color mShadow: role("shadow", "#000000")
    property alias scrim: themeRoot.mScrim
    readonly property color mScrim: role("scrim", "#000000")
    property alias surfaceTint: themeRoot.mSurfaceTint
    readonly property color mSurfaceTint: role("surfaceTint", "#ffb0ca")
    property alias primary: themeRoot.mPrimary
    readonly property color mPrimary: role("primary", "#ffb0ca")
    property alias onPrimary: themeRoot.mOnPrimary
    readonly property color mOnPrimary: role("onPrimary", "#541d34")
    property alias primaryContainer: themeRoot.mPrimaryContainer
    readonly property color mPrimaryContainer: role("primaryContainer", "#6f334a")
    property alias onPrimaryContainer: themeRoot.mOnPrimaryContainer
    readonly property color mOnPrimaryContainer: role("onPrimaryContainer", "#ffd9e3")
    property alias inversePrimary: themeRoot.mInversePrimary
    readonly property color mInversePrimary: role("inversePrimary", "#8b4a62")
    property alias secondary: themeRoot.mSecondary
    readonly property color mSecondary: role("secondary", "#e2bdc7")
    property alias onSecondary: themeRoot.mOnSecondary
    readonly property color mOnSecondary: role("onSecondary", "#422932")
    property alias secondaryContainer: themeRoot.mSecondaryContainer
    readonly property color mSecondaryContainer: role("secondaryContainer", "#5a3f48")
    property alias onSecondaryContainer: themeRoot.mOnSecondaryContainer
    readonly property color mOnSecondaryContainer: role("onSecondaryContainer", "#ffd9e3")
    property alias tertiary: themeRoot.mTertiary
    readonly property color mTertiary: role("tertiary", "#f0bc95")
    property alias onTertiary: themeRoot.mOnTertiary
    readonly property color mOnTertiary: role("onTertiary", "#48290c")
    property alias tertiaryContainer: themeRoot.mTertiaryContainer
    readonly property color mTertiaryContainer: role("tertiaryContainer", "#b58763")
    property alias onTertiaryContainer: themeRoot.mOnTertiaryContainer
    readonly property color mOnTertiaryContainer: role("onTertiaryContainer", "#000000")
    property alias error: themeRoot.mError
    readonly property color mError: role("error", "#ffb4ab")
    property alias onError: themeRoot.mOnError
    readonly property color mOnError: role("onError", "#690005")
    property alias errorContainer: themeRoot.mErrorContainer
    readonly property color mErrorContainer: role("errorContainer", "#93000a")
    property alias onErrorContainer: themeRoot.mOnErrorContainer
    readonly property color mOnErrorContainer: role("onErrorContainer", "#ffdad6")
    property alias success: themeRoot.mSuccess
    readonly property color mSuccess: role("success", "#B5CCBA")
    property alias onSuccess: themeRoot.mOnSuccess
    readonly property color mOnSuccess: role("onSuccess", "#213528")
    property alias successContainer: themeRoot.mSuccessContainer
    readonly property color mSuccessContainer: role("successContainer", "#374B3E")
    property alias onSuccessContainer: themeRoot.mOnSuccessContainer
    readonly property color mOnSuccessContainer: role("onSuccessContainer", "#D1E9D6")
    property alias primaryFixed: themeRoot.mPrimaryFixed
    readonly property color mPrimaryFixed: role("primaryFixed", "#ffd9e3")
    property alias primaryFixedDim: themeRoot.mPrimaryFixedDim
    readonly property color mPrimaryFixedDim: role("primaryFixedDim", "#ffb0ca")
    property alias onPrimaryFixed: themeRoot.mOnPrimaryFixed
    readonly property color mOnPrimaryFixed: role("onPrimaryFixed", "#39071f")
    property alias onPrimaryFixedVariant: themeRoot.mOnPrimaryFixedVariant
    readonly property color mOnPrimaryFixedVariant: role("onPrimaryFixedVariant", "#6f334a")
    property alias secondaryFixed: themeRoot.mSecondaryFixed
    readonly property color mSecondaryFixed: role("secondaryFixed", "#ffd9e3")
    property alias secondaryFixedDim: themeRoot.mSecondaryFixedDim
    readonly property color mSecondaryFixedDim: role("secondaryFixedDim", "#e2bdc7")
    property alias onSecondaryFixed: themeRoot.mOnSecondaryFixed
    readonly property color mOnSecondaryFixed: role("onSecondaryFixed", "#2b151d")
    property alias onSecondaryFixedVariant: themeRoot.mOnSecondaryFixedVariant
    readonly property color mOnSecondaryFixedVariant: role("onSecondaryFixedVariant", "#5a3f48")
    property alias tertiaryFixed: themeRoot.mTertiaryFixed
    readonly property color mTertiaryFixed: role("tertiaryFixed", "#ffdcc3")
    property alias tertiaryFixedDim: themeRoot.mTertiaryFixedDim
    readonly property color mTertiaryFixedDim: role("tertiaryFixedDim", "#f0bc95")
    property alias onTertiaryFixed: themeRoot.mOnTertiaryFixed
    readonly property color mOnTertiaryFixed: role("onTertiaryFixed", "#2f1500")
    property alias onTertiaryFixedVariant: themeRoot.mOnTertiaryFixedVariant
    readonly property color mOnTertiaryFixedVariant: role("onTertiaryFixedVariant", "#623f21")
    property alias term0: themeRoot.mTerm0
    readonly property color mTerm0: role("term0", "#353434")
    property alias term1: themeRoot.mTerm1
    readonly property color mTerm1: role("term1", "#ff4c8a")
    property alias term2: themeRoot.mTerm2
    readonly property color mTerm2: role("term2", "#ffbbb7")
    property alias term3: themeRoot.mTerm3
    readonly property color mTerm3: role("term3", "#ffdedf")
    property alias term4: themeRoot.mTerm4
    readonly property color mTerm4: role("term4", "#b3a2d5")
    property alias term5: themeRoot.mTerm5
    readonly property color mTerm5: role("term5", "#e98fb0")
    property alias term6: themeRoot.mTerm6
    readonly property color mTerm6: role("term6", "#ffba93")
    property alias term7: themeRoot.mTerm7
    readonly property color mTerm7: role("term7", "#eed1d2")
    property alias term8: themeRoot.mTerm8
    readonly property color mTerm8: role("term8", "#b39e9e")
    property alias term9: themeRoot.mTerm9
    readonly property color mTerm9: role("term9", "#ff80a3")
    property alias term10: themeRoot.mTerm10
    readonly property color mTerm10: role("term10", "#ffd3d0")
    property alias term11: themeRoot.mTerm11
    readonly property color mTerm11: role("term11", "#fff1f0")
    property alias term12: themeRoot.mTerm12
    readonly property color mTerm12: role("term12", "#dcbc93")
    property alias term13: themeRoot.mTerm13
    readonly property color mTerm13: role("term13", "#f9a8c2")
    property alias term14: themeRoot.mTerm14
    readonly property color mTerm14: role("term14", "#ffd1c0")
    property alias term15: themeRoot.mTerm15
    readonly property color mTerm15: role("term15", "#ffffff")
    readonly property int small: 8
    readonly property int medium: 12
}
