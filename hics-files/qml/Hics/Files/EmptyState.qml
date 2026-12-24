pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import Hics.Files 1.0

// The owning view supplies translated labels and dispatches to its own pane.
Flickable {
    id: stateView
    required property string reason
    required property string primaryText
    property string primarySymbol: ""
    property string secondaryText: ""
    property string secondarySymbol: ""
    signal primaryRequested
    signal secondaryRequested

    function reveal(button) {
        if (!button || !button.activeFocus)
            return;
        const top = body.y + button.y;
        let target = contentY;
        if (top < contentY)
            target = top;
        else if (top + button.height > contentY + height)
            target = Math.min(top, top + button.height - height);
        contentY = Math.max(originY, Math.min(originY + Math.max(0, contentHeight - height),
                                              target));

    }

    onReasonChanged: contentY = 0
    onHeightChanged: Qt.callLater(reveal, primaryAction && primaryAction.activeFocus
                                  ? primaryAction : secondaryAction)
    onContentHeightChanged: Qt.callLater(reveal, primaryAction && primaryAction.activeFocus
                                         ? primaryAction : secondaryAction)

    objectName: "emptyState"
    clip: true
    contentWidth: width
    contentHeight: body.height + Theme.padS * 2
    interactive: contentHeight > height
    boundsBehavior: Flickable.StopAtBounds
    ScrollBar.vertical: ScrollBar {
        policy: ScrollBar.AsNeeded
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
            id: primaryAction
            onActiveFocusChanged: if (activeFocus)
                                      stateView.reveal(this)
            onClicked: stateView.primaryRequested()
            objectName: "emptyStatePrimary"
            anchors.horizontalCenter: parent.horizontalCenter
            width: Math.min(implicitWidth, body.width)
            wrapText: true
            text: stateView.primaryText
            symbol: stateView.primarySymbol
            contentColor: Theme.primary
        }

        ToolbarButton {
            id: secondaryAction
            onActiveFocusChanged: if (activeFocus)
                                      stateView.reveal(this)
            onClicked: stateView.secondaryRequested()
            objectName: "emptyStateSecondary"
            anchors.horizontalCenter: parent.horizontalCenter
            width: Math.min(implicitWidth, body.width)
            wrapText: true
            visible: stateView.secondaryText.length > 0
            text: stateView.secondaryText
            symbol: stateView.secondarySymbol
        }
    }
}
