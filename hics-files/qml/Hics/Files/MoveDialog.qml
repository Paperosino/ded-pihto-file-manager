pragma ComponentBehavior: Bound
import QtQuick
import Hics.Files 1.0

FilePicker {
    property bool writeAllowed: true
    property string sourcesJson: ""
    signal moveRequested(string directory, string sourcesJson)
    onPicked: (uris, sources) => moveRequested(uris[0], sourcesJson)
    objectName: "moveDialog"
    controlPrefix: "move"
    localOnly: true
    category: "move"
    mode: FilePicker.SelectFolder
    accessibleName: qsTr("Move to…")
    readonly property bool sameDirectory: !!currentUri && currentUri === startDirectory
    confirmText: sameDirectory ? qsTr("Choose another folder") : qsTr("Move here")
    confirmationAllowed: !sameDirectory && writeAllowed && sourcesJson.length > 0 && sourcesJson !== "[]"
}
