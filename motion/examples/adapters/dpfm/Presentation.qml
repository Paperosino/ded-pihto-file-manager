import Hics.Motion 1.0

MotionScalar {
    required property int selectedCount
    target: selectedCount > 0 ? 1 : 0
}
