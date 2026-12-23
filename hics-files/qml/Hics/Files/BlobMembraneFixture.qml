pragma ComponentBehavior: Bound
import QtQuick
import Hics.Blobs
import Hics.Files 1.0

// Visual proof surface for the HICS SDF membrane (only used by HICS_FM_SMOKE_BLOB).
//
// Layout is fixed and documented so the pixel assertions in application.cpp can
// address exact coordinates:
//   plate  : 16,16  288x64   radius 24
//   islands: 16,96 and 128,96 each 96x48 radius 24 (the fillet must bridge them)
//
// The frame (BlobInvertedRect) is deliberately NOT part of this fixture: the scene-graph
// uniform block the renderer provides only fits three rect slots for this shader, so a
// fourth shape would be clipped. Frame/popup membranes are exercised in the app UI.
// The text overlay is drawn *behind* the membrane, so it never covers the shapes.
Item {
    id: root
    objectName: "blobFixture"
    implicitWidth: 320
    implicitHeight: 176
    visible: true
    /// Set by the smoke probe: whether the running renderer executes the SDF shader.
    property bool shaderPath: true
    readonly property int shapeCount: membrane.group.activeShapeCount

    Rectangle {
        anchors.fill: parent
        color: Theme.surface
        radius: Theme.radiusMedium
    }

    Column {
        anchors.centerIn: parent
        spacing: Theme.spaceS
        Text {
            anchors.horizontalCenter: parent.horizontalCenter
            text: root.shaderPath ? qsTr("SDF membrane") : qsTr("Fallback surface")
            color: Theme.primary
            font.family: Theme.fontFamily
            font.pixelSize: Theme.fontLarge
        }
        Text {
            anchors.horizontalCenter: parent.horizontalCenter
            //: %n counts shapes combined in the membrane rendering demo.
            text: qsTr("%n shapes merged", "", root.shapeCount)
            color: Theme.onSurfaceVariant
            font.family: Theme.fontFamily
            font.pixelSize: Theme.fontNormal
        }
    }

    HicsBlob {
        id: membrane
        anchors.fill: parent
        color: Theme.surfaceContainerHigh
        shadowSize: 0
    }

    BlobShape {
        x: 16
        y: 16
        width: 288
        height: 64
        group: membrane.group
        radius: Theme.radiusMembrane
    }

    Repeater {
        model: [
            Qt.point(16, 96),
            Qt.point(128, 96)
        ]
        delegate: BlobShape {
            id: island
            required property point modelData
            x: modelData.x
            y: modelData.y
            width: 96
            height: 48
            group: membrane.group
            radius: Theme.radiusMembrane
        }
    }

}
