pragma ComponentBehavior: Bound
import QtQuick
import Hics.Files 1.0

// Release even if a delegate is pooled before its Loader is destroyed.
Image {
    required property bool inViewport
    required property url thumbnailSource
    source: inViewport ? thumbnailSource : ""
    cache: false
    retainWhileLoading: false
    asynchronous: true
    sourceSize.width: 256
    sourceSize.height: 256
    fillMode: Image.PreserveAspectFit
}
