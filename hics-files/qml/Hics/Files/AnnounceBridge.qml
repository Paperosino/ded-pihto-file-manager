pragma ComponentBehavior: Bound
import QtQuick
import Hics.Files 1.0

/// Announces a change to assistive technology without moving the keyboard focus
/// (spec 21 §3.6, REQ-A11Y-025/026/028).
///
/// The message text is produced by the caller through `qsTr()`, so it is translated in
/// QML and never assembled in Rust or C++. This element owns one direction only: it turns
/// a new `message` into the `announced` signal with the politeness the caller asked for.
/// The accessibility bridge listens to that signal and publishes the text, so calling
/// into QML from native code is never needed.
Item {
    id: bridge
    /// The text to speak; empty means nothing is announced.
    property string message: ""
    /// `true` for Assertive politeness (errors, conflicts), `false` for Polite
    /// (progress, completion).
    property bool assertive: false
    signal announced(string text, bool assertive)
    /// Publishing. The window assigns `message` and `assertive` imperatively (a binding on
    /// an incrementally updated element would be re-evaluated over the assignment), so the
    /// text is spoken from here, exactly once per new message.
    function speak(text, assertiveness) {
        message = text;
        assertive = assertiveness;
        if (text.length > 0)
            bridge.announced(text, assertiveness);
    }
    onMessageChanged: {
        if (message.length > 0)
            bridge.announced(message, assertive);
    }
    visible: false
    width: 0
    height: 0
}
