pragma ComponentBehavior: Bound
import QtQuick
import Hics.Files 1.0

// The caller owns its draft. Only an explicit folder confirmation can change it.
Loader {
    id: host
    required property string prefix
    property bool absoluteOnly: false
    signal chosen(string uri, string location)

    function choose(location, anchor) {
        active = true;
        if (!item || item.visible)
            return;
        item.returnFocusItem = anchor;
        item.startDirectory = location;
        item.open();
    }
    function dismiss() {
        if (item) {
            item.returnFocusItem = null;
            item.close();
        }
    }

    active: false
    sourceComponent: FilePicker {
        onPicked: (uris, sources) => {
            if (opened && uris.length === 1 && uris[0] === currentUri)
                host.chosen(uris[0], destination.location);
        }
        objectName: host.prefix + "Picker"
        controlPrefix: host.prefix
        category: host.prefix
        localOnly: true
        mode: FilePicker.SelectFolder
        confirmationAllowed: !host.absoluteOnly || (destination.location.startsWith("/")
                                                    && destination.location.length > 1)
    }
}
