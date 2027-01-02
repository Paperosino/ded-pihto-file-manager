import QtQuick
import QtQuick.Controls
import QtTest
import "../../qml/Hics/Files" as Files

Item {
    id: root
    width: 360
    height: 300
    ScrollView {
        id: scroll
        width: 280
        height: 160
        contentWidth: availableWidth
        clip: true
        Column {
            width: scroll.availableWidth
            Files.FormFocus { viewport: scroll.contentItem }
            Button { id: first; text: "First" }
            Item { height: 380; width: 1 }
            TextField { id: last; text: "Final" }
            Item { height: 100; width: 1 }
        }
    }
    Button { id: outside; y: 210; text: "Outside" }
    Flickable {
        id: direct
        visible: false
        width: 280
        height: 110
        clip: true
        contentHeight: 700
        Files.FormFocus { viewport: direct }
        Button { id: lower; y: 450; text: "Lower" }
        Flickable {
            y: 5
            width: 260
            height: 100
            contentHeight: 800
            Button { id: nested; text: "Nested" }
        }
    }
    TestCase {
        name: "FormFocus"
        when: windowShown
        function inView(field) {
            const y = field.mapToItem(scroll.contentItem, 0, 0).y;
            return y >= -1 && y + field.height <= scroll.availableHeight + 1;
        }
        function test_direct() {
            direct.visible = true;
            lower.forceActiveFocus();
            tryVerify(() => lower.y + lower.height <= direct.contentY + direct.height);
            const saved = direct.contentY;
            nested.forceActiveFocus();
            waitForRendering(root);
            compare(direct.contentY, saved);
            direct.visible = false;
        }
        function test_navigation() {
            first.forceActiveFocus();
            verify(!inView(last));
            keyClick(Qt.Key_Tab);
            tryVerify(() => last.activeFocus && inView(last));
            const offset = scroll.contentItem.contentY;
            scroll.height = 96;
            tryVerify(() => inView(last) && scroll.contentItem.contentY > offset);
            compare(last.text, "Final");
            scroll.contentItem.contentY = 0;
            waitForRendering(root);
            compare(scroll.contentItem.contentY, 0);
            outside.forceActiveFocus();
            last.forceActiveFocus();
            tryVerify(() => inView(last));
            keyClick(Qt.Key_Backtab);
            tryVerify(() => first.activeFocus && inView(first));
            compare(scroll.contentItem.contentY, scroll.contentItem.originY);
        }
    }
}
