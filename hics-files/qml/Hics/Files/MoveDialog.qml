pragma ComponentBehavior: Bound
import QtQuick
import Hics.Files 1.0

FilePicker {
    property string sourcesJson: ""
    signal moveRequested(string directory, string sourcesJson)
    onPicked: (uris, sources) => moveRequested(uris[0], sourcesJson)
    objectName: "moveDialog"
    controlPrefix: "move"
    localOnly: true
    category: "move"
    mode: FilePicker.SelectFolder
    accessibleName: qsTr("Move to…")
    confirmText: qsTr("Move here")
    confirmationAllowed: sourcesJson.length > 0 && sourcesJson !== "[]"
}
