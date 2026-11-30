import QtQuick
import QtQuick.Window

// Standalone qml fixture; optional --host=file:///absolute/baseline/AccessibilityHost.qml.
// forceLayout applies ListModel mutations; no wall-clock readiness delay is used.
Window {
    id: probe
    visible: true
    width: 320
    height: 240
    property bool finished: false
    property bool passed: false
    property string error: ""
    property string stage: "initialization"
    ListModel { id: rows }
    property var host: null
    ListView {
        id: first
        width: 160; height: 80
        model: rows
        delegate: Item { width: 160; height: 20 }
    }
    ListView {
        id: second
        x: 160; width: 160; height: 80
        model: rows
        delegate: Item { width: 160; height: 20 }
    }
    function require(value, message) { if (!value) throw new Error(stage + ": " + message) }
    function equal(view) {
        require(host.currentIndex === view.currentIndex, "host/native cursor mismatch")
        require(host.contentY === view.contentY, "host/native scroll mismatch")
    }
    function run() {
        try {
            const argument = Qt.application.arguments.find(value => value.startsWith("--host="))
            const source = argument ? argument.slice(7) : Qt.resolvedUrl("../../qml/Hics/Files/AccessibilityHost.qml")
            const component = Qt.createComponent(source)
            require(component.status === Component.Ready, component.errorString())
            host = component.createObject(probe.contentItem, {width: 160, height: 80, viewport: first})
            require(host !== null, component.errorString())
            first.parent = host
            for (let i = 0; i < 30; ++i) rows.append({label: "row-" + i})
            first.forceLayout(); second.forceLayout()
            stage = "imperative host writes remove old bindings"
            host.currentIndex = 3; host.contentY = 40
            require(first.currentIndex === 3 && first.contentY === 40, "host write lost")
            equal(first)
            stage = "native cursor and scroll after host writes"
            first.currentIndex = 5; first.contentY = 80
            equal(first)
            stage = "equal host writes"
            host.currentIndex = 5; host.contentY = 80
            equal(first)
            stage = "native model insertion"
            rows.insert(0, {label: "inserted"}); first.forceLayout()
            require(first.currentIndex === 6, "native cursor did not follow inserted row")
            equal(first)
            stage = "native model removal"
            rows.remove(0); first.forceLayout()
            require(first.currentIndex === 5, "native cursor did not follow removed row")
            equal(first)
            stage = "checked publication after pending remove/insert at same row"
            host.currentIndex = 0
            first.forceLayout()
            rows.remove(0)
            rows.insert(0, {label: "renamed-target"})
            // --skip-publication-layout reproduces the old publication ordering;
            // the assertion stays identical for both runs.
            if (!Qt.application.arguments.includes("--skip-publication-layout")) host.forceLayout()
            host.currentIndex = 0
            first.forceLayout()
            require(first.currentIndex === 0, "pending row changes overwrote checked cursor")
            equal(first)
            stage = "replacement takes new viewport state"
            second.currentIndex = 2; second.contentY = 20
            host.viewport = second
            equal(second)
            require(host.currentIndex === 2 && host.contentY === 20, "replacement state lost")
            stage = "old viewport is detached"
            first.currentIndex = 1; first.contentY = 0
            equal(second)
            stage = "replacement host writes and native scroll"
            host.currentIndex = 4; host.contentY = 60
            equal(second)
            second.currentIndex = 7; second.contentY = 100
            equal(second)
            stage = "null viewport clears published state"
            host.viewport = null
            require(host.currentIndex === -1 && host.contentY === 0, "null defaults lost")
            second.currentIndex = 9; second.contentY = 120
            require(host.currentIndex === -1 && host.contentY === 0, "detached view leaked state")
            stage = "late viewport restores current native state"
            host.viewport = second
            equal(second)
            require(host.currentIndex === 9 && host.contentY === 120, "late state lost")
            passed = true
        } catch (failure) { error = String(failure) }
        finished = true
        console.log("ACCESSIBILITY_HOST_PROBE", passed ? "PASS" : "FAIL", stage, error)
        Qt.exit(passed ? 0 : 1)
    }
    Component.onCompleted: Qt.callLater(run)
}
