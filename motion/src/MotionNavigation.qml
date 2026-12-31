pragma ComponentBehavior: Bound
import QtQuick
import Hics.Motion 1.0

FocusScope {
    id: nav
    enum Mode { Sidebar, Tabs, Stack, Wizard }
    required property MotionHost host
    // Ordered descriptors { key: string, title: string, page: Component }.
    required property var routes
    property int mode: MotionNavigation.Sidebar
    property bool canAdvance: true
    property string backText: qsTr("Back")
    property string nextText: qsTr("Next")
    property string finishText: qsTr("Finish")
    property real railWidth: 168
    readonly property string currentKey: stateData.path[stateData.path.length - 1] ?? ""
    readonly property int currentIndex: indexOf(currentKey)
    readonly property var history: stateData.path.slice()
    readonly property bool hasRoutes: currentKey.length > 0
    readonly property bool canGoBack: stateData.path.length > 1
    readonly property Item currentPage: currentIndex >= 0 && pages.count > currentIndex
                                        ? pages.itemAt(currentIndex)?.item ?? null : null
    signal finished()

    implicitWidth: 480
    implicitHeight: 360
    QtObject {
        id: stateData
        property var path: []
        property bool ready: false
    }
    function indexOf(key: string): int {
        return routes?.findIndex(row => row.key === key) ?? -1
    }
    function reconcile(): void {
        const ids = new Set()
        for (const row of routes ?? []) {
            if (!row?.key || typeof row.key !== "string" || ids.has(row.key) || !row.page) {
                stateData.path = []
                return
            }
            ids.add(row.key)
        }
        const retained = stateData.path.filter(key => ids.has(key))
        stateData.path = retained.length || !ids.size ? retained : [routes[0].key]
    }
    onRoutesChanged: if (stateData.ready) reconcile()
    Component.onCompleted: {
        stateData.ready = true
        reconcile()
    }
    // Logical navigation commits once, before the next animation frame.
    function go(key: string): bool {
        const destination = indexOf(key)
        if (!currentKey || destination < 0 || currentKey === key)
            return false
        const seen = stateData.path.indexOf(key)
        if (mode === MotionNavigation.Wizard && seen < 0 &&
            (!canAdvance || destination !== currentIndex + 1))
            return false
        stateData.path = seen < 0 ? stateData.path.concat([key]) : stateData.path.slice(0, seen + 1)
        return true
    }
    function back(): bool {
        if (!canGoBack)
            return false
        stateData.path = stateData.path.slice(0, -1)
        return true
    }
    function next(): bool {
        if (!canAdvance || currentIndex < 0 || currentIndex + 1 >= routes.length)
            return false
        return go(routes[currentIndex + 1].key)
    }
    Keys.onPressed: event => {
        if (event.key === Qt.Key_Back || (event.key === Qt.Key_Left && event.modifiers === Qt.AltModifier))
            event.accepted = back()
    }

    ListView {
        id: rail
        readonly property bool vertical: nav.mode === MotionNavigation.Sidebar
        visible: vertical || nav.mode === MotionNavigation.Tabs
        width: vertical ? Math.min(nav.width / 2, nav.railWidth) : nav.width
        height: vertical ? nav.height - footer.height : 48
        orientation: vertical ? ListView.Vertical : ListView.Horizontal
        clip: true
        model: visible && nav.hasRoutes ? nav.routes : []
        currentIndex: nav.currentIndex
        keyNavigationEnabled: false
        delegate: MotionButton {
            required property var modelData
            objectName: "route-" + modelData.key
            host: nav.host
            errorColor: palette.text
            text: modelData.title
            checked: nav.currentKey === modelData.key
            width: rail.vertical ? rail.width : Math.max(100, implicitWidth)
            height: rail.vertical ? implicitHeight : rail.height
            onClicked: nav.go(modelData.key)
        }
    }
    Item {
        id: viewport
        x: rail.vertical ? rail.width : 0
        y: nav.mode === MotionNavigation.Tabs ? rail.height : 0
        width: nav.width - x
        height: Math.max(0, nav.height - y - footer.height)
        clip: true
        Repeater {
            id: pages
            model: nav.hasRoutes ? nav.routes : []
            delegate: Loader {
                id: page
                required property var modelData
                readonly property bool selected: modelData.key === nav.currentKey
                property bool visited: false
                readonly property MotionValue phase: MotionValue {
                    profile: MotionProfile.Compact
                    target: page.selected ? 1 : 0
                }
                Component.onCompleted: { visited = selected; nav.host.track(phase) }
                onSelectedChanged: if (selected) visited = true
                active: selected || visited
                visible: selected
                enabled: selected
                focus: selected
                width: viewport.width
                height: viewport.height
                sourceComponent: modelData.page
                transform: Translate { x: 12 * (1 - page.phase.value) }
            }
        }
    }
    Item {
        id: footer
        y: nav.height - height
        width: nav.width
        height: Math.max(previous.height, advance.visible ? advance.height : 0)
        MotionButton {
            id: previous
            width: Math.max(0, Math.min(implicitWidth, advance.visible ? (footer.width - 4) / 2 : footer.width))
            objectName: "navigationBack"
            host: nav.host
            errorColor: palette.text
            text: nav.backText
            available: nav.canGoBack
            onClicked: nav.back()
        }
        MotionButton {
            id: advance
            x: previous.width + 4
            width: Math.max(0, Math.min(implicitWidth, footer.width - x))
            objectName: "navigationNext"
            readonly property bool last: nav.currentIndex === nav.routes.length - 1
            host: nav.host
            errorColor: palette.text
            visible: nav.mode === MotionNavigation.Wizard
            text: last ? nav.finishText : nav.nextText
            available: nav.currentIndex >= 0 && nav.canAdvance
            onClicked: last ? nav.finished() : nav.next()
        }
    }
}
