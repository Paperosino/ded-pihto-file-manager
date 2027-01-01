pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.impl as ControlsImpl
import Hics.Files 1.0

Text {
    id: glyph
    required property string symbol
    // Repeated view delegates share Qt's glyph atlas. A layer per placeholder
    // would otherwise split every grid batch when both thumbnail pages fill.
    property bool batchGlyphs: false
    onSymbolChanged: cache.invalidate()
    onFontChanged: cache.invalidate()
    onColorChanged: cache.invalidate()
    onWidthChanged: cache.invalidate()
    onHeightChanged: cache.invalidate()
    // Keep an em in the same font for the surrounding layout. No external
    // path is accepted here. Missing theme entries retain the bundled glyph.
    text: themed.ready ? "\u2003" : symbol
    Loader {
        id: themed
        property bool ready: false
        function syncIcon() {
            ready = !!item && item.status === Image.Ready;
        }
        active: Theme.qtAppearance && Theme.desktopIcon(glyph.symbol).length > 0
        onItemChanged: Qt.callLater(syncIcon)
        anchors.centerIn: parent
        width: glyph.font.pixelSize
        height: width
        sourceComponent: ControlsImpl.IconImage {
            objectName: "qtSystemIcon"
            name: Theme.desktopIcon(glyph.symbol)
            color: glyph.color
            onStatusChanged: Qt.callLater(themed.syncIcon)
            visible: themed.ready && status === Image.Ready
            fillMode: Image.PreserveAspectFit
            Accessible.ignored: true
        }
    }
    font.family: Theme.symbolFamily
    font.pixelSize: Theme.iconStandard
    font.variableAxes: ({
                            "FILL": 0,
                            "wght": 400,
                            "GRAD": -25,
                            "opsz": 24
                        })
    // Qt rasterises curves at the window DPR. Cache a live layer only on
    // accelerated backends. The software renderer paints the glyph directly.
    renderType: batchGlyphs ? Text.QtRendering : Text.CurveRendering
    // One cached texture per live symbol. Drop it synchronously on a key
    // change, even if the replacement has the same physical dimensions.
    layer.enabled: !batchGlyphs && cache.admitted && visible && GraphicsInfo.api
                   !== GraphicsInfo.Software && width > 0 && height > 0
    layer.textureSize: Qt.size(Math.ceil(width * cache.ratio), Math.ceil(height * cache.ratio))
    antialiasing: true
    textFormat: Text.PlainText
    color: Theme.mOnSurface
    horizontalAlignment: Text.AlignHCenter
    verticalAlignment: Text.AlignVCenter
    Accessible.ignored: true
    QtObject {
        id: cache
        readonly property real ratio: glyph.Screen.devicePixelRatio
        readonly property int mode: Theme.themeMode
        readonly property bool contrast: Theme.highContrast
        property bool admitted: false
        function invalidate() {
            if (admitted) {
                admitted = false;
                Qt.callLater(restore);
            }
        }
        function restore() {
            admitted = true;
        }
        Component.onCompleted: Qt.callLater(restore)
        onRatioChanged: invalidate()
        onModeChanged: invalidate()
        onContrastChanged: invalidate()
    }
}
