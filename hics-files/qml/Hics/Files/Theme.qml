pragma Singleton
import QtQuick
import "TokenValues.js" as Tokens
import Hics.Files 1.0

QtObject {
    id: themeRoot
    readonly property FontLoader bodyFont: FontLoader {
        source: "qrc:/hics/files/fonts/GoogleSansFlex.ttf"
    }
    readonly property FontLoader symbolFont: FontLoader {
        source: "qrc:/hics/files/fonts/MaterialSymbolsRounded.ttf"
    }
    readonly property bool forceQtAppearance: typeof hicsPreferences !== "undefined" && hicsPreferences
                                         && hicsPreferences.qtAppearance === true
    readonly property bool qtAppearance: forceQtAppearance || (themeMode === 0
                                         && hicsPalette.shellSession === false)
    readonly property SystemPalette systemColors: SystemPalette { colorGroup: SystemPalette.Active }
    readonly property string fontFamily: qtAppearance ? Qt.application.font.family : bodyFont.name
    readonly property string symbolFamily: symbolFont.name
    // REQ-A11Y-034/038: the environment override is kept for controlled probes, and the
    // saved preference is a live binding so switching it takes effect without a restart.
    readonly property bool reducedMotion: hicsReducedMotion || (typeof hicsPreferences
                                                                !== "undefined" && hicsPreferences
                                                                ? hicsPreferences.reduceMotion
                                                                  === true : false)
    // REQ-A11Y-037: high contrast keeps a visible focus ring and stronger boundaries.
    readonly property bool highContrast: (typeof hicsHighContrast !== "undefined"
                                          && hicsHighContrast === true) || (typeof hicsPreferences
                                                                            !== "undefined"
                                                                            && hicsPreferences
                                                                            ? hicsPreferences.highContrast
                                                                              === true : false)
    // REQ-A11Y-033/038: 100..200 % interface scale in 25 % steps, applied live.
    readonly property int uiScalePercent: typeof hicsPreferences !== "undefined" && hicsPreferences
                                          ? Tokens.scalePercent(hicsPreferences.uiScale) : 100
    readonly property real uiScale: uiScalePercent / 100
    // --- Motion tokens (HICS Config/tokens.hpp + HICS_DESIGN §8–9) ---------------
    // Durations in milliseconds. Curves are two three-segment cubic sequences of six
    // numbers each ("c1x,c1y,c2x,c2y,endX,endY"), exactly as the shell builds them.
    readonly property int smallDuration: reducedMotion ? 0 : 200
    readonly property int normalDuration: reducedMotion ? 0 : 400
    readonly property int largeDuration: reducedMotion ? 0 : 600
    readonly property int extraLargeDuration: reducedMotion ? 0 : 1000
    readonly property int effectsDuration: reducedMotion ? 0 : 200
    readonly property int fastEffectsDuration: reducedMotion ? 0 : 150
    readonly property int slowEffectsDuration: reducedMotion ? 0 : 300
    readonly property int fastSpatialDuration: reducedMotion ? 0 : 350
    readonly property int defaultSpatialDuration: reducedMotion ? 0 : 500
    readonly property int slowSpatialDuration: reducedMotion ? 0 : 650
    readonly property list<real> standardCurve: [0.2, 0, 0, 1, 1, 1]
    readonly property list<real> standardAccelCurve: [0.3, 0, 1, 1, 1, 1]
    readonly property list<real> standardDecelCurve: [0, 0, 0, 1, 1, 1]
    readonly property list<real> emphasizedCurve: [0.05, 0, 0.133, 0.06, 0.167, 0.4, 0.208, 0.82,
        0.25, 1, 1, 1]
    readonly property list<real> fastEffectsCurve: [0.31, 0.94, 0.34, 1, 1, 1]
    readonly property list<real> effectsCurve: [0.34, 0.8, 0.34, 1, 1, 1]
    readonly property list<real> slowEffectsCurve: [0.34, 0.88, 0.34, 1, 1, 1]
    readonly property list<real> fastSpatialCurve: [0.42, 1.67, 0.21, 0.9, 1, 1]
    readonly property list<real> defaultSpatialCurve: [0.38, 1.21, 0.22, 1, 1, 1]
    readonly property list<real> slowSpatialCurve: [0.39, 1.29, 0.35, 0.98, 1, 1]

    // --- Spacing / padding / rounding scales (HICS tokens.hpp) --------------------
    // Hairlines follow the physical grid. Keep decorative and input geometry separate.
    readonly property int hairlineInset: 1
    readonly property int rowGap: 2
    readonly property int rowIconInset: 6
    readonly property int dialogInset: scaled(compactRows ? 12 : density === 2 ? 24 : 20)
    readonly property int radiusProgress: 2
    readonly property int radiusAnchor: 20
    readonly property int radiusMembrane: 24
    readonly property int fontBodyMedium: scaled(14)
    readonly property int fontBodyLarge: scaled(16)
    readonly property int fontDialogTitle: scaled(22)
    readonly property int iconMedium: scaled(20)
    readonly property int iconStandard: scaled(24)
    readonly property int iconLarge: scaled(32)
    readonly property int iconHero: scaled(64)
    // User decision time is independent of motion preferences.
    readonly property int undoWindowMs: 10000
    readonly property int spaceXS: scaled(4)
    readonly property int spaceS: scaled(8)
    readonly property int spaceM: scaled(12)
    readonly property int spaceL: scaled(16)
    readonly property int spaceXL: scaled(20)
    readonly property int space2XL: scaled(28)
    readonly property int space3XL: scaled(32)
    readonly property int space4XL: scaled(48)
    readonly property int padXS: spaceXS
    readonly property int padS: spaceS
    readonly property int padM: spaceM
    readonly property int padL: spaceL
    readonly property int padXL: spaceXL
    readonly property int pad2XL: space2XL
    readonly property int radiusXS: 4
    // REQ-KBD-020 / REQ-A11Y-037: >= 2 px logical; high contrast never hides the ring.
    readonly property int focusStrokeWidth: 2
    readonly property color focusRingColor: highContrast ? mOnSurface : mPrimary
    readonly property int radiusFull: 999
    // REQ-A11Y-035: pointer and touch target minima.
    readonly property int mouseTargetSize: 24
    readonly property int touchTargetSize: 44
    readonly property int touchRowMinimum: typeof Format !== "undefined" && Format.touchScreen
                                           ? touchTargetSize : 0

    // --- Typography (FontSizeTokens) ---------------------------------------------
    readonly property int fontSmall: scaled(11)
    readonly property int fontSmaller: scaled(12)
    readonly property int fontNormal: scaled(13)
    // HICS StyledText/Menu uses Tokens.font.body.small, built with pointSizeF.
    // Keep this role in points instead of treating its 12 as physical pixels.
    readonly property real bodySmallPointSize: scaledReal(12)
    readonly property real menuTextPointSize: bodySmallPointSize
    readonly property int fontLarger: scaled(15)
    readonly property int fontLarge: scaled(18)
    // Material 3 headline-small role used by modal dialog titles.
    readonly property int fontHeadline: scaled(24)
    readonly property int fontExtraLarge: scaled(28)

    // --- Blob membrane -----------------------------------------------------------
    // One authored cluster (button + popup, bar) shares a group; shape budget is 16.
    readonly property int blobSmoothing: 32
    readonly property int blobLargeRadius: 28
    readonly property int blobMaxShapes: 16
    // Same persisted zoom steps as details mode, with room for larger artwork.
    readonly property list<int> gridIcons: [32, 44, 56, 72, 88, 128]
    readonly property list<int> gridWidths: [88, 104, 120, 140, 160, 208]
    readonly property list<int> iconSizes: [16, 24, 32, 40, 48, 64]
    // Lowest rows keep the mouse target minimum (24 px); icon zoom values stay stable
    // because view_store persists icon pixels, not scaled pixels.
    // Stored values are independent of zoom, scale and device capabilities.
    readonly property int density: typeof hicsPreferences !== "undefined" && hicsPreferences
                                   ? (hicsPreferences.density ?? (hicsPreferences.compactRows ? 1 : 0)) : 0
    readonly property bool compactRows: density === 1
    readonly property int rowInset: compactRows ? small : medium
    readonly property int inputMinimum: Math.max(24, touchRowMinimum)
    readonly property int fileHeight: controlHeight(28, 36, 48)
    readonly property int toolbarHeight: controlHeight(32, 40, 48)
    readonly property int placesHeight: controlHeight(32, 40, 48)
    readonly property int menuHeight: controlHeight(30, 36, 48)
    readonly property int tabHeight: controlHeight(30, 38, 48)
    readonly property int headerHeight: controlHeight(28, 34, 44)
    readonly property int fieldHeight: controlHeight(32, 40, 48)
    readonly property int statusHeight: controlHeight(24, 30, 40)
    readonly property int itemGap: scaled(compactRows ? 4 : density === 2 ? 12 : 8)
    readonly property list<int> rowHeights: compactRows ? [36, 36, 40, 44, 56] : [44, 44, 48, 52, 64]
    // Legacy tab codes 3 and 4 must still restore 48 and 64 pixels.
    readonly property list<int> tabZoomCodes: [0, 1, 2, 40, 3, 4]
    // Gallery supporting pane policy shared by adaptive composition.
    readonly property int galleryMetadataBreakpoint: 760
    readonly property int galleryMetadataWidth: 280
    readonly property int defaultZoom: 2
    readonly property int radiusLarge: 16
    readonly property int radiusMedium: 12
    readonly property int radiusSmall: 8
    // Material 3 modal-dialog container shape, shared by dialog surfaces.
    readonly property int radiusDialog: 28

    readonly property int themeMode: typeof hicsPreferences !== "undefined" && hicsPreferences
                                     ? hicsPreferences.themeMode : 0
    readonly property var displayRoles: Tokens.roles(hicsPalette, themeMode,
                                                     Qt.styleHints.colorScheme
                                                     === Qt.ColorScheme.Light, highContrast)
    property alias primary_paletteKeyColor: themeRoot.mPrimary_paletteKeyColor
    readonly property color mPrimary_paletteKeyColor: role("primary_paletteKeyColor", "#a8627b")
    property alias secondary_paletteKeyColor: themeRoot.mSecondary_paletteKeyColor
    readonly property color mSecondary_paletteKeyColor: role("secondary_paletteKeyColor", "#8e6f78")
    property alias tertiary_paletteKeyColor: themeRoot.mTertiary_paletteKeyColor
    readonly property color mTertiary_paletteKeyColor: role("tertiary_paletteKeyColor", "#986e4c")
    property alias neutral_paletteKeyColor: themeRoot.mNeutral_paletteKeyColor
    readonly property color mNeutral_paletteKeyColor: role("neutral_paletteKeyColor", "#807477")
    property alias neutral_variant_paletteKeyColor: themeRoot.mNeutral_variant_paletteKeyColor
    readonly property color mNeutral_variant_paletteKeyColor: role("neutral_variant_paletteKeyColor",
                                                                   "#837377")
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
    readonly property color mOnSurface: role("onSurface", "#f8f4f5")
    property alias surfaceVariant: themeRoot.mSurfaceVariant
    readonly property color mSurfaceVariant: role("surfaceVariant", "#514347")
    property alias onSurfaceVariant: themeRoot.mOnSurfaceVariant
    readonly property color mOnSurfaceVariant: role("onSurfaceVariant", "#f8f4f5")
    property alias inverseSurface: themeRoot.mInverseSurface
    readonly property color mInverseSurface: role("inverseSurface", "#efdfe2")
    property alias inverseOnSurface: themeRoot.mInverseOnSurface
    readonly property color mInverseOnSurface: role("inverseOnSurface", "#372e30")
    property alias outline: themeRoot.mOutline
    readonly property color mOutline: role("outline", "#9e8c91")
    property alias outlineVariant: themeRoot.mOutlineVariant
    // REQ-A11Y-029/032: >= 3:1 against all container surfaces (was #514347, ~1.8:1).
    // The palette adapter supplies the saved scheme role; built-in fallback is #8f7e82.
    readonly property color mOutlineVariant: role("outlineVariant", "#8f7e82")
    property alias shadow: themeRoot.mShadow
    readonly property color blobShadow: Qt.alpha(themeRoot.mShadow, highContrast ? 0.55 : 0.35)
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

    // Semantic aliases requested by REQ-A11Y-032 (checked on every token pair).
    readonly property color danger: mError
    readonly property color accent: mPrimary
    readonly property color textDim: mOnSurfaceVariant
    readonly property color text: mOnSurface
    readonly property color bg: mBackground
    function controlHeight(compact: int, regular: int, touch: int): int {
        return Math.max(inputMinimum, scaled(compactRows ? compact : density === 2 ? touch : regular));
    }
    function scaled(value) {
        return Tokens.rounded(value, uiScale);
    }
    function scaledReal(value) {
        return Tokens.realSize(value, uiScale);
    }
    readonly property var iconNames: ({
        menu: "application-menu", arrow_back: "go-previous", arrow_forward: "go-next",
        home: "go-home", arrow_upward: "go-up", arrow_downward: "go-down",
        chevron_left: "go-previous", chevron_right: "go-next", add: "list-add",
        remove: "list-remove", close: "window-close", refresh: "view-refresh",
        history: "document-open-recent", search: "edit-find", edit: "document-edit",
        content_copy: "edit-copy", content_cut: "edit-cut", content_paste: "edit-paste",
        delete: "user-trash", delete_forever: "edit-delete", undo: "edit-undo",
        redo: "edit-redo", select_all: "edit-select-all", create_new_folder: "folder-new",
        folder: "folder", folder_open: "folder-open",
        folder_zip: "package-x-generic", bookmark: "user-bookmarks", bookmark_add: "bookmark-new",
        description: "text-x-generic", insert_drive_file: "text-x-generic", image: "image-x-generic",
        music_note: "audio-x-generic", movie: "video-x-generic", warning: "dialog-warning",
        error: "dialog-error", info: "dialog-information", settings: "preferences-system",
        check: "dialog-ok", cancel: "dialog-cancel", save: "document-save",
        grid_view: "view-grid", view_list: "view-list-details", open_in_new: "window-new",
        more_horiz: "view-more-horizontal", more_vert: "view-more", filter_alt: "view-filter",
        terminal: "utilities-terminal", download: "folder-download", computer: "computer",
        storage: "drive-harddisk", link: "emblem-symbolic-link", lock: "changes-prevent"
    })
    function desktopIcon(symbol) {
        if (!Object.prototype.hasOwnProperty.call(iconNames, symbol))
            return "";
        const name = iconNames[symbol];
        return name + "-symbolic";
    }
    function role(name, fallback) {
        if (qtAppearance && !name.startsWith("term")) {
            const p = systemColors;
            const dark = p.window.hslLightness < 0.5;
            const paper = highContrast ? (dark ? "#000000" : "#ffffff") : p.window;
            const ink = highContrast ? (dark ? "#ffffff" : "#000000") : p.windowText;
            const accent = highContrast ? ink : p.highlight;
            const onAccent = highContrast ? paper : p.highlightedText;
            switch (name) {
            case "background": case "surface": case "surfaceDim": case "surfaceContainerLow":
                return paper;
            case "surfaceContainerLowest": case "surfaceBright":
                return highContrast ? paper : p.base;
            case "surfaceContainer": case "surfaceVariant":
                return highContrast ? paper : p.alternateBase;
            case "surfaceContainerHigh": case "surfaceContainerHighest":
                return highContrast ? paper : p.button;
            case "inverseSurface": case "outline": case "onBackground": case "onSurface":
            case "onSurfaceVariant": case "onPrimaryContainer": case "onSecondaryContainer":
            case "onTertiaryContainer": case "onErrorContainer": case "onSuccessContainer":
                return ink;
            case "outlineVariant":
                return highContrast ? ink : p.mid;
            case "inverseOnSurface": case "onSecondary": case "onTertiary":
                return paper;
            case "primaryContainer": case "secondaryContainer": case "tertiaryContainer":
                return Qt.tint(paper, Qt.alpha(accent, highContrast ? 0.18 : 0.22));
            case "errorContainer": case "successContainer":
                return Qt.tint(paper, Qt.alpha(name === "errorContainer" ? themeRoot.error : themeRoot.success,
                                               highContrast ? 0.18 : 0.22));
            case "primary": case "surfaceTint": case "inversePrimary":
                return accent;
            case "onPrimary":
                return onAccent;
            case "secondary": case "tertiary":
                return highContrast ? ink : p.text;
            case "shadow": case "scrim":
                return "#000000";
            case "error": case "success":
                return highContrast ? ink : name === "error" ? (dark ? "#ffb4ab" : "#a41612")
                                                             : (dark ? "#88dba1" : "#12602e");
            case "onError": case "onSuccess":
                return paper;
            default:
                return name.startsWith("on") ? paper : ink;
            }
        }
        return Tokens.lookup(displayRoles, name, fallback);
    }
}
