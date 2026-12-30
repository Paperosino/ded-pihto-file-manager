"""F11/G11. Exercise the shipped FileDrop handlers with deterministic Qt JS events."""
from pathlib import Path
from PySide6.QtCore import QCoreApplication
from PySide6.QtQml import QJSEngine

app = QCoreApplication([])
qml = (Path(__file__).resolve().parents[1] / 'qml/Hics/Files/FileDrop.qml').read_text()
functions = qml[qml.index('function invalidateTarget'):qml.index('    onEntered:')]
drop = qml[qml.index('onDropped: ') + len('onDropped: '):qml.index('    keys:')]
fixture = r"""
var Qt={ControlModifier:1,ShiftModifier:2,AltModifier:4,MetaModifier:8,
        CopyAction:1,MoveAction:2,LinkAction:4,point:()=>({}),rect:()=>({})};
var modifiers=0, Format={dragModifiers:()=>modifiers,webDrop:()=>""}, qsTr=x=>x;
var target=this, width=800,height=600, hold={stop:()=>{}}, tree=null, folderUri="";
var offered="file:///A/a\r\n", own="file:///A/a", other="file:///B/a", child="file:///A/sub";
var host={dropQueue:[],draggingUris:new Set([own]),dragSnapshot:"pinned",
    inspectDrop:()=>{},commitDrop:()=>jobs++};
var folder={canonicalLocation:()=>"file:///A",rowUri:()=>row,rowIdentity:()=>"id",
    isDirectoryRow:()=>row===child,dropSources:()=>"accepted",probeDropMime:()=>{}};
var ownerView={transferProblem:()=>errors++},event={x:1,y:1,supportedActions:7,
    formats:[],getDataAsString:()=>offered,accept:()=>acks++};
var viewport={indexAt:()=>row?0:-1,itemAtIndex:()=>({mapToItem:()=>({x:0,y:0})})};
var releasedUri="",jobs=0,errors=0,acks=0,invalidated=false,portalDrag=false,cut=false;
function expect(ok, label) { if (!ok) throw Error(label); }
function setup(uri) { clearTarget(); row=uri; locate(event); }
"""
cases = """
for (const uri of ["",own]) {
    setup(uri);
    expect(ordinaryDrag && pending, "own row and background must be inspected");
    checked(destination,"",false,"",false,true);
    expect(returning && !reason, "verified return");
    release(event);
    expect(!destination && !returning && !reason && !jobs && !acks && !errors, "silent return");
}
setup(own);
const early = destination;
release(event);
expect(early && releasedUri===early && !destination && !errors, "retain only inspection");
checked("file:///wrong","",false,"",false,true);
expect(releasedUri===early,"ignore stale target");
checked(early,"",false,"",false,true);
expect(!releasedUri && !errors && !acks && !jobs,"early return without mutation");
setup(child);
const refused = destination;
release(event);
checked(refused,"",false,"",false,false);
expect(errors===1 && !jobs && !acks && lastReason,"unverified drop remains refused");
errors=0;
setup("");
checked(destination,"target",false,"",false,false);
expect(invalidated && reason.includes("file list") && !destination,"unsupported source");
const unsupported = reason;
invalidated=false;
folder.busy=true;
setup("");
expect(reason && reason!==unsupported && !pending,"busy target has distinct feedback");
folder.busy=false;
setup(other);
expect(reason && !pending, "foreign file with the same basename is unavailable before release");
setup(child);
checked(destination,"target",false,"observed",true,false);
expect(mode==="move","nested folder permits a move");
release(event);
expect(jobs===1 && acks===1 && !errors,"nested move reaches queue once");
for (const modifier of [1,2,3,4,8]) {
    modifiers=modifier; setup("");
    expect(!ordinaryDrag, "explicit modifier must retain the original contract");
}
modifiers=0;folder.volumeReadOnly=true;setup("");
expect(reason && !pending, "read-only folder must explain the refusal before release");
release(event);
expect(!event.accepted && jobs===1 && !destination, "read-only drop cannot start a job");
folder.volumeReadOnly=false;host.draggingUris=null;setup("");
expect(!ordinaryDrag,"external clipboard");
host.draggingUris=new Set([own]);setup(own);
checked(destination,"",false,"",false,false);
expect(reason && !returning,"replaced item must not be silently ignored");
"""
engine = QJSEngine()
result = engine.evaluate(fixture + functions + "\nvar release=" + drop + ";\n" + cases)
if result.isError():
    raise AssertionError(f"{result.property('lineNumber').toInt()}: {result.toString()}")
print('PASS return, foreign file, nested move, modifiers, external source, replacement')
