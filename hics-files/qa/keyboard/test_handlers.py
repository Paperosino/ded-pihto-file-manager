"""Lightweight QJSEngine checks for picker and search handlers, without a GUI."""
import re
import unittest
from pathlib import Path

from PySide6.QtCore import QCoreApplication
from PySide6.QtQml import QJSEngine

QML = Path(__file__).resolve().parents[2] / "qml/Hics/Files"


def handler(component, prefix):
    source = (QML / f"{component}.qml").read_text()
    matches = re.findall(r"^( +)(" + re.escape(prefix) + r".*?^\1})", source, re.M | re.S)
    if len(matches) != 1:
        raise AssertionError(prefix)
    return matches[0][1]


class KeyboardHandlers(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.app = QCoreApplication.instance() or QCoreApplication([])

    def evaluate(self, code):
        engine = QJSEngine()
        result = engine.evaluate(code)
        self.assertFalse(result.isError(), result.toString())
        return result.toString()

    def test_picker(self):
        code = handler("FilePicker", "function activateRow(") + "\n"
        code += handler("FilePicker", "function activateCurrent(")
        code += """
        let actions=[], enabled=true, visible=true, canEnter=true, index=2;
        let currentItem={activateRow};
        const dialog={foldersOnly:true,activate:(i,t)=>actions.push(i+":"+t)};
        function enterArchive(){actions.push("archive")}
        activateCurrent({},false);
        activateCurrent({},true);
        activateCurrent({isAutoRepeat:true},true);
        enabled=false; activateCurrent({},true);
        enabled=true; visible=false; activateCurrent({},true);
        visible=true; dialog.foldersOnly=false;
        activateCurrent({},true); activateCurrent({},false);
        canEnter=false; dialog.foldersOnly=true; activateCurrent({},false);
        currentItem=null; activateCurrent({},false);
        actions.join(",");
        """
        self.assertEqual(self.evaluate(code), "archive,archive,2:true,2:false,2:false")

    def test_search(self):
        down = handler("SearchDialog", "Keys.onDownPressed: ").split(": ", 1)[1]
        code = "const down = " + down + """ ;
        const input={},searchPaste={},dialog={},debounce={},search={},Qt={};
        const actions=[];
        const results={count:3,currentIndex:2,
            positionViewAtBeginning:()=>actions.push("scroll"),
            forceActiveFocus:()=>actions.push("focus")};
        for(const [obj,key] of [[input,"inputMethodComposing"],
                [searchPaste,"confirmationBlocked"],[dialog,"loadingDefinition"],
                [debounce,"running"],[search,"busy"]]){
            obj[key]=true; down({}); obj[key]=false;
        }
        down({modifiers:1});
        results.count=0; down({});
        if(results.currentIndex!==2) throw Error("changed blocked cursor");
        results.count=3; const event={}; down(event);
        [event.accepted,results.currentIndex,...actions].join(",");
        """
        self.assertEqual(self.evaluate(code), "true,0,scroll,focus")


if __name__ == "__main__":
    unittest.main()
