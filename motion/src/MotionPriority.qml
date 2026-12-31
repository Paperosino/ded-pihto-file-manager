import QtQuick
import Hics.Motion 1.0

// A read-only presentation decision. No writes to application focus or selection.
QtObject {
    required property Item recipient
    required property bool authorized
    required property int policy
    required property real modelValue
    property bool gestureActive: false
    property real gestureValue: 0
    property bool commandActive: false
    property real commandValue: modelValue
    property real decorationValue: modelValue

    readonly property bool available: recipient !== null && authorized
    readonly property real value: !available ? 0
        : policy !== MotionPolicy.Full ? modelValue
        : gestureActive ? gestureValue
        : commandActive ? commandValue
        : decorationValue
}
