pragma ComponentBehavior: Bound
import QtQuick
import Hics.Files 1.0

// Release even if a delegate is pooled before its Loader is destroyed.
Image {
    id: previewImage
    required property bool inViewport
    required property url thumbnailSource
    source: inViewport && !density.resetting ? thumbnailSource : ""
    cache: false
    retainWhileLoading: false
    asynchronous: true
    // Request a physical square without changing the model-owned source URI.
    // The cached preview is capped at 256. Even at that ceiling a screen
    // change releases the old texture before the next request.
    sourceSize: Qt.size(density.edge, density.edge)
    fillMode: Image.PreserveAspectFit
    QtObject {
        id: density
        readonly property real ratio: previewImage.Screen.devicePixelRatio
        readonly property int edge: Math.max(1, Math.min(256, Math.ceil(Math.max(previewImage.width,
                                                                                 previewImage.height)
                                                                        * ratio)))
        property bool resetting: false
        function restore() {
            resetting = false;
        }
        onRatioChanged: {
            resetting = true;
            Qt.callLater(restore);
        }
    }
}
