"""Non-visual transition checks for Ctrl+Shift+T. No window or file operations."""
import re
import subprocess
import tempfile
import unittest
from pathlib import Path

from PySide6.QtCore import QCoreApplication
from PySide6.QtQml import QJSEngine

SOURCE = (Path(__file__).resolve().parents[2] / "qml/Hics/Files/HicsFileManager.qml").read_text()


class RestoreTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.app = QCoreApplication.instance() or QCoreApplication([])

    def js(self, code):
        result = self.engine.evaluate(code)
        if result.isError():
            self.fail(result.toString())
        return result.toVariant()

    def setUp(self):
        self.engine = QJSEngine()
        self.js("""
            var tabLocations = ["A", "B", "C", "D"], activeTab = 1;
            var jumpLists = [], nextTabKey = 0, closedTabGroups = [], tabsReady = true;
            var previewReturnTab = -1, secondaryActive = false, canReceiveTab = true;
            var changingLocationTabs = false, closingWindow = false;
            var accepted = true, live, request, focus = 0;
            var primaryFolder = {
                setTabRootLocked(value) { this.locked = value; },
                canonicalLocation(uri) { return uri.includes("://") ? "" : uri; },
                activateLocationTab(uri, transition) {
                    request = JSON.parse(transition);
                    live = request[3];
                    return accepted;
                }
            };
            var view = {
                mode: "columns", zoomLevel: 3, columnWidths: [81], returnHistory: [],
                cancelBand() {}, rememberDirectory() {}, reloadColumnWidths() {},
                forceActiveFocus() { ++focus; }
            };
        """)
        for fn in ("activateLocation", "activateLocationWithHistory", "trail", "arrangeTabs", "switchTab", "restoreTab"):
            block, = re.findall(r"^    function " + fn + r"\(.*?^    }", SOURCE, re.M | re.S)
            self.js(block)

    def test_left_group_keeps_surviving_focus_and_rejects_without_popping(self):
        self.js('switchTab(3); arrangeTabs("left", 2); accepted = false; restoreTab()')
        self.assertEqual(self.js("[activeTab, tabLocations.join(''), closedTabGroups.length]"), [1, "CD", 1])
        self.js("accepted = true; restoreTab()")
        self.assertEqual(self.js("[activeTab, tabLocations.join('')]"), [3, "ABCD"])

    def test_bound_and_no_credentials(self):
        self.js('tabLocations[2] = "sftp://user:secret@nas/"; arrangeTabs("close", 2)')
        self.assertEqual(self.js("closedTabGroups.length"), 0)
        self.js('for(let i=0;i<20;i++){arrangeTabs("duplicate",0); arrangeTabs("close",1)}')
        self.assertEqual(self.js("[closedTabGroups.length, live.length]"), [16, 19])
        self.js('for(let i=0;i<2;i++){for(let j=0;j<70;j++) arrangeTabs("duplicate",2); arrangeTabs("right",2)}')
        self.assertEqual(self.js("[closedTabGroups.length, live.length]"), [1, 73])

    def test_native_rejection_leaves_recovery_available(self):
        self.js('accepted = false; arrangeTabs("close", 1)')
        self.assertEqual(self.js("[tabLocations.length, closedTabGroups.length, focus]"), [4, 0, 0])
        self.js('accepted = true; arrangeTabs("close", 1); switchTab(2)')
        self.assertEqual(self.js("live"), [1, 3, 4, 2])
        self.js("accepted = false; restoreTab()")
        self.assertEqual(self.js("[activeTab, tabLocations.length, closedTabGroups[0].entries[0].uri]"), [2, 3, "B"])
        self.js("view.zoomLevel = 1; accepted = true; restoreTab(); restoreTab()")
        self.assertEqual(self.js("live"), [1, 2, 3, 4])
        self.assertEqual(self.js("tabLocations.join('')"), "ABCD")
        self.assertEqual(self.js("[activeTab, closedTabGroups.length, view.zoomLevel, focus]"), [1, 0, 3, 3])

    def test_fresh_close_after_reopening_and_history_switch(self):
        self.js('arrangeTabs("close", 1); restoreTab(); switchTab(3)')
        self.js('tabLocations[3] = "/work/gone"; arrangeTabs("close", 3)')
        self.assertEqual(self.js("tabLocations.join('')"), "ABC")
        self.js("restoreTab()")
        self.assertEqual(self.js("request.slice(0, 3)"), [3, 4, 0])
        self.assertEqual(self.js("tabLocations[activeTab]"), "/work/gone")
        self.js('arrangeTabs("close", 3); restoreTab()')
        self.assertEqual(self.js("[activeTab, closedTabGroups.length, live]"), [3, 0, [1, 2, 3, 4]])

    def test_recovery_report_requires_correct_row_and_cleared_error(self):
        check = Path(__file__).resolve().parents[2] / "qa/keyboard/check-tab-recovery.sh"
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            (base / "moved").mkdir()
            (base / "moved/sentinel").touch()
            log = base / "preview.log"
            marker = ("PASS missing tab route=empty\nPASS tab recovery close reopen missing history focus "
                      "row=file:///work/home/child stale=0\n")

            def accepted(text):
                log.write_text(text)
                return subprocess.run(["bash", check, base], capture_output=True).returncode == 0

            self.assertTrue(accepted(marker))
            self.assertTrue(accepted(marker.replace("route=empty", "route=cached")))
            self.assertFalse(accepted(marker.replace("route=empty", "route=silent")))
            self.assertFalse(accepted(marker.split("\n", 1)[1]))
            for bad in ("", marker * 2, marker.replace("child", "gone"), marker.replace("stale=0", "stale=1")):
                self.assertFalse(accepted(bad))
            (base / "gone").mkdir()
            self.assertFalse(accepted(marker))

    def test_pinned_islands_and_locked_recovery(self):
        self.js("trail(3); jumpLists[0].policy = 3; jumpLists[1].policy = 2")
        self.js('arrangeTabs("close", 0); arrangeTabs("left", 1)')
        self.assertEqual(self.js("[tabLocations.join(''), closedTabGroups.length]"), ["ABCD", 0])
        self.js('arrangeTabs("others", 2)')
        self.assertEqual(self.js("[tabLocations.join(''), activeTab]"), ["AC", 1])
        self.js("restoreTab()")
        self.assertEqual(self.js("[tabLocations.join(''), activeTab, jumpLists[0].policy, jumpLists[1].policy]"),
                         ["ABCD", 1, 3, 2])
        self.js('jumpLists[2].policy = 1; arrangeTabs("right", 0)')
        self.assertEqual(self.js("[tabLocations.join(''), activeTab]"), ["AC", 0])
        self.js("restoreTab()")
        self.assertEqual(self.js("[tabLocations.join(''), activeTab]"), ["ABCD", 1])

    def test_inactive_closes_retain_both_keys(self):
        self.js('arrangeTabs("close", 1); arrangeTabs("close", 2)')
        self.assertEqual(self.js("live"), [1, 3, 2, 4])
        self.js("canReceiveTab = false; restoreTab()")
        self.assertEqual(self.js("tabLocations.join('')"), "AC")
        self.js("canReceiveTab = true; restoreTab()")
        self.assertEqual(self.js("tabLocations.join('')"), "ACD")
        self.assertEqual(self.js("request.slice(0, 3)"), [3, 4, 0])


if __name__ == "__main__":
    unittest.main()
