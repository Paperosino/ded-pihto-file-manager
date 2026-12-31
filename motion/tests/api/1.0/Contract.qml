import QtQuick
import Hics.Motion 1.0

MotionHost {
    id: root
    property bool fullDefined: MotionPolicy.Full === 0
    property int fullMode: MotionPolicy.Full
    property int reducedMode: MotionPolicy.Reduced
    property int offMode: MotionPolicy.Off
    property bool registered: false
    MotionScalar {
        id: channel
        objectName: "channel"
        target: 0.75
    }
    Component.onCompleted: {
        registered = root.track(channel)
        channel.sample()
    }
}
