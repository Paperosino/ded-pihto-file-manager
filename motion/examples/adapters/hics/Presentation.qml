import Hics.Motion 1.0

MotionScalar {
    required property bool requestedVisible
    required property bool backingWindowVisible
    target: requestedVisible && backingWindowVisible ? 1 : 0
}
