pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls as Controls
import Hics.Motion 1.0

Item {
    id: blob
    required property rect anchor
    readonly property string targetKey: route.target.key
    readonly property rect activeAnchor: route.target.key.length ? route.target.rect : anchor
    signal commandRequested(string key, string command)
    QtObject {
        id: route
        property var target: ({key: "", rect: Qt.rect(0, 0, 0, 0)})
        property var token: ({})
        property var previous: null
        property real previousProgress: 0
    }

    // The controller supplies an ordered snapshot before and after the
    // synchronous model change. It alone decides whether to move focus.
    MotionFocusRoute { id: actionRoute; scope: slot }
    signal actionFocusRequested(string key, Item control)
    function updateActions(snapshot: var, change: var): void {
        const window = blob.Window.window
        const current = window?.activeFocusItem
        const source = route.target
        const before = current && expanded ? snapshot() : []
        const focused = before.find(action => action.control?.activeFocus)
        const bookmark = focused ? actionRoute.remember(before, focused.key) : null
        change()
        if (!bookmark || !expanded || source !== route.target || window !== blob.Window.window)
            return
        const focus = window.activeFocusItem
        if (focus && focus !== current && focus !== window.contentItem)
            return
        const next = actionRoute.resolve(bookmark, snapshot())
        if (!next)
            return
        if (!next.control.activeFocus)
            actionFocusRequested(next.key, next.control)
        Qt.callLater(viewport.revealFocus)
    }

    // All three points are in this child's coordinates. The apex stays
    // fixed at the last sample over the parent action, even across rows.
    function towardSubmenu(origin: point, previous: point, sample: point): bool {
        if (!expanded || needsDialog || bodyRect.width <= 0 || bodyRect.height <= 0)
            return false
        const horizontal = !vertical
        const edge = actualEdge === Qt.RightEdge ? bodyRect.left
                   : actualEdge === Qt.LeftEdge ? bodyRect.right
                   : actualEdge === Qt.BottomEdge ? bodyRect.top : bodyRect.bottom
        const start = horizontal ? origin.x : origin.y
        const now = horizontal ? sample.x : sample.y
        const prior = horizontal ? previous.x : previous.y
        if (edge === start || (now - prior) * (edge - start) <= 0)
            return false
        const t = (now - start) / (edge - start)
        const cross = horizontal ? origin.y : origin.x
        const value = horizontal ? sample.y : sample.x
        const low = horizontal ? bodyRect.top : bodyRect.left
        const high = horizontal ? bodyRect.bottom : bodyRect.right
        return t > 0 && t <= 1 && value >= cross + t * (low - cross)
                && value <= cross + t * (high - cross)
    }
    signal submenuEnterRequested()
    function submenuKey(key: int, inside: bool): bool {
        const rtl = layoutDirection === Qt.RightToLeft
        if (!inside && key === (rtl ? Qt.Key_Left : Qt.Key_Right)) {
            submenuEnterRequested()
            return true
        }
        if (inside && expanded && (key === Qt.Key_Escape
                || key === (rtl ? Qt.Key_Right : Qt.Key_Left))) {
            dismissRequested()
            return true
        }
        return false
    }

    function beginCommand(): var {
        return expanded && enabled && targetKey.length ? route.token : null
    }
    function invoke(ticket: var, command: string): bool {
        if (!ticket || ticket !== beginCommand() || !command.length)
            return false
        const destination = route.target.key
        route.token = ({})
        commandRequested(destination, command)
        return true
    }
    // Model identity includes its generation. Late removal notifications
    // must not dismiss a different menu or revive a pressed command.
    function detach(key: string): bool {
        if (!key.length || key !== route.target.key)
            return false
        clearTarget()
        return true
    }
    function replaceLostTarget(key: string, replacement: string, rect: rect): bool {
        if (!key.length || key !== route.target.key)
            return false
        if (!expanded || replacement === key) {
            clearTarget()
            return false
        }
        return attach(replacement, rect)
    }
    function clearTarget(): void {
        route.token = ({})
        route.target = ({key: "", rect: Qt.rect(0, 0, 0, 0)})
        if (expanded && !route.target.key.length)
            dismissRequested()
    }
    function attach(key: string, rect: rect): bool {
        if (!key.length || !isFinite(rect.x) || !isFinite(rect.y)
                || !isFinite(rect.width) || !isFinite(rect.height)
                || rect.width <= 0 || rect.height <= 0) {
            clearTarget()
            return false
        }
        const changed = key !== route.target.key
        const animate = changed && expanded && phase.owner && phase.owner === host && !needsDialog
        if (animate && progress > 0) {
            route.previous = layout
            route.previousProgress = progress
        }
        if (changed)
            route.token = ({})
        route.target = ({key: key, rect: rect})
        if (animate) {
            if (route.previous && progress > 0) {
                departure.snap(1)
                departure.retarget(0)
            }
            phase.snap(0)
            phase.retarget(1)
        }
        return true
    }
    enum Side { Start = 16, End = 17 }
    property int layoutDirection: Application.layoutDirection
    property int preferredEdge: Qt.BottomEdge
    property rect availableRect: Qt.rect(0, 0, width, height)
    property real leftInset: 0
    property real topInset: 0
    property real rightInset: 0
    property real bottomInset: 0
    readonly property int physicalEdge: {
        const rtl = layoutDirection === Qt.RightToLeft
        if (preferredEdge === MotionBlob.Start)
            return rtl ? Qt.RightEdge : Qt.LeftEdge
        if (preferredEdge === MotionBlob.End)
            return rtl ? Qt.LeftEdge : Qt.RightEdge
        return preferredEdge
    }
    readonly property rect workArea: {
        const left = Math.max(0, availableRect.left) + Math.max(0, leftInset)
        const top = Math.max(0, availableRect.top) + Math.max(0, topInset)
        const right = Math.min(width, availableRect.right) - Math.max(0, rightInset)
        const bottom = Math.min(height, availableRect.bottom) - Math.max(0, bottomInset)
        return Qt.rect(left, top, Math.max(0, right - left), Math.max(0, bottom - top))
    }
    property real gap: 0
    property real joinRadius: 12
    property real cornerRadius: 18
    property color surfaceColor: "#29252e"
    property color shadowColor: "#50000000"
    property real shadowRadius: 10
    readonly property MotionEffects effects: MotionEffects {}
    readonly property bool simpleSurface: effects.level >= MotionEffects.SimpleMask
    required property Item contentItem
    property bool expanded: false
    property MotionHost host: null
    property real revealStep: 0
    property real revealProgress: phase.owner && phase.owner === host ? phase.value : expanded ? 1 : 0
    readonly property real progress: effects.level === MotionEffects.Plain ? (expanded ? 1 : 0)
        : isFinite(revealProgress) ? Math.min(1, Math.max(0, revealProgress)) : 0
    readonly property bool running: phase.running || departure.running
    readonly property var frame: surface.reveal(layout, progress)
    readonly property rect exposedBody: frame.body ?? Qt.rect(0, 0, 0, 0)
    readonly property bool vertical: actualEdge === Qt.TopEdge || actualEdge === Qt.BottomEdge
    readonly property real maskLength: {
        const extent = vertical ? bodyRect.height : bodyRect.width
        if (progress === 1)
            return extent
        const safe = (vertical ? exposedBody.height : exposedBody.width) - (frame.corner ?? 0)
        const length = Math.max(0, Math.min(progress * extent, safe))
        return revealStep > 0 && isFinite(revealStep) ? Math.floor(length / revealStep) * revealStep : length
    }
    readonly property int actualEdge: layout.edge
    readonly property rect bodyRect: layout.body
    readonly property rect attachmentRect: layout.join
    readonly property var layout: surface.stablePlace(activeAnchor, workArea, physicalEdge, gap,
        joinRadius, cornerRadius, contentItem?.implicitWidth ?? 0, contentItem?.implicitHeight ?? 0)

    property real minimumBodyWidth: 96
    property real minimumBodyHeight: 48
    property string dialogTitle: qsTr("Commands")
    signal dismissRequested()
    readonly property bool needsDialog: contentItem && contentItem.implicitWidth > 0
        && contentItem.implicitHeight > 0 && workArea.width > 0 && workArea.height > 0
        && activeAnchor.width > 0 && activeAnchor.height > 0 && activeAnchor.right > workArea.left
        && activeAnchor.left < workArea.right && activeAnchor.bottom > workArea.top && activeAnchor.top < workArea.bottom
        && (!actualEdge || bodyRect.width < Math.min(minimumBodyWidth, contentItem.implicitWidth)
            || bodyRect.height < Math.min(minimumBodyHeight, contentItem.implicitHeight))
    readonly property bool dialogVisible: fallback.panel?.visible ?? false
    readonly property bool scrollable: viewport.contentHeight > viewport.height
        || viewport.contentWidth > viewport.width

    MotionValue {
        id: departure
        profile: MotionProfile.Compact
    }
    MotionValue {
        id: phase
        property MotionHost owner: null
        profile: MotionProfile.Compact
        Component.onCompleted: {
            if (blob.host && blob.host.track(phase)) {
                blob.host.track(departure)
                owner = blob.host
                snap(blob.expanded ? 1 : 0)
            }
        }
    }
    onExpandedChanged: {
        route.token = ({})
        if (phase.owner)
            phase.retarget(expanded ? 1 : 0)
    }
    visible: needsDialog ? expanded : (expanded || progress > 0 || departure.value > 0) && bodyRect.width > 0 && bodyRect.height > 0
    enabled: expanded
    component Surface: MotionBlobSurface {
        effects: blob.effects
        visible: !blob.simpleSurface
        required property var geometry
        required property real radius
        required property color shade
        required property color ink
        readonly property real margin: isFinite(radius) ? Math.min(64, Math.max(0, radius)) : 0
        readonly property rect bounds: geometry.bounds ?? geometry.box
        // Integral texture extents at quarter-step device scales.
        function start(value: real): real { return Math.floor((value - margin) / 4) * 4 }
        function end(value: real): real { return Math.ceil((value + margin) / 4) * 4 }
        readonly property rect box: Qt.rect(start(bounds.x), start(bounds.y),
            end(bounds.x + bounds.width) - start(bounds.x),
            end(bounds.y + bounds.height) - start(bounds.y))
        shadowColor: shade
        shadowRadius: margin
        x: box.x; y: box.y
        width: box.width; height: box.height
        color: ink
    }
    Item {
        id: boundary
        enabled: false
        visible: !blob.needsDialog
        x: blob.workArea.x
        y: blob.workArea.y
        width: blob.workArea.width
        height: blob.workArea.height
        clip: true
        Item {
            x: -boundary.x
            y: -boundary.y
            Loader {
                active: !blob.simpleSurface && departure.value > 0 && !!route.previous
                sourceComponent: Surface {
                    geometry: route.previous
                    radius: blob.effects.level === MotionEffects.Full ? blob.shadowRadius : 0
                    shade: blob.shadowColor
                    ink: blob.surfaceColor
                    placement: reveal(geometry, route.previousProgress * departure.value)
                }
            }
            Rectangle {
                visible: blob.simpleSurface
                x: blob.exposedBody.x
                y: blob.exposedBody.y
                width: blob.exposedBody.width
                height: blob.exposedBody.height
                color: blob.surfaceColor
                radius: blob.effects.level === MotionEffects.Plain ? 0 : (blob.frame.corner ?? 0)
            }
            Surface {
                id: surface
                geometry: blob.layout
                radius: blob.effects.level === MotionEffects.Full ? blob.shadowRadius : 0
                shade: blob.shadowColor
                ink: blob.surfaceColor
                placement: blob.frame
            }
        }
    }
    MotionBlobMask {
        id: mask
        x: blob.actualEdge === Qt.LeftEdge ? blob.bodyRect.right - width : blob.bodyRect.x
        y: blob.actualEdge === Qt.TopEdge ? blob.bodyRect.bottom - height : blob.bodyRect.y
        width: blob.vertical ? blob.bodyRect.width : blob.maskLength
        height: blob.vertical ? blob.maskLength : blob.bodyRect.height
        clip: true
        visible: !blob.needsDialog
    }
    Loader {
        id: fallback
        active: blob.needsDialog && blob.expanded && !!blob.Window.window
        readonly property Controls.Dialog panel: item as Controls.Dialog
        sourceComponent: Controls.Dialog {
            id: localDialog
            readonly property MotionPopupPolicy presentation: MotionPopupPolicy { popup: localDialog }
            popupType: presentation.placement
            parent: blob
            x: blob.workArea.x + (blob.workArea.width - width) / 2
            y: blob.workArea.y + (blob.workArea.height - height) / 2
            width: Math.min(blob.workArea.width, Math.max(280, blob.contentItem.implicitWidth + 32))
            height: Math.min(blob.workArea.height, blob.contentItem.implicitHeight + 112)
            modal: true
            focus: true
            title: blob.dialogTitle
            standardButtons: Controls.Dialog.Close
            closePolicy: Controls.Popup.CloseOnEscape
            contentItem: Item {
                // Expose the popup itself on Qt versions that omit the default dialog role.
                Component.onCompleted: {
                    parent.Accessible.role = Accessible.Dialog
                    parent.Accessible.name = Qt.binding(() => blob.dialogTitle)
                }
            }
            onRejected: blob.dismissRequested()
            Component.onCompleted: open()
        }
    }
    Flickable {
        id: viewport
        parent: fallback.panel?.contentItem ?? mask
        x: blob.needsDialog ? 0 : blob.bodyRect.x - mask.x
        y: blob.needsDialog ? 0 : blob.bodyRect.y - mask.y
        width: blob.needsDialog ? parent.width : blob.bodyRect.width
        height: blob.needsDialog ? parent.height : blob.bodyRect.height
        contentWidth: Math.max(width, blob.contentItem?.implicitWidth ?? 0)
        contentHeight: Math.max(height, blob.contentItem?.implicitHeight ?? 0)
        clip: true
        boundsBehavior: Flickable.StopAtBounds
        interactive: blob.scrollable
        Controls.ScrollBar.vertical: Controls.ScrollBar { enabled: viewport.contentHeight > viewport.height }
        Controls.ScrollBar.horizontal: Controls.ScrollBar { enabled: viewport.contentWidth > viewport.width }
        function revealFocus(): void {
            const current = blob.Window.window?.activeFocusItem
            if (!current || !blob.scrollable)
                return
            let ancestor = current
            while (ancestor && ancestor !== slot)
                ancestor = ancestor.parent
            if (!ancestor)
                return
            const box = current.mapToItem(slot, Qt.rect(0, 0, current.width, current.height))
            cancelFlick()
            contentY = Math.max(0, Math.min(contentHeight - height, box.top,
                Math.max(contentY, box.bottom - height)))
            contentX = Math.max(0, Math.min(contentWidth - width, box.left,
                Math.max(contentX, box.right - width)))
        }
        Connections {
            target: blob.Window.window
            function onActiveFocusItemChanged(): void { viewport.revealFocus() }
        }
        onHeightChanged: if (contentHeight > 0) revealFocus()
        onWidthChanged: if (contentWidth > 0) revealFocus()
        Item {
            id: slot
            width: viewport.contentWidth
            height: viewport.contentHeight
            children: [blob.contentItem]
        }
    }
}
