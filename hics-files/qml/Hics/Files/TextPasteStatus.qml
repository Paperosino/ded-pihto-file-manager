import QtQuick

// Shared inline clipboard status for bounded plain-text paste fields. Filled by the UI slice.
Item {
    property var policy: null
    property bool busy: false
    property bool failed: false
}
