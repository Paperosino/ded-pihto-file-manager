pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import Hics.Files 1.0

// The owning view supplies translated labels and dispatches to its own pane.
Flickable {
    id: stateView
    objectName: "emptyState"
    required property string reason
    required property string primaryText
    property string primarySymbol: ""
    property string secondaryText: ""
    property string secondarySymbol: ""
    signal primaryRequested()
    signal secondaryRequested()

    clip: true
    contentWidth: width
    contentHeight: body.height + Theme.padS * 2
    interactive: contentHeight > height
    boundsBehavior: Flickable.StopAtBounds
    ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }
    onReasonChanged: contentY = 0

    function reveal(button) {
        const top = body.y + button.y
        if (top < contentY)
            contentY = top
        else if (top + button.height > contentY + height)
            contentY = Math.max(top, top + button.height - height)
    }

    Column {
        id: body
        anchors.horizontalCenter: parent.horizontalCenter
        y: Math.max(Theme.padS, (stateView.height - height) / 2)
        width: Math.max(0, stateView.width - Theme.padL * 2)
        spacing: Theme.spaceS

        Text {
            objectName: "emptyStateReason"
            width: parent.width
            text: stateView.reason
            textFormat: Text.PlainText
            wrapMode: Text.Wrap
            horizontalAlignment: Text.AlignHCenter
            color: Theme.onSurface
            font.family: Theme.fontFamily
            font.pixelSize: Theme.fontLarge
            font.weight: Font.Medium
            Accessible.role: Accessible.StaticText
            Accessible.name: text
        }

        ToolbarButton {
            objectName: "emptyStatePrimary"
            anchors.horizontalCenter: parent.horizontalCenter
            width: Math.min(implicitWidth, body.width)
            wrapText: true
            text: stateView.primaryText
            symbol: stateView.primarySymbol
            contentColor: Theme.primary
            onActiveFocusChanged: if (activeFocus) stateView.reveal(this)
            onClicked: stateView.primaryRequested()
        }

        ToolbarButton {
            objectName: "emptyStateSecondary"
            anchors.horizontalCenter: parent.horizontalCenter
            width: Math.min(implicitWidth, body.width)
            wrapText: true
            visible: stateView.secondaryText.length > 0
            text: stateView.secondaryText
            symbol: stateView.secondarySymbol
            onActiveFocusChanged: if (activeFocus) stateView.reveal(this)
            onClicked: stateView.secondaryRequested()
        }
    }
}
