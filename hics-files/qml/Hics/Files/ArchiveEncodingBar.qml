pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0

Flow {
    id: encodingBar
    required property var listing
    Layout.fillWidth: true
    visible: !!listing && listing.archiveAmbiguous
    enabled: visible && !listing.busy && !listing.sorting
    spacing: Theme.medium
    Label {
        text: qsTranslate("HicsFileManager", "Check filename encoding")
        color: Theme.onSurfaceVariant
        width: Math.min(implicitWidth, encodingBar.width)
        wrapMode: Text.Wrap
    }
    Repeater {
        model: ["Auto", "CP866", "Windows-1251", "UTF-8", "CP437", "CP1252"]
        delegate: ToolbarButton {
            required property int index
            required property string modelData
            onClicked: encodingBar.listing.chooseArchiveEncoding(index)
            objectName: "archiveEncoding" + index
            text: index === 0 ? qsTranslate("HicsFileManager", "Automatic") : modelData
            symbol: encodingBar.listing?.archiveEncoding === index ? "check" : "translate"
            Accessible.checked: encodingBar.listing?.archiveEncoding === index
        }
    }
}
