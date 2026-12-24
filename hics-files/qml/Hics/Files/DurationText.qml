pragma ComponentBehavior: Bound
import QtQuick
import Hics.Files 1.0

QtObject {
    // Qt's numerus parameter is a signed integer. Passing a real would select
    // a category for a different number (for example 1 instead of 1.5).
    function remaining(seconds: real): string {
        if (!isFinite(seconds) || seconds < 0)
            return "";
        if (Number.isInteger(seconds) && seconds <= 2147483647)
            //: %Ln is an integer count of seconds for the whole batch.
            return qsTr("All items: about %Ln second(s) left", "", seconds);
        if (Number.isInteger(seconds))
            //: %1 is a large integer count of seconds, outside the numerus range.
            return qsTr("All items: about %1 s left").arg(seconds.toLocaleString(Qt.locale(), "f",
                                                                                 0));
        //: Fractional duration, CLDR other. %1 is a localized decimal number.
        return qsTr("All items: about %1 seconds left", "other").arg(seconds.toLocaleString(
                                                                         Qt.locale(), "f", 1));
    }
}
