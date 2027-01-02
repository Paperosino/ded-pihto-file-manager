pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts
import QtQuick.Controls
import Hics.Files 1.0
import Hics.Native

Dialog {
    id: dialog
    font.pixelSize: Theme.fontNormal
    property Item ownerPane
    property int chartMode: 0
    function tone(index) {
        return [Theme.primary, Theme.tertiary, Theme.secondary, Theme.outline][index % 4];
    }
    property int folderIndex: 0
    property int sortIndex: 0
    property bool reversed: false
    function changePage(delta: int): void {
        const next = offset + delta;
        if (next < 0 || next >= (pageData?.total ?? 0))
            return;
        offset = next;
        list.currentIndex = list.count ? 0 : -1;
        list.positionViewAtBeginning();
        list.forceActiveFocus();
    }
    Shortcut {
        sequence: "Alt+PgUp"
        enabled: dialog.activeFocus && dialog.offset > 0
        onActivated: dialog.changePage(-100)
    }
    Shortcut {
        sequence: "Alt+PgDown"
        enabled: dialog.activeFocus && dialog.offset + 100 < (dialog.pageData?.total ?? 0)
        onActivated: dialog.changePage(100)
    }
    property int offset: 0
    property var pendingHit: null
    readonly property var pageData: scanner.phase === 2 ? JSON.parse(
        scanner.usagePage(folderIndex, sortIndex, reversed, offset)) : null
    readonly property var selected: pageData?.rows[list.currentIndex] ?? null
    signal reveal(Item pane, var hit)
    function inspect(pane, root) {
        chartMode = 0;
        ownerPane = pane;
        folderIndex = 0;
        sortIndex = 0;
        reversed = false;
        offset = 0;
        open();
        scanner.usage(root);
    }
    function openSubtree(index) {
        folderIndex = index;
        offset = 0;
        list.forceActiveFocus();
    }
    function showSelected() {
        if (!selected?.snapshot)
            return;
        pendingHit = {parentUri: pageData.uri, snapshot: selected.snapshot};
        close();
    }
    onClosed: {
        scanner.cancel();
        if (pendingHit)
            reveal(ownerPane, pendingHit);
        pendingHit = null;
        ownerPane = null;
    }
    onPageDataChanged: {
        list.currentIndex = pageData?.rows.length ? 0 : -1;
        list.positionViewAtBeginning();
    }
    parent: Overlay.overlay
    anchors.centerIn: parent
    width: Math.min(Theme.scaled(880), (parent?.width || 0) - Theme.spaceL)
    height: Math.min(Theme.scaled(680), (parent?.height || 0) - Theme.spaceL)
    padding: Theme.spaceL
    modal: true
    focus: true
    background: Rectangle {
        color: Theme.surfaceContainerHigh
        radius: Theme.radiusLarge
        border.color: Theme.outline
        border.width: 1
    }
    contentItem: ColumnLayout {
        RowLayout {
            Layout.fillWidth: true
            Label {
                Layout.fillWidth: true
                color: Theme.onSurface
                text: qsTr("Disk usage")
                elide: Text.ElideRight
                font.bold: true
            }
            Repeater {
                model: [qsTr("Table"), qsTr("Ring"), qsTr("Treemap")]
                delegate: ToolbarButton {
                    required property int index
                    required property string modelData
                    objectName: "usageMode" + index
                    text: modelData
                    checked: dialog.chartMode === index
                    onClicked: dialog.chartMode = index
                }
            }
        }
        Label {
            Layout.fillWidth: true
            color: Theme.onSurface
            textFormat: Text.PlainText
            text: dialog.pageData ? Format.displayPath(dialog.pageData.uri) : (scanner.phase === 3 ? qsTr("Cannot scan this location") : qsTr("Scanning…"))
            elide: Text.ElideMiddle
            FullTextHint {}
        }
        Label {
            Layout.fillWidth: true
            objectName: "usageTotals"
            color: Theme.onSurface
            //: %1 is logical size, %2 is the number of bytes allocated on disk.
            text: dialog.pageData ? qsTr("Logical %1 · On disk %2").arg(Format.dataSizeText(
                     dialog.pageData.logical)).arg(Format.dataSizeText(dialog.pageData.allocated)) : ""
            wrapMode: Text.Wrap
        }
        Label {
            Layout.fillWidth: true
            objectName: "usageWarning"
            visible: !!dialog.pageData?.missing
            color: Theme.error
            text: qsTr("Incomplete totals. Some entries could not be measured.")
            wrapMode: Text.Wrap
            Accessible.role: Accessible.AlertMessage
        }
        Label {
            Layout.fillWidth: true
            color: Theme.onSurface
            text: qsTr("File data only. Hard links count once. Shared blocks may not be freed.")
            wrapMode: Text.Wrap
        }
        RowLayout {
            Layout.fillWidth: true
            Layout.leftMargin: diagram.visible ? Math.max(0, diagram.width + body.spacing
                                                       - parentButton.implicitWidth - spacing) : 0
            ToolbarButton {
                id: parentButton
                onClicked: dialog.openSubtree(dialog.pageData.parent)
                objectName: "usageUp"
                enabled: dialog.folderIndex > 0
                symbol: "arrow_upward"
                toolTipText: qsTr("Parent folder")
                Accessible.name: toolTipText
            }
            Repeater {
                id: sortButtons
                model: [qsTr("Name"), qsTr("Logical"), qsTr("On disk")]
                delegate: ToolbarButton {
                    required property int index
                    required property string modelData
                    onClicked: {
                        dialog.reversed = checked && !dialog.reversed;
                        dialog.sortIndex = 2 - index;
                        dialog.offset = 0;
                    }
                    Layout.fillWidth: true
                    Layout.preferredWidth: index === 0 ? Math.max(implicitWidth, list.width * 0.52 - parentButton.implicitWidth) : Math.max(implicitWidth, list.width * 0.24)
                    objectName: "usageSort" + (2 - index)
                    checked: dialog.sortIndex === 2 - index
                    text: modelData
                    trailingSymbol: !checked ? "" : (index === 0) !== dialog.reversed ? "arrow_upward" : "arrow_downward"
                }
            }
        }
        RowLayout {
            id: body
            Layout.fillWidth: true
            Layout.fillHeight: true
            ColumnLayout {
                id: diagram
                visible: dialog.chartMode > 0
                Layout.preferredWidth: dialog.availableWidth * 0.36
                Layout.maximumWidth: dialog.availableWidth * 0.36
                Layout.fillHeight: true
                Label {
                    Layout.fillWidth: true
                    color: Theme.onSurface
                    horizontalAlignment: Text.AlignHCenter
                    text: qsTr("On disk")
                }
                Canvas {
                    id: chart
                    objectName: "usageChart"
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    Accessible.ignored: true
                    readonly property real diameter: Math.max(0, Math.min(width, height) - 2 * Theme.spaceXS)
                    readonly property int current: list.currentIndex
                    readonly property int mode: dialog.chartMode
                    readonly property color edge: Theme.surfaceContainerHigh
                    readonly property color focusColor: Theme.onSurface
                    readonly property var parts: geometry()
                    function geometry() {
                        const items = [];
                        let total = 0;
                        const rows = dialog.pageData?.rows ?? [];
                        for (let i = 0; i < rows.length; i++) {
                            const fraction = rows[i].fraction;
                            if (fraction <= 0)
                                continue;
                            items.push({index: i, start: total, weight: fraction, color: dialog.tone(i)});
                            total += fraction;
                        }
                        if (total < 1 - 1e-12 && dialog.pageData?.total > rows.length
                                && Number(dialog.pageData.allocated) > 0)
                            items.push({index: -1, start: total, weight: 1 - total, color: Theme.surfaceContainer});
                        if (mode === 2 && items.length)
                            divide(items, 0, items.length, 0, 0, width, height);
                        return items;
                    }
                    function divide(items, lo, hi, x, y, w, h) {
                        if (hi - lo === 1) {
                            items[lo].box = Qt.rect(x, y, w, h);
                            return;
                        }
                        const start = items[lo].start;
                        const weight = items[hi - 1].start - start + items[hi - 1].weight;
                        let mid = lo + 1;
                        while (mid < hi - 1 && items[mid].start - start < weight / 2)
                            mid++;
                        const ratio = (items[mid].start - start) / weight;
                        const dx = w >= h ? w * ratio : 0;
                        const dy = w >= h ? 0 : h * ratio;
                        divide(items, lo, mid, x, y, w >= h ? dx : w, w >= h ? h : dy);
                        divide(items, mid, hi, x + dx, y + dy, w - dx, h - dy);
                    }
                    function pick(x, y) {
                        const dx = x - width / 2;
                        const dy = y - height / 2;
                        const distance = Math.sqrt(dx * dx + dy * dy);
                        const turn = (Math.atan2(dy, dx) / (2 * Math.PI) + 1.25) % 1;
                        for (const part of parts) {
                            if (mode === 1 && distance >= diameter * 0.5 * 0.55 && distance <= diameter * 0.5
                                    && turn >= part.start && turn < part.start + part.weight)
                                return part.index;
                            const b = part.box;
                            if (b && x >= b.x && x < b.x + b.width && y >= b.y && y < b.y + b.height)
                                return part.index;
                        }
                        return -1;
                    }
                    onPartsChanged: requestPaint()
                    onCurrentChanged: requestPaint()
                    onEdgeChanged: requestPaint()
                    onFocusColorChanged: requestPaint()
                    onPaint: {
                        const ctx = getContext("2d");
                        ctx.clearRect(0, 0, width, height);
                        for (const part of parts) {
                            ctx.beginPath();
                            if (mode === 1) {
                                const a = (part.start - 0.25) * 2 * Math.PI;
                                const b = a + part.weight * 2 * Math.PI;
                                ctx.arc(width / 2, height / 2, diameter * 0.5, a, b);
                                ctx.arc(width / 2, height / 2, diameter * 0.5 * 0.55, b, a, true);
                            } else if (part.box) {
                                const box = part.box;
                                ctx.rect(box.x, box.y, box.width, box.height);
                            }
                            ctx.closePath();
                            ctx.fillStyle = part.color;
                            ctx.fill();
                            const active = part.index >= 0 && part.index === current;
                            ctx.lineWidth = active ? 3 : 1;
                            ctx.strokeStyle = active ? focusColor : edge;
                            ctx.stroke();
                        }
                    }
                    TapHandler {
                        onTapped: point => {
                            const index = chart.pick(point.position.x, point.position.y);
                            if (index >= 0) {
                                list.currentIndex = index;
                                list.positionViewAtIndex(index, ListView.Contain);
                                list.forceActiveFocus();
                            }
                        }
                    }
                    Label {
                        visible: !chart.parts.length
                        anchors.centerIn: parent
                        color: Theme.onSurface
                        text: Format.dataSizeText("0")
                    }
                }
                Label {
                    Layout.fillWidth: true
                    visible: dialog.pageData?.total > 100
                    text: qsTr("Dimmed area · Other pages")
                    color: Theme.onSurfaceVariant
                    wrapMode: Text.Wrap
                }
                Label {
                    Layout.fillWidth: true
                    text: dialog.selected ? Format.displayLiteralPath(dialog.selected.name) : ""
                    textFormat: Text.PlainText
                    color: Theme.onSurface
                    elide: Text.ElideMiddle
                    FullTextHint {}
                    horizontalAlignment: Text.AlignHCenter
                }
            }
            ListView {
                id: list
                Keys.onReturnPressed: {
                    if (dialog.selected?.child != null)
                        dialog.openSubtree(dialog.selected.child);
                    else
                        dialog.showSelected();
                }
                Keys.onPressed: event => {
                    if (event.key === Qt.Key_Backspace && dialog.folderIndex > 0) {
                        event.accepted = true;
                        dialog.openSubtree(dialog.pageData.parent);
                    }
                }
                Layout.fillHeight: true
                Layout.fillWidth: true
                objectName: "usageRows"
                clip: true
                activeFocusOnTab: true
                model: dialog.pageData?.rows ?? []
                Accessible.role: Accessible.List
                Accessible.name: qsTr("Disk usage")
                ScrollBar.vertical: ScrollBar {}
                delegate: ItemDelegate {
                    id: row
                    required property int index
                    required property var modelData
                    readonly property string logical: modelData.missing && modelData.logical === "0" ? "—" : Format.dataSizeText(modelData.logical)
                    readonly property string allocated: modelData.missing && modelData.allocated === "0" ? "—" : Format.dataSizeText(modelData.allocated)
                    //: %1 is the entry name.
                    readonly property string caption: modelData.shared ? qsTr("%1 · Already counted").arg(modelData.name)
                        //: %1 is the entry name.
                        : modelData.missing ? qsTr("%1 · Incomplete").arg(modelData.name) : modelData.name
                    onClicked: {
                        list.currentIndex = index;
                        list.forceActiveFocus();
                    }
                    onDoubleClicked: if (modelData.child != null) dialog.openSubtree(modelData.child)
                    objectName: "usageRow" + index
                    width: list.width
                    height: Math.max(Theme.touchTargetSize, Theme.scaled(40))
                    padding: 0
                    highlighted: ListView.isCurrentItem
                    Accessible.role: Accessible.ListItem
                    //: %1 is the entry name, %2 its logical size, %3 the allocated size.
                    Accessible.name: qsTr("%1 · Logical %2 · On disk %3").arg(caption).arg(logical).arg(allocated)
                    Accessible.selected: highlighted
                    background: Rectangle {
                        color: row.highlighted ? Theme.primaryContainer : "transparent"
                        radius: Theme.radiusSmall
                        border.width: row.highlighted && list.activeFocus ? 2 : 0
                        border.color: dialog.tone(row.index)
                    }
                    contentItem: RowLayout {
                        Item {
                            Layout.fillWidth: true
                            Layout.fillHeight: true
                            Label {
                                anchors.centerIn: parent
                                width: parent.width - Theme.spaceM
                                color: row.highlighted ? Theme.onPrimaryContainer : Theme.onSurface
                                textFormat: Text.PlainText
                                text: (row.modelData.child != null ? "› " : "") + row.caption
                                elide: Text.ElideMiddle
                                FullTextHint {}
                            }
                            Rectangle {
                                anchors.left: parent.left
                                anchors.bottom: parent.bottom
                                anchors.bottomMargin: Theme.spaceXS
                                objectName: "usageBar" + row.index
                                width: parent.width * row.modelData.fraction
                                height: Theme.scaled(4)
                                color: dialog.tone(row.index)
                            }
                        }
                        Repeater {
                            model: [row.logical, row.allocated]
                            delegate: Label {
                                required property string modelData
                                required property int index
                                objectName: "usageValue" + row.index + "_" + index
                                Layout.preferredWidth: sortButtons.itemAt(index + 1)?.width ?? 0
                                color: row.highlighted ? Theme.onPrimaryContainer : Theme.onSurface
                                text: modelData
                                horizontalAlignment: Text.AlignHCenter
                                elide: Text.ElideRight
                            }
                        }
                    }
                }
            }
        }
        RowLayout {
            Layout.fillWidth: true
            visible: (dialog.pageData?.total ?? 0) > 100
            ToolbarButton {
                onClicked: dialog.changePage(-100)
                toolTipText: text + "  Alt+PgUp"
                enabled: dialog.offset > 0
                text: qsTr("Previous")
            }
            Label {
                color: Theme.onSurface
                text: (dialog.offset + 1) + " / " + (dialog.pageData?.total ?? 0)
            }
            ToolbarButton {
                onClicked: dialog.changePage(100)
                toolTipText: text + "  Alt+PgDown"
                enabled: dialog.offset + 100 < (dialog.pageData?.total ?? 0)
                text: qsTr("Next")
            }
        }
        Flow {
            Layout.fillWidth: true
            ToolbarButton {
                onClicked: dialog.openSubtree(dialog.selected.child)
                objectName: "usageEnter"
                enabled: dialog.selected?.child != null
                text: qsTr("Explore folder")
            }
            ToolbarButton {
                onClicked: dialog.showSelected()
                objectName: "usageReveal"
                enabled: !!dialog.selected?.snapshot
                text: qsTr("Show in folder")
            }
            ToolbarButton {
                onClicked: dialog.close()
                objectName: "usageClose"
                text: scanner.phase === 1 ? qsTr("Cancel") : qsTr("Close")
            }
        }
    }
    FolderComparison {
        id: scanner
    }
}
