pragma ComponentBehavior: Bound
import QtQuick
import Hics.Files 1.0

FilePicker {
    objectName: "moveDialog"
    controlPrefix: "move"
    localOnly: true
    category: "move"
    mode: FilePicker.SelectFolder
    accessibleName: qsTr("Move to…")
    confirmText: qsTr("Move here")
    property string sourcesJson: ""
    confirmationAllowed: sourcesJson.length > 0 && sourcesJson !== "[]"
    signal moveRequested(string directory, string sourcesJson)
    onPicked: (uris, sources) => moveRequested(uris[0], sourcesJson)
}
