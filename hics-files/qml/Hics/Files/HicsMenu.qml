pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQml.Models
import Hics.Blobs
import Hics.Native
import Hics.Files 1.0

// HICS-styled menu for the file manager.
//
// The menu plate is a blob membrane (HicsBlob) so it follows the same SDF surface
// language as the rest of the shell; the item list stays a real `Menu` so keyboard
// navigation, `MenuSeparator` and Accessible roles keep working unchanged.
//
// Motion: opening uses passport M03 (FastEffects opacity + a short spatial grow from
// the anchor), closing uses M03 effects only. Under reduced motion the duration is 0
// and the menu appears at its final geometry (VIS-171/174/181): the semantic state and
// focus never wait for the animation.
MenuControl {
    id: control
    // Qt creates this delegate for native submenu entries as well as Actions.
    property string actionId: ""
    readonly property bool chainOpen: {
        if (visible)
            return true;
        for (let index = 0; index < count; ++index) {
            const child = menuAt(index);
            if (child && child.chainOpen)
                return true;
        }
        return false;
    }

    // Initialise only a fresh hidden→open cycle. Reopening during exit must
    // retain the current frame; Qt cancels that exit before aboutToShow.
    // Qt restores opacity/scale after closed, so initialise here, not in closed.
    property bool _motionCycleActive: false
    property bool _freshMotionEnter: false
    property bool pageMode: false
    property var pageParentMenu: null
    property var pageSourceItem: null
    property var guardParentMenu: null
    property var guardChildMenu: null
    property var guardSourceItem: null
    property var guardHover: []
    property bool guardRestorePending: false
    property var guardPointer: null

    /// Import the metadata every menu delegate actually exposes.
    ///
    /// A probe outside the QML engine holds this menu as a plain QObject; it cannot reach
    /// the delegates' private types (a Qt Quick Controls `MenuItem` is not a `QAction`).
    /// `menuEntries` is therefore the one place that names them, and `pick` acts on the
    /// same list, so what a probe reads is exactly what a click reaches (REQ-VIEW-050).
    readonly property var menuEntries: {
        const entries = [];
        for (let index = 0; index < count; ++index) {
            const item = itemAt(index);
            if (!item)
                continue;
            // A separator has no text and no action of its own; it is not an entry a user
            // can pick, and the templates expose no `isSeparator` on the delegate.
            if (!String(item.text || "").length)
                continue;
            // The mode entries of the View switcher carry a `viewMode-<id>` objectName. It
            // is a stable identity, so a probe names a mode rather than a translated
            // label; `MenuItem` has no spare property to hold one (REQ-I18N).
            const name = String(item.objectName || "");
            entries.push({
                             text: String(item.text),
                             enabled: !!item.enabled,
                             mode: name.indexOf("viewMode-") === 0 ? name.slice("viewMode-".length) :
                                                                     ""
                         });
        }
        return entries;
    }
    function parentMenu() {
        if (!parent || parent.subMenu !== control || !parent.menu)
            return null;
        return parent.menu;
    }
    function guardEntry(item) {
        for (let index = 0; index < guardHover.length; ++index)
            if (guardHover[index][0] === item)
                return index;
        return -1;
    }
    function beginGuard(child, source) {
        guardChildMenu = child;
        guardSourceItem = source;
        guardRestorePending = false;
        const sourceIndex = guardEntry(source);
        if (sourceIndex >= 0) {
            const entry = guardHover[sourceIndex];
            if (entry[0])
                entry[0].hoverEnabled = entry[1];
            guardHover.splice(sourceIndex, 1);
        }
        for (let index = 0; index < count; ++index) {
            const item = itemAt(index);
            if (!item || item === source || item.hoverEnabled === undefined)
                continue;
            if (item.hoverEnabled && guardEntry(item) < 0) {
                guardHover.push([item, item.hoverEnabled]);
                item.hoverEnabled = false;
            }
        }
    }
    function restoreGuardHover() {
        for (const entry of guardHover) {
            if (entry[0])
                entry[0].hoverEnabled = entry[1];
        }
        guardHover = [];
        guardRestorePending = false;
    }
    function endGuard() {
        if (!guardChildMenu && guardHover.length === 0)
            return;
        guardChildMenu = null;
        guardSourceItem = null;
        guardRestorePending = guardHover.length > 0;
    }
    function corridorContains(point) {
        const child = guardChildMenu;
        const source = guardSourceItem;
        if (!child || !source || !child.background)
            return false;
        const s0 = source.mapToItem(null, 0, 0);
        const s1 = source.mapToItem(null, source.width, source.height);
        const s = {
            left: s0.x,
            top: s0.y,
            right: s1.x,
            bottom: s1.y
        };
        s.centerX = (s.left + s.right) / 2;
        s.centerY = (s.top + s.bottom) / 2;
        const c0 = child.background.mapToItem(null, 0, 0);
        const c1 = child.background.mapToItem(null, child.background.width,
                                              child.background.height);
        const c = {
            left: c0.x,
            top: c0.y,
            right: c1.x,
            bottom: c1.y
        };
        c.centerX = (c.left + c.right) / 2;
        c.centerY = (c.top + c.bottom) / 2;
        if ((point.x >= s.left && point.x <= s.right && point.y >= s.top && point.y <= s.bottom) || (
                    point.x >= c.left && point.x <= c.right && point.y >= c.top && point.y
                    <= c.bottom))
            return true;
        const childLeft = c.centerX < s.centerX;
        const childX = childLeft ? c.right : c.left;
        const polygon = [
                  {
                      x: s.centerX,
                      y: s.centerY
                  },
                  {
                      x: childX,
                      y: c.top
                  },
                  {
                      x: childX,
                      y: c.bottom
                  }
              ];
        let sign = 0;
        for (let index = 0; index < polygon.length; ++index) {
            const a = polygon[index];
            const b = polygon[(index + 1) % polygon.length];
            const cross = (b.x - a.x) * (point.y - a.y) - (b.y - a.y) * (point.x - a.x);
            if (Math.abs(cross) < 0.001)
                continue;
            const next = cross > 0 ? 1 : -1;
            if (!sign)
                sign = next;
            else if (sign !== next)
                return false;
        }
        return true;
    }
    function updateGuard(point) {
        const moved = !guardPointer || Math.abs(point.x - guardPointer.x) > 0.25 || Math.abs(
                  point.y - guardPointer.y) > 0.25;
        guardPointer = point;
        if (guardChildMenu && guardSourceItem) {
            if (!corridorContains(point))
                endGuard();
            return;
        }
        if (guardRestorePending && moved)
            restoreGuardHover();
    }
    function armChildCascades() {
        for (let index = 0; index < count; ++index) {
            const item = itemAt(index);
            if (item && item.subMenu)
                item.subMenu.cascade = true;
        }
    }
    function enterPage(menu) {
        pageParentMenu = menu;
        pageSourceItem = parent;
        pageMode = true;
        menu.opacity = 0;
        if (menu.contentItem)
            menu.contentItem.visible = false;
        menu.beginGuard(control, parent);
        cascade = false;
        armChildCascades();
        let hasBack = false;
        for (let index = 0; index < count; ++index) {
            const item = itemAt(index);
            if (item && item.objectName === "menuPageBack")
                hasBack = true;
        }
        if (!hasBack) {
            const back = pageBackComponent.createObject(contentItem);
            if (back)
                insertItem(Math.min(1, count), back);
        }
    }
    function leavePage() {
        if (!pageMode)
            return;
        const menu = pageParentMenu;
        const source = pageSourceItem;
        pageMode = false;
        pageParentMenu = null;
        pageSourceItem = null;
        if (!menu)
            return;
        cascade = true;
        menu.opacity = 1;
        if (menu.contentItem)
            menu.contentItem.visible = true;
        for (let index = count - 1; index >= 0; --index) {
            const item = itemAt(index);
            if (item && item.objectName === "menuPageBack") {
                removeItem(item);
                item.destroy();
            }
        }
        menu.endGuard();
    }

    // MenuControl retains native Menu semantics; supply the style's ordinary
    // scrolling viewport explicitly because its base is the Menu template.
    function matches(entry) {
        if (!searchText.length)
            return true;
        if (!entry || !entry.text)
            return false;
        const text = entry.text + " " + (entry.searchKeywords || "");
        return text.toLocaleLowerCase().includes(searchText.toLocaleLowerCase());
    }
    /// Whether an enabled entry carries the mode `wanted`.
    function hasMode(wanted) {
        const id = wanted === undefined || wanted === null ? "" : String(wanted);
        if (!id.length)
            return false;
        const entries = menuEntries;
        for (let index = 0; index < entries.length; ++index)
            if (entries[index].enabled && entries[index].mode === id)
                return true;
        return false;
    }
    /// Press the first enabled entry whose mode is `wanted` (or, failing that, whose text
    /// is exactly `wanted`), exactly as a click does.
    ///
    /// `accessiblePressAction()` is the button's own accessible press: it emits
    /// `clicked`, and `MenuItem` forwards that to its `onTriggered` handler, so the entry
    /// runs the same product code a pointer press runs.
    function pick(wanted) {
        // A C++ caller reaches this through the meta-object, where the argument arrives as
        // a QVariant; normalise it instead of comparing a variant to a string.
        const wantedText = wanted === undefined || wanted === null ? "" : String(wanted);
        if (!wantedText.length)
            return false;
        for (let pass = 0; pass < 2; ++pass) {
            for (let index = 0; index < count; ++index) {
                const item = itemAt(index);
                if (!item || !item.enabled || !String(item.text || "").length)
                    continue;
                const name = String(item.objectName || "");
                const itemMode = name.indexOf("viewMode-") === 0 ? name.slice("viewMode-".length) :
                                                                   "";


                const matches = pass === 0 ? itemMode === wantedText : String(item.text)
                                             === wantedText;


                if (!matches)
                    continue;
                item.accessiblePressAction();
                return true;
            }
        }
        return false;
    }
    // A ListView focus change can synchronously update the menu highlight.
    // Read the final menu index after Qt finishes routing the focus event.
    function syncHighlight(): void {
        if (menuList.currentIndex !== currentIndex)
            menuList.currentIndex = currentIndex;
    }
    onCurrentIndexChanged: Qt.callLater(syncHighlight)
    onSearchTextChanged: {
        if (!opened)
            return;
        for (let i = 0; i < count; ++i) {
            const entry = itemAt(i);
            if (entry && entry.text && entry.enabled && matches(entry)) {
                currentIndex = i;
                entry.forceActiveFocus(Qt.TabFocusReason);
                return;
            }
        }
        currentIndex = -1;
        contentItem.forceActiveFocus(Qt.TabFocusReason);
    }
    onAboutToShow: {
        _freshMotionEnter = !_motionCycleActive;
        if (_freshMotionEnter) {
            opacity = Motion.reduced ? 1.0 : 0.0;
            // Qt caches the resting scale for window-edge positioning immediately
            // after aboutToShow. Cache final geometry, not the animation's 0.96.
            scale = 1.0;
            _motionCycleActive = true;
        }
    }
    onOpened: {
        Qt.callLater(syncHighlight);
        const menu = parentMenu();
        if (!menu || !menu.background || !Overlay.overlay)
            return;
        const overlay = Overlay.overlay;
        const plate = menu.background.mapToItem(overlay, 0, 0);
        const overlap = menu.overlap !== undefined ? menu.overlap : 0;
        const left = plate.x;
        const right = overlay.width - plate.x - menu.width;
        if (left >= width - overlap || right >= width - overlap) {
            if (parent.hovered) {
                guardParentMenu = menu;
                menu.beginGuard(control, parent);
            }
            return;
        }
        enterPage(menu);
        Qt.callLater(() => {
            if (!pageMode)
                return;
            const item = itemAt(currentIndex >= 0 ? currentIndex : 0);
            if (item)
                item.forceActiveFocus(Qt.PopupFocusReason);
        });
    }
    onClosed: {
        _motionCycleActive = false;
        if (guardParentMenu) {
            const menu = guardParentMenu;
            guardParentMenu = null;
            menu.endGuard();
        }
        restoreGuardHover();
        leavePage();
    }

    // Replacing a style background removes its implicit size. Measure menu items
    // explicitly so the membrane cannot collapse to a two-pixel, invisible menu.
    implicitWidth: {
        let widest = Theme.space2XL * 8;
        for (let index = 0; index < count; ++index) {
            const item = itemAt(index);
            if (item)
                widest = Math.max(widest, item.implicitWidth + leftPadding + rightPadding);
        }
        const overlay = Overlay.overlay;
        return Math.min(widest, overlay ? Math.max(0, overlay.width - Theme.spaceL) : widest);
    }
    implicitHeight: implicitContentHeight + topPadding + bottomPadding
    height: Math.min(implicitHeight, Overlay.overlay ? Math.max(0, Overlay.overlay.height
                                                                - Theme.spaceL) : implicitHeight)
    margins: Theme.spaceS
    overlap: 1
    delegate: MenuOption {
        actionId: subMenu ? subMenu.actionId : ""
        objectName: subMenu ? subMenu.objectName.replace(/Menu$/, "") + "Action" : ""
        symbol: subMenu ? "tune" : ""
    }
    topPadding: padding + (searchText.length ? queryLabel.implicitHeight + Theme.spaceS : 0)
    contentItem: ListView {
        id: menuList
        ToolTip.text: hint.row && !hint.row.enabled && (hint.row.disabledReason
                                                        || hint.row.Accessible.description) || ""
        ToolTip.visible: control.visible && hint.hovered && ToolTip.text.length > 0
        implicitHeight: contentHeight
        model: control.contentModel
        currentIndex: -1
        clip: true
        interactive: contentHeight + control.topPadding + control.bottomPadding > control.height
        ScrollIndicator.vertical: ScrollIndicator {}
        HoverHandler {
            id: hint
            readonly property var row: hovered ? menuList.itemAt(point.position.x
                                                                 + menuList.contentX,
                                                                 point.position.y
                                                                 + menuList.contentY) : null
            blocking: false
        }
        HoverHandler {
            id: cascadeCorridor
            onPointChanged: control.updateGuard(menuList.mapToItem(null, point.position))
            blocking: false
        }
        // Keep wheel input inside a constrained popup, including over menu items.
        WheelHandler {
            onWheel: event => {
                const delta = event.pixelDelta.y || event.angleDelta.y * Theme.space4XL / 120;
                if (!delta)
                    return;
                menuList.cancelFlick();
                const top = menuList.originY;
                const bottom = top + Math.max(0, menuList.contentHeight - menuList.height);
                menuList.contentY = Math.max(top, Math.min(bottom, menuList.contentY - delta));
                event.accepted = true;
            }
            target: null
            enabled: menuList.interactive
        }
        Label {
            id: queryLabel
            parent: control.background
            x: control.leftPadding
            y: control.padding
            width: control.availableWidth
            text: control.searchText
            textFormat: Text.PlainText
            elide: Text.ElideLeft
            visible: text.length > 0
            color: Theme.primary
            font.family: Theme.fontFamily
        }
        Instantiator {
            model: control.searchText.length ? control.count : 0
            delegate: QtObject {
                id: matchState
                required property int index
                readonly property var entry: control.itemAt(index)
                readonly property bool hidden: !!entry && !control.matches(entry)
                readonly property Binding hide: Binding {
                    target: matchState.entry
                    property: "visible"
                    value: false
                    when: matchState.hidden
                }
                readonly property Binding collapse: Binding {
                    target: matchState.entry
                    property: "height"
                    value: 0
                    when: matchState.hidden
                }
            }
        }
    }
    padding: Theme.spaceM
    font.family: Theme.fontFamily
    font.pointSize: Theme.menuTextPointSize
    font.variableAxes: ({
                            "opsz": Theme.menuTextPointSize
                        })
    palette.window: Theme.surfaceContainerHigh
    palette.windowText: Theme.mOnSurface
    palette.text: Theme.mOnSurface
    palette.highlight: Theme.primaryContainer
    palette.highlightedText: Theme.mOnPrimaryContainer

    // Popup chrome: the plate grows from the pointer/target corner.
    transformOrigin: Item.TopLeft

    // Omit from: native Popup transitions sample the current value on retarget.
    enter: Transition {
        SequentialAnimation {
            ScriptAction {
                script: {
                    // Runs after Qt's positioner has captured the final scale. A reopen
                    // during exit keeps its current frame and never resets to 0.96.
                    if (control._freshMotionEnter)
                        control.scale = Motion.reduced ? 1.0 : 0.96;
                }
            }
            ParallelAnimation {
                NumberAnimation {
                    property: "opacity"
                    to: 1.0
                    duration: Motion.popupEffectsDuration
                    easing.type: Easing.BezierSpline
                    easing.bezierCurve: Motion.popupEffectsCurve
                }
                NumberAnimation {
                    property: "scale"
                    to: 1.0
                    duration: Motion.popupSpatialDuration
                    easing.type: Easing.BezierSpline
                    easing.bezierCurve: Motion.popupSpatialCurve
                }
            }
        }
    }
    property bool modalHandoff: false
    exit: modalHandoff ? null : exitMotion
    readonly property Transition exitMotion: Transition {
        // Closing never waits for the spatial part: only the fade (VIS-172).
        NumberAnimation {
            property: "opacity"
            to: 0.0
            duration: Motion.popupEffectsDuration
            easing.type: Easing.BezierSpline
            easing.bezierCurve: Motion.popupEffectsCurve
        }
    }

    background: Item {
        HicsBlob {
            id: plate
            anchors.fill: parent
            color: Theme.surfaceContainerHigh
            // A menu plate is a single shape: no fillet is needed between children.
            smoothing: Theme.reducedMotion ? 6 : 16
            shadowSize: 16
            shadowOffset: 4
            membraneOpacity: control.opacity
        }
        BlobShape {
            visible: plate.shaderAvailable
            group: plate.group
            anchors.fill: parent
            radius: Theme.blobLargeRadius
        }
        Rectangle {
            objectName: "menuRoundedFallback"
            anchors.fill: parent
            visible: !plate.shaderAvailable
            radius: Theme.blobLargeRadius
            color: Theme.surfaceContainerHigh
            antialiasing: true
        }
        Rectangle {
            anchors.fill: parent
            radius: Theme.blobLargeRadius
            color: "transparent"
            border.width: 1
            border.color: Theme.outline
        }
    }
    Component {
        id: pageBackComponent
        MenuOption {
            onTriggered: control.close()
            Keys.onReturnPressed: event => {
                event.accepted = true;
                control.close();
            }
            Keys.onEnterPressed: event => {
                event.accepted = true;
                control.close();
            }
            Keys.onSpacePressed: event => {
                event.accepted = true;
                control.close();
            }
            objectName: "menuPageBack"
            text: qsTr("Back")
            symbol: "arrow_back"
            MouseArea {
                onClicked: control.close()
                anchors.fill: parent
                acceptedButtons: Qt.LeftButton
                hoverEnabled: false
            }
        }
    }
}
