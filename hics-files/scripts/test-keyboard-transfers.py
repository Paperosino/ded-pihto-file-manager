"""Exercise the actual QML command bodies with Qt JS, without starting a GUI or touching files."""
import re
from pathlib import Path
from PySide6.QtCore import QCoreApplication
from PySide6.QtQml import QJSEngine

QML = Path(__file__).resolve().parents[1] / "qml/Hics/Files"


def section(source, start, end):
    first = source.index(start)
    return source[first:source.index(end, first)]


def check(source, label):
    engine = QJSEngine()
    result = engine.evaluate(source, label)
    if result.isError() or not result.isBool() or not result.toBool():
        raise AssertionError(f"{label}:{result.property('lineNumber').toInt()}: {result.toString()}")
    print("PASS", label)


app = QCoreApplication([])
manager = (QML / "HicsFileManager.qml").read_text()
places = (QML / "PlacesSidebar.qml").read_text()
probe = section(manager, "id: panelDrop", "\n    }")
available = section(probe, "available: ", "function cancelQueue").split(": ", 1)[1]
copy_only = section(probe, "copyOnly: ", "readonly property bool available").split(": ", 1)[1]
commands = section(probe, "function cancelQueue", "onDropChecked:")
checked = probe.split("onDropChecked: ", 1)[1]
drain = section(manager, "function drainDrops()", "function beginTransfer")
writable = section(manager, "function dragSourceWritable(", "\n    }") + "}"
check(commands + drain + writable + "\nvar checked = " + checked + ";\n" + """
var window=this, pending=0, dropSerial=0, dropQueue=[], dropSlotFree=false;
var folder={location:'file:///a',volumeReadOnly:false}, payload='[{"uri":"file:///a/x","identity":{}}]';
var activeFileView={selectionCount:1,writableLocation:true,selectionSourcesJson:()=>payload};
var mime=[];
var otherFileView={directoryModel:{probeDropMime:s=>mime.push(s)},activeLocation:'file:///b',localTemplateTarget:true,writableLocation:true,
    activeDirectoryModel:{canonicalLocation:x=>x,dropSources:(raw,uri)=>raw==='file:///a/x\\r\\n' ? '["file:///a/x"]' : '' }};
var copyDialog={}, started=[], errors=[], probes=[], cancelled=0, qsTr=x=>x;
var trashErrorBanner={show:m=>errors.push(m)}, Qt={callLater:f=>f()};
var pasteJob={beginDrop:(...args)=>started.push([pasteMode,...args]),cancelDrops:()=>cancelled++};
function inspectDrop(...args) { probes.push(args); }
function expect(ok,label) { if (!ok) throw Error(label); }
Object.defineProperty(this,'copyOnly',{get:()=> (""" + copy_only + """)});
Object.defineProperty(this,'available',{get:()=> (""" + available + """)});
for (const mode of ['copy','link','move']) {
    dropSlotFree=false;
    enqueue(mode);
    expect(!available && dropQueue.length===1 && probes.pop()[2]===payload,'reserve '+mode);
    enqueue(mode);
    expect(dropQueue.length===1,'concurrent request');
    drainDrops();
    checked('file:///b','target',false,'frozen',false);
    expect(!started.length && dropQueue.length===1,'busy '+mode);
    dropSlotFree=true;
    drainDrops();
    expect(JSON.stringify(started.pop())===JSON.stringify([mode,'file:///b','target','frozen',mode==='move']),
           'dispatch '+mode);
}
enqueue('move');
folder.location='file:///changed';
checked('file:///b','target',false,'frozen',false);
expect(!started.length && errors.length===1,'stale move');
enqueue('copy');
cancelQueue();
checked('file:///b','target',false,'late',false);
expect(cancelled===1 && !dropQueue.length && !started.length,'cancelled callback');
for (const args of [['file:///wrong','target',false,'sources'],['file:///b','',true,'sources'],
                    ['file:///b','target',false,'']]) {
    enqueue('copy');
    checked(...args);
    expect(!started.length && !dropQueue.length,'invalid probe');
}
payload='[{"uri":"file:///a/x","identity":null}]';
enqueue('copy');
expect(!dropQueue.length && errors.length===5,'missing source identity');
expect(mime.length===4 && mime.every(s=>s==='["file:///a/x"]'),'validated MIME probe');
folder.location='search://query';
folder.selectedUrisJson=()=>'["file:///a/x"]';
enqueue('move');
enqueue('link');
expect(!dropQueue.length && errors.length===7,'search is copy only');
dropSlotFree=false;
enqueue('copy');
expect(probes.pop()[2]==='','fresh search observation');
checked('file:///b','target',false,'first',false);
enqueue('copy');
checked('file:///b','target',false,'second',false);
dropSlotFree=true;
drainDrops();
drainDrops();
expect(started.length===2 && started[0][3]==='first' && started[1][3]==='second','FIFO');
dropQueue=Array(8).fill({});
enqueue('copy');
expect(!available && dropQueue.length===8 && !pending,'queue capacity');
true
""", "queued keyboard transfers")

place_commands = section(places, "function exportable(row)", "signal pasteAfterClose") + section(
    places, "function canPastePlace(row)", "Keys.onReturnPressed")
