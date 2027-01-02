pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0
import Hics.Native

/// Structured POSIX ACL editor. It sends entries to PropertiesModel, never xattr bytes.
Dialog {
    id: editor
    required property var metadata
    property Component progressComponent
    readonly property string accessibleName: qsTr("Edit ACL")
    property Item returnFocusItem
    property var hostDialog
    property string kind: "access"
    property var accessDraft: []
    property var defaultDraft: []
    property var entries: []
    property string newId: ""
    property string localError: ""
    property bool applying: false
    readonly property bool shortForm: height < 540
    readonly property int entryWidth: Math.min(Theme.scaled(280), Math.max(Theme.scaled(160),
                                                                           availableWidth
                                                                           - Theme.scaled(380)))
    property bool confirmRemove: false
    readonly property bool isDefault: kind === "default"
    readonly property bool defaultSupported: metadata.kind === 1 && metadata.inspection.length > 0
                                             && JSON.parse(metadata.inspection).defaultAclReadable === true
    readonly property bool hasDefault: defaultDraft.length > 0
    readonly property bool hasNamed: entries.some(entry => entry.tag === 2 || entry.tag === 8)
    readonly property bool canApply: valid(entries) && !applying && !metadata.aclSaving
    readonly property bool showingDefault: isDefault

    function parseEntries(text) {
        if (!text || !text.length)
            return [];
        try {
            const value = JSON.parse(text);
            if (!Array.isArray(value))
                return [];
            return value.map(entry => ({
                tag: Number(entry.tag),
                id: entry.id === null || entry.id === undefined ? null : Number(entry.id),
                name: entry.name ? String(entry.name) : "",
                permissions: Number(entry.permissions) & 7
            }));
        } catch (error) {
            return [];
        }
        }
            function cloneEntries(list) {
            return list.map(entry => ({
            tag: Number(entry.tag),
            id: entry.id === null || entry.id === undefined ? null : Number(entry.id),
            name: entry.name ? String(entry.name) : "",
            permissions: Number(entry.permissions) & 7
        }));
        }
            function load() {
            accessDraft = parseEntries(metadata.aclAccess);
            defaultDraft = parseEntries(metadata.aclDefault);
            if (!accessDraft.some(entry => entry.tag === 1))
            accessDraft = baseFromMode();
            kind = "access";
            entries = cloneEntries(accessDraft);
            newId = "";
            localError = "";
            applying = false;
            confirmRemove = false;
        }
            function baseFromMode() {
            const mode = Number(metadata.mode) || 0;
            return [
            {
            tag: 1,
            id: null,
            name: "",
            permissions: (mode >> 6) & 7
        },
            {
            tag: 4,
            id: null,
            name: "",
            permissions: (mode >> 3) & 7
        },
            {
            tag: 32,
            id: null,
            name: "",
            permissions: mode & 7
        }
            ];
        }
            function rank(entry) {
            switch (entry.tag) {
            case 1:
            return 0;
            case 2:
            return 1;
            case 4:
            return 2;
            case 8:
            return 3;
            case 16:
            return 4;
            case 32:
            return 5;
            default:
            return 9;
        }
        }
            function sorted(list) {
            return list.slice().sort((left, right) => {
            const order = rank(left) - rank(right);
            if (order !== 0)
            return order;
            return (left.id === null ? -1 : left.id) - (right.id === null ? -1 : right.id);
        });
        }
            function insertRanked(list, entry) {
            for (let index = 0; index < list.length; ++index) {
            if (rank(list[index]) > rank(entry)) {
            list.splice(index, 0, entry);
            return list;
        }
        }
            list.push(entry);
            return list;
        }
            function saveActive() {
            if (kind === "access")
            accessDraft = cloneEntries(entries);
            else
            defaultDraft = cloneEntries(entries);
        }
            function switchKind(next) {
            if (next === kind || !defaultSupported || applying)
            return;
            saveActive();
            kind = next;
            entries = cloneEntries(next === "access" ? accessDraft : defaultDraft);
            localError = "";
            confirmRemove = false;
        }
            function valid(list) {
            const counts = {
            1: 0,
            4: 0,
            32: 0,
            16: 0
        };
            const seenUsers = [];
            const seenGroups = [];
            for (const entry of list) {
            if (![1, 2, 4, 8, 16, 32].includes(entry.tag))
            return false;
            if (entry.permissions < 0 || entry.permissions > 7)
            return false;
            if (entry.tag in counts)
            counts[entry.tag] += 1;
            if (entry.tag === 2 || entry.tag === 8) {
            if (entry.id === null || entry.id === undefined || !Number.isInteger(entry.id)
            || entry.id < 0)
            return false;
            const seen = entry.tag === 2 ? seenUsers : seenGroups;
            if (seen.includes(entry.id))
            return false;
            seen.push(entry.id);
        } else if (entry.id !== null && entry.id !== undefined) {
            return false;
        }
        }
            if (counts[1] !== 1 || counts[4] !== 1 || counts[32] !== 1 || counts[16] > 1)
            return false;
            if ((seenUsers.length || seenGroups.length) && counts[16] !== 1)
            return false;
            return true;
        }
            function maskEntry() {
            return entries.find(entry => entry.tag === 16) || null;
        }
            function effective(entry) {
            const mask = maskEntry();
            if (mask && (entry.tag === 2 || entry.tag === 4 || entry.tag === 8))
            return entry.permissions & mask.permissions;
            return entry.permissions;
        }
            function permissionWords(bits) {
            return [qsTr("No access"), qsTr("Execute"), qsTr("Write"), qsTr("Write and execute"),
                    qsTr("Read"), qsTr("Read and execute"), qsTr("Read and write"),
                    qsTr("Read, write and execute")][bits];
        }
            function permissionText(bits) {
            return [bits & 4 ? "r" : "-", bits & 2 ? "w" : "-", bits & 1 ? "x" : "-"].join("");
        }
            function rowLabel(entry) {
            switch (entry.tag) {
            case 1:
            return qsTr("Owner");
            case 4:
            return qsTr("Group");
            case 16:
            return qsTr("Mask");
            case 32:
            return qsTr("Other");
            case 2:
            if (entry.name.length) {
            //: %1 is the resolved user name, %2 is the numeric user ID.
            return qsTr("User: %1 (%2)").arg(entry.name).arg(entry.id);
        }
            //: %1 is the numeric user ID.
            return qsTr("User: %1").arg(entry.id);
            case 8:
            if (entry.name.length) {
            //: %1 is the resolved group name, %2 is the numeric group ID.
            return qsTr("Group: %1 (%2)").arg(entry.name).arg(entry.id);
        }
            //: %1 is the numeric group ID.
            return qsTr("Group: %1").arg(entry.id);
            default:
            return qsTr("Unknown");
        }
        }
            function setBit(rowIndex, bit, checked) {
            const list = cloneEntries(entries);
            const entry = list[rowIndex];
            entry.permissions = checked ? (entry.permissions | bit) : (entry.permissions & ~bit);
            entries = list;
            localError = "";
            saveActive();
        }
            function addNamed(tag) {
            const text = newId.trim();
            if (!text.length || !/^[0-9]+$/.test(text)) {
            localError = qsTr("Enter a numeric user or group ID.");
            return;
        }
            const id = Number(text);
            if (!Number.isSafeInteger(id) || id < 0 || id > 4294967295) {
            localError = qsTr("The user or group ID is out of range.");
            return;
        }
            if (entries.some(entry => entry.tag === tag && entry.id === id)) {
            localError = qsTr("This entry already exists.");
            return;
        }
            const list = cloneEntries(entries);
            if (!list.some(entry => entry.tag === 16)) {
            const group = list.find(entry => entry.tag === 4);
            editor.insertRanked(list, {
            tag: 16,
            id: null,
            name: "",
            permissions: group ? group.permissions : 7
        });
        }
            editor.insertRanked(list, {
            tag: tag,
            id: id,
            name: "",
            permissions: 0
        });
            entries = list;
            newId = "";
            localError = "";
            saveActive();
        }
            function findVisualItem(item, name) {
            if (!item)
            return null;
            if (item.objectName === name)
            return item;
            const children = item.children !== undefined ? item.children : item.childItems;
            if (!children)
            return null;
            for (let i = 0; i < children.length; ++i) {
            const found = findVisualItem(children[i], name);
            if (found)
            return found;
        }
            return null;
        }
            function removeEntry(rowIndex) {
            const entry = entries[rowIndex];
            if (!entry || entry.tag === 1 || entry.tag === 4 || entry.tag === 32)
            return;
            if (entry.tag === 16 && hasNamed) {
            localError = qsTr("Named entries require the mask.");
            return;
        }
            const list = cloneEntries(entries);
            list.splice(rowIndex, 1);
            entries = list;
            localError = "";
            saveActive();
            // REQ-A11Y-017: the removed row owned the keyboard focus; move it to the
            // neighbouring row (the next one, or the previous at the end), then to
            // the stable ID field when the list becomes empty.
            Qt.callLater(() => {
            if (!visible)
            return;
            const neighbour = entries.length ? Math.min(rowIndex, entries.length - 1) : -1;
            const target = neighbour >= 0 ? findVisualItem(editor.contentItem, "aclBit" + neighbour + "-4") :
            null;
            if (target && target.visible && target.enabled)
            target.forceActiveFocus();
            else {
            newIdField.forceActiveFocus();
            if (!newIdField.activeFocus)
            closeButton.forceActiveFocus();
        }
        });
        }
            function createDefault() {
            if (!defaultSupported || defaultDraft.length)
            return;
            const source = accessDraft.length ? accessDraft : baseFromMode();
            const base = source.filter(entry => entry.tag === 1 || entry.tag === 4 || entry.tag
            === 32);
            defaultDraft = sorted(cloneEntries(base));
            switchKind("default");
            entries = cloneEntries(defaultDraft);
        }
            function removeDefault() {
            if (!isDefault || !defaultDraft.length)
            return;
            entries = [];
            localError = "";
            Qt.callLater(() => {
            if (visible)
            closeButton.forceActiveFocus();
        });
            applying = true;
            metadata.applyAcl("[]", true);
            if (!metadata.aclSaving) {
            applying = false;
            if (metadata.aclError.length)
            localError = metadata.aclError;
        }
        }
            function apply() {
            if (!canApply)
            return;
            applying = true;
            localError = "";
            confirmRemove = false;
            metadata.applyAcl(JSON.stringify(entries), isDefault);
            if (!metadata.aclSaving) {
            applying = false;
            if (metadata.aclError.length)
            localError = metadata.aclError;
        }
        }

            onOpened: {
            load();
            if (hostDialog) {
            hostDialog.header.opacity = 0;
            hostDialog.footer.opacity = 0;
            hostDialog.contentItem.opacity = 0;
            hostDialog.background.opacity = 0;
        }
            closeButton.forceActiveFocus();
        }
            onAboutToHide: newIdPaste.invalidateScope()
            onRejected: {
            if (editor.metadata.aclSaving && !editor.metadata.stoppingSave)
            editor.metadata.cancelSave();
        }
            onClosed: {
            newIdPaste.invalidateScope();
            applying = false;
            confirmRemove = false;
            if (hostDialog) {
            hostDialog.header.opacity = 1;
            hostDialog.footer.opacity = 1;
            hostDialog.contentItem.opacity = 1;
            hostDialog.background.opacity = 1;
        }
            if (returnFocusItem)
            returnFocusItem.forceActiveFocus();
        }

            objectName: "aclEditorDialog"
            parent: Overlay.overlay
            anchors.centerIn: parent
            width: Math.min(760, parent ? parent.width - 32 : 760)
            height: Math.min(650, parent ? parent.height - 32 : 650)
            padding: Theme.spaceL
            modal: true
            // REQ-KBD-068: Escape closes every ordinary dialog state; only a required
            // confirmation may block dismissal, never a plain applying state.
            closePolicy: Popup.CloseOnEscape
            font.family: Theme.fontFamily

            title: qsTr("Edit ACL")
            header: Column {
            Label {
            text: editor.title
            color: Theme.mOnSurface
            font.family: Theme.fontFamily
            font.pixelSize: Theme.fontHeadline
            padding: Theme.spaceL
            bottomPadding: Theme.spaceS
        }
            Loader {
            width: parent.width
            active: editor.visible && !!editor.progressComponent
            sourceComponent: editor.progressComponent
        }
        }
            background: Rectangle {
            color: Theme.surfaceContainerHigh
            radius: Theme.radiusDialog
            border.width: 1
            border.color: Theme.outline
        }

            contentItem: ColumnLayout {
            spacing: editor.shortForm ? Theme.spaceXS : Theme.spaceM

            RowLayout {
            Layout.fillWidth: true
            spacing: Theme.spaceS
            ToolbarButton {
            onClicked: editor.switchKind("access")
            objectName: "aclAccessTab"
            text: qsTr("Access")
            checkable: true
            checked: !editor.isDefault
            compact: true
        }
            ToolbarButton {
            onClicked: editor.switchKind("default")
            objectName: "aclDefaultTab"
            text: qsTr("Default")
            checkable: true
            checked: editor.isDefault
            compact: true
            enabled: editor.defaultSupported
        }
            Label {
            Layout.fillWidth: true
            Layout.minimumWidth: 0
            horizontalAlignment: Text.AlignRight
            wrapMode: Text.Wrap
            visible: editor.isDefault
            text: qsTr("Applies only to newly created items.")
            color: Theme.mOnSurfaceVariant
            font.pixelSize: Theme.fontNormal
        }
        }
            Label {
            Layout.fillWidth: true
            visible: !editor.metadata.aclAvailable
            text: qsTr("ACL editing is not available for this object.")
            color: Theme.mOnSurfaceVariant
            wrapMode: Text.Wrap
        }
            Label {
            Layout.fillWidth: true
            visible: editor.isDefault && !editor.hasDefault && !editor.entries.length
            text: qsTr("No default ACL is set for this folder.")
            color: Theme.mOnSurfaceVariant
            wrapMode: Text.Wrap
        }
            RowLayout {
            Layout.fillWidth: true
            spacing: Theme.spaceS
            visible: editor.isDefault && !editor.hasDefault && !editor.entries.length
            ToolbarButton {
            onClicked: editor.createDefault()
            objectName: "aclCreateDefaultButton"
            text: qsTr("Create default ACL")
            symbol: "add"
        }
        }
            Label {
            Layout.fillWidth: true
            text: qsTr("The mask limits named users and all group entries. It does not limit the owner or others. Named entries require a mask.")
            color: Theme.mOnSurfaceVariant
            font.pixelSize: Theme.fontNormal
            wrapMode: Text.Wrap
        }

            ScrollView {
            id: aclScroll
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            ScrollBar.vertical.policy: ScrollBar.AsNeeded
            contentWidth: availableWidth
            ColumnLayout {
                FormFocus { viewport: aclScroll.contentItem }
            width: parent.width
            spacing: Theme.spaceXS
            RowLayout {
            Layout.fillWidth: true
            spacing: Theme.spaceS
            Label {
            Layout.preferredWidth: editor.entryWidth
            text: qsTr("Entry")
            color: Theme.mOnSurfaceVariant
            font.pixelSize: Theme.fontNormal
        }
            Label {
            Layout.preferredWidth: Theme.scaled(44)
            text: qsTr("R")
            Accessible.name: qsTr("Read")
            Accessible.role: Accessible.StaticText
            color: Theme.mOnSurfaceVariant
            font.pixelSize: Theme.fontNormal
            horizontalAlignment: Text.AlignHCenter
            verticalAlignment: Text.AlignVCenter
            wrapMode: Text.Wrap
        }
            Label {
            Layout.preferredWidth: Theme.scaled(44)
            text: qsTr("W")
            Accessible.name: qsTr("Write")
            Accessible.role: Accessible.StaticText
            color: Theme.mOnSurfaceVariant
            font.pixelSize: Theme.fontNormal
            horizontalAlignment: Text.AlignHCenter
            verticalAlignment: Text.AlignVCenter
            wrapMode: Text.Wrap
        }
            Label {
            Layout.preferredWidth: Theme.scaled(44)
            text: qsTr("X")
            Accessible.name: qsTr("Execute")
            Accessible.role: Accessible.StaticText
            color: Theme.mOnSurfaceVariant
            font.pixelSize: Theme.fontNormal
            horizontalAlignment: Text.AlignHCenter
            verticalAlignment: Text.AlignVCenter
            wrapMode: Text.Wrap
        }
            Label {
            Layout.fillWidth: true
            Layout.minimumWidth: 0
            wrapMode: Text.Wrap
            text: qsTr("Effective")
            color: Theme.mOnSurfaceVariant
            font.pixelSize: Theme.fontNormal
        }
            Item {
            Layout.preferredWidth: Theme.scaled(Theme.rowHeights[2])
        }
        }
            Repeater {
            model: editor.entries
            delegate: Rectangle {
            id: row
            required property var modelData
            required property int index
            readonly property bool named: modelData.tag === 2 || modelData.tag === 8
            readonly property bool removable: named || modelData.tag === 16
            Layout.fillWidth: true
            implicitHeight: Math.max(Theme.scaled(Theme.rowHeights[3]), entryLabel.implicitHeight, effectiveLabel.implicitHeight + Theme.spaceXS)
            color: modelData.tag === 16 ? Theme.surfaceContainer : "transparent"
            radius: Theme.radiusSmall
            RowLayout {
            anchors.fill: parent
            spacing: Theme.spaceS
            Label {
            id: entryLabel
            Layout.preferredWidth: editor.entryWidth
            text: editor.rowLabel(modelData)
            color: Theme.mOnSurface
            font.pixelSize: Theme.fontNormal
            wrapMode: Text.Wrap
            Accessible.role: Accessible.StaticText
        }
            AclBit {
            onToggled: editor.setBit(index, 4, checked)
            objectName: "aclBit" + row.index + "-4"
            rowLabel: editor.rowLabel(modelData)
            bitName: qsTr("read")
            value: 4
            checked: (modelData.permissions & 4) !== 0
        }
            AclBit {
            onToggled: editor.setBit(index, 2, checked)
            objectName: "aclBit" + row.index + "-2"
            rowLabel: editor.rowLabel(modelData)
            bitName: qsTr("write")
            value: 2
            checked: (modelData.permissions & 2) !== 0
        }
            AclBit {
            onToggled: editor.setBit(index, 1, checked)
            objectName: "aclBit" + row.index + "-1"
            rowLabel: editor.rowLabel(modelData)
            bitName: qsTr("execute")
            value: 1
            checked: (modelData.permissions & 1) !== 0
        }
            Label {
            id: effectiveLabel
            Layout.fillWidth: true
            Layout.minimumWidth: 0
            wrapMode: Text.Wrap
            text: editor.permissionText(editor.effective(modelData)) + " · " +
                  editor.permissionWords(editor.effective(modelData))
            color: Theme.mOnSurfaceVariant
            font.pixelSize: Theme.fontNormal
            Accessible.role: Accessible.StaticText
            //: %1 is the effective permissions in rwx form.
            Accessible.name: qsTr("Effective permissions: %1").arg(text)
        }
            ToolbarButton {
            onClicked: editor.removeEntry(row.index)
            visible: row.removable
            enabled: row.removable && !editor.applying
            compact: true
            symbol: "close"
            text: qsTr("Remove")
            objectName: "aclRemove" + row.index
            //: %1 is the ACL row label, such as a user or group.
            Accessible.name: qsTr("Remove %1").arg(editor.rowLabel(modelData))
        }
            Item {
            visible: !row.removable
            Layout.preferredWidth: Theme.scaled(Theme.rowHeights[2])
        }
        }
        }
        }
        }
        }

            RowLayout {
            Layout.fillWidth: true
            spacing: Theme.spaceS
            Label {
            Layout.fillWidth: true
            text: qsTr("Add named entry (numeric UID/GID)")
            color: Theme.mOnSurfaceVariant
            font.pixelSize: Theme.fontNormal
            wrapMode: Text.Wrap
        }
            TextField {
            id: newIdField
            onTextChanged: editor.newId = text
            ContextMenu.menu: TextPasteMenu {
            editor: newIdField
            policy: newIdPaste
        }
            Layout.preferredWidth: Theme.scaled(120)
            implicitHeight: Theme.scaled(Theme.rowHeights[3])
            objectName: "aclNewId"
            text: editor.newId
            placeholderText: qsTr("ID")
            placeholderTextColor: Theme.mOnSurfaceVariant
            color: Theme.mOnSurface
            selectionColor: Theme.primaryContainer
            selectedTextColor: Theme.onPrimaryContainer
            font.family: Theme.fontFamily
            font.pixelSize: Theme.fontNormal
            leftPadding: Theme.spaceS
            rightPadding: Theme.spaceS
            topPadding: Theme.spaceXS
            bottomPadding: Theme.spaceXS
            Accessible.name: qsTr("Numeric user or group ID")
            background: Rectangle {
            color: Theme.surfaceContainer
            border.width: newIdField.activeFocus ? Theme.focusStrokeWidth : 1
            border.color: newIdField.activeFocus ? Theme.focusRingColor : Theme.outline
            radius: Theme.radiusSmall
        }
        }
        }
            TextPasteStatus {
            objectName: "aclPasteStatus"
            policy: newIdPaste
        }
            Flow {
            Layout.fillWidth: true
            spacing: Theme.spaceS
            ToolbarButton {
            onClicked: editor.addNamed(2)
            objectName: "aclAddUser"
            text: qsTr("Add user")
            symbol: "person_add"
            compact: editor.shortForm
        }
            ToolbarButton {
            onClicked: editor.addNamed(8)
            objectName: "aclAddGroup"
            text: qsTr("Add group")
            symbol: "group_add"
            compact: editor.shortForm
        }
            ToolbarButton {
            onClicked: editor.removeDefault()
            objectName: "aclRemoveDefault"
            visible: editor.isDefault && editor.hasDefault
            text: qsTr("Remove default ACL")
            symbol: "delete"
            destructive: true
            compact: editor.shortForm
        }
        }
            CopyableMessage {
            Layout.fillWidth: true
            visible: editor.localError.length > 0
            text: editor.localError
            color: Theme.error
            wrapMode: Text.Wrap
            Accessible.role: Accessible.AlertMessage
        }
            RowLayout {
            Layout.fillWidth: true
            spacing: Theme.spaceS
            DialogActionButton {
            id: closeButton
            onClicked: editor.metadata.aclSaving ? editor.metadata.cancelSave() : editor.close()
            enabled: !editor.metadata.stoppingSave
            objectName: "aclCancelButton"
            text: qsTr("Cancel")
            compact: !editor.metadata.aclSaving
        }
            Item {
            Layout.fillWidth: true
        }
            DialogActionButton {
            onClicked: editor.apply()
            objectName: "aclApplyButton"
            text: editor.applying ? qsTr("Applying…") : qsTr("Apply")
            symbol: "check"
            compact: false
            enabled: editor.canApply
        }
        }
        }
            // REQ-UX-023: the numeric user/group ID field uses the product-owned bounded
            // async clipboard policy.
            FilenamePastePolicy {
            id: newIdPaste
            target: newIdField
            plainText: true
            blocked: editor.applying || metadata.aclSaving
        }

            Connections {
            function onAclSavingChanged() {
            if (!editor.applying || editor.metadata.aclSaving)
            return;
            editor.applying = false;
            if (editor.metadata.aclError.length)
            editor.localError = editor.metadata.aclError;
            else
            editor.close();
        }
            target: editor.metadata
        }

            component AclBit: CheckBox {
            id: bit
            property string rowLabel: ""
            property string bitName: ""
            property int value: 0
            text: ""
            padding: 0
            spacing: 0
            implicitWidth: Math.max(Theme.scaled(Theme.touchTargetSize + 12), Theme.scaled(
            Theme.rowHeights[2] + 12))
            implicitHeight: Math.max(Theme.touchTargetSize, Theme.scaled(Theme.touchTargetSize),
            Theme.scaled(Theme.rowHeights[2]))
            activeFocusOnTab: true
            Accessible.role: Accessible.CheckBox
            Accessible.name: rowLabel + ": " + bitName
            indicator: Rectangle {
            x: (bit.width - width) / 2
            y: (bit.height - height) / 2
            implicitWidth: Math.max(Theme.touchTargetSize, Theme.scaled(Theme.touchTargetSize),
            Theme.scaled(Theme.rowHeights[2]))
            implicitHeight: Math.max(Theme.touchTargetSize, Theme.scaled(Theme.touchTargetSize),
            Theme.scaled(Theme.rowHeights[2]))
            radius: Theme.radiusSmall
            color: bit.checked ? Theme.primaryContainer : Theme.surfaceContainer
            border.width: bit.activeFocus || bit.hovered ? Theme.focusStrokeWidth : 0
            border.color: bit.activeFocus ? Theme.focusRingColor : Theme.primary
            Label {
            anchors.centerIn: parent
            text: bit.checked ? "✓" : ""
            color: Theme.onPrimaryContainer
        }
        }
            contentItem: Item {}
        }
        }
