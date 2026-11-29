pragma ComponentBehavior: Bound
import QtQuick

/// Announces a change to assistive technology without moving the keyboard focus
/// (spec 21 §3.6, REQ-A11Y-025/026/028).
///
/// The message text is produced by the caller through `qsTr()`, so it is translated in
/// QML and never assembled in Rust. This element only owns the "say this once" part: the
/// signal reaches native code through `announced()`, where Qt turns it into a
/// `QAccessibleAnnouncementEvent` with the requested politeness. Declaring the signal on a
/// QML element (instead of calling back into QML from Rust) keeps the direction of the
/// call one way: Rust → QML text, QML → Rust announcement.
Item {
    id: bridge
    visible: false
    width: 0
    height: 0
    /// The text to speak; empty means nothing is announced.
    property string message: ""
    /// `true` for `Assertive` politeness (errors, conflicts), `false` for `Polite`
    /// (progress, completion).
    property bool assertive: false
    signal announced(string text, bool assertive)
    onMessageChanged: {
        if (message.length > 0) bridge.announced(message, assertive)
    }
}