check(place_commands + """
var copied=[], exportModel={rootLocation:()=>'file:///',copyUris:(uris,kind)=>copied.push([uris,kind])};
var sidebar={places:{busy:false},positionOf:id=>id==='here'?0:-1};
var row={id:'here',uri:'file:///folder',kind:'bookmark',available:true}, rows={get:i=>row};
for (const kind of ['system','xdg','bookmark']) { row.kind=kind; copyPlace(row); }
for (const change of [{uri:'file:///'},{uri:'file:///old'},{uri:'sftp://host/x'},
                      {available:false},{kind:'saved'},{id:'missing'}])
    copyPlace(Object.assign({},row,change));
sidebar.places.busy=true;
copyPlace(row);
copied.length===3 && copied.every(item=>item[0].length===1 && item[0][0]===row.uri && item[1]===2)
""", "copy-only Places export")

drawer = section(manager, "id: placesDrawer", "        Connections {")
closed = drawer.split("onClosed: ", 1)[1]
check(place_commands + "\nfunction closed() " + closed + """
var host={pasteJobsIdle:true}, window=host, pasted=[], pendingPlacePaste=null;
var exportModel={rootLocation:()=>'file:///',localDestination:uri=>uri};
var sidebar={Window:{window:host},places:{busy:false},positionOf:id=>id==='here'?0:-1};
var row={id:'here',uri:'file:///folder',kind:'bookmark',available:true}, rows={get:i=>row};
var narrowPlacesSidebar={positionOf:sidebar.positionOf,navigationItem:{model:rows,pastePlace}};
host.activeFileView={writableLocation:true,activeLocation:'/a',
                     pasteIntoRequested:(...args)=>pasted.push(args)};
function pasteAfterClose(request){pendingPlacePaste=request}
pastePlace(row);
host.narrowPlaces=true;
host.anyModalOpen=true;
pastePlace(row);
if (!pendingPlacePaste || pasted.length!==1) throw Error('paste before closing drawer');
host.anyModalOpen=false;
closed();
closed();
for (const changed of ['uri','location','busy','modal']) {
    host.anyModalOpen=true;
    pastePlace(row);
    host.anyModalOpen=false;
    if (changed==='uri') row.uri='file:///changed';
    if (changed==='location') host.activeFileView.activeLocation='/other';
    if (changed==='busy') host.pasteJobsIdle=false;
    if (changed==='modal') host.otherModalOpen=true;
    closed();
    row.uri='file:///folder';
    host.activeFileView.activeLocation='/a';
    host.pasteJobsIdle=true;
    host.otherModalOpen=false;
}
pasted.length===2 && pasted.every(a=>a[0]==='file:///folder' && a[1]===-1 && a[2]==='')
""", "Places paste and deferred target validation")

# Exercise the product's Enter handler, close handoff, registry and actual queue actions.
palette = (QML / "CommandPalette.qml").read_text()
enter = section(palette, "Keys.onPressed: event =>", "        event.accepted = true;") + "event.accepted = true;}"
execute = section(palette, "function rank(label, term)", "        onOpened:")
matches = section(palette, "readonly property var matches:", "readonly property var displayed:").split(": ", 1)[1]
close_body = section(palette, "onClosed: {", '        objectName: "commandPalette"').split(": ", 1)[1]
running = section(manager, "onRunning: (code, text)", "        registryModel: registry").split(": ", 1)[1]
registry = section(manager, "function action(code, title", "        function selectCursor") + section(
    manager, "function routed(text)", '        objectName: "actionRegistry"')
entries = section(re.sub(r'action\(\s+"middleTab"', 'action("middleTab"', manager), 'action("queueCopyOther"', 'action("middleTab"').rstrip().rstrip(",")
check(registry + execute + "\nfunction matchRows()" + matches + "\nfunction close()" + close_body + "\nvar running=" + running
      + ";\nvar press=" + enter.split(": ", 1)[1] + ";\n" + """
var window=this, popup=this, registry=this, registryModel=this, folder={}, bindingNames={}, query={};
var activeFileView={forceActiveFocus:()=>{}}, recent=[], previous=null, pending="", helpMode=false;
var queryPaste={invalidateScope:()=>{}}, inputMethodComposing=false, Qt={Key_Return:1, Key_Enter:2}, unavailable="busy", qsTr=x=>x;
var calls=[], dropQueue=[{}], panelDrop={available:true,copyOnly:false,
    enqueue:mode=>calls.push(mode),cancelQueue:()=>calls.push("cancel")};
function commands(){ return [""" + entries + """]; }
var visible=true, keyModel={commandKey:text=>text.toLowerCase()};
var actions=commands(), term="", displayed=[], selectedCode="";
function invoke(code,repeat=false){
    query.text=code;
    term=keyModel.commandKey(code);
    displayed=matchRows();
    selectedCode=displayed[0].item.code;
    if (selectedCode!==code) throw Error('unreachable '+code);
    press({key:Qt.Key_Return,isAutoRepeat:repeat});
}
for(const code of ["queueCopyOther","queueMoveOther","queueLinkOther","cancelQueuedDrops"])
    invoke(code);
invoke("queueCopyOther",true);
panelDrop.copyOnly=true;
dropQueue=[];
actions=commands();
invoke("queueMoveOther");
invoke("queueLinkOther");
invoke("cancelQueuedDrops");
panelDrop.available=false;
actions=commands();
invoke("queueCopyOther");
calls.join(",")==="copy,move,link,cancel"
""", "palette Enter through close and registry dispatch")
