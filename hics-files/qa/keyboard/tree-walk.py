"""Run the actual FolderTree traversal functions with deterministic listing completions."""
from pathlib import Path
from PySide6.QtCore import QCoreApplication
from PySide6.QtQml import QJSEngine

source = (Path(__file__).resolve().parents[2] / "qml/Hics/Files/FolderTree.qml").read_text()


def function(name, indent):
    start = source.index(" " * indent + f"function {name}(")
    end = source.index("\n" + " " * indent + "}", start)
    return source[start:end + indent + 2]


app = QCoreApplication([])
engine = QJSEngine()
program = "\n".join(function(name, 8) for name in (
    "stopPlan", "cancelWalk", "expandAllTree", "collapseAllTree", "limited", "advance"
))
program += "\n" + "\n".join(function(name, 4) for name in ("handleKey", "indexOfUri", "refresh"))
result = engine.evaluate(program + r"""
var treeView=this, walk=this, publish={}, Qt={ControlModifier:1, AltModifier:2, MetaModifier:4,
    NoModifier:0, ShiftModifier:8, Key_Left:10, Key_Right:11, Key_Escape:12, Key_Asterisk:13};
var Window={window:{vimMode:false}}, ListView={Contain:0}, arrowRepeat={consume:()=>false};
var interactionEnabled=true, renameEditingUri="", visible=true, transientBranches=[];
var notice="", plan=null, scheduled=false, currentIndex=0, currentUri="r/a", currentDirectory=true;
var treeProjectionRevision=0, restoring=false, lead="", rows=[], requests=[], resets=0;
function qsTranslate(_,message){return message}
function stop(){scheduled=false}
function restart(){scheduled=true}
function positionViewAtIndex(){}
function interacted(){}
function listingNeeded(uri){requests.push(uri)}
function row(uri,depth=0){return {uri,depth,directory:true,expanded:false,loading:false}}
function check(value,msg){if(!value)throw new Error(msg)}
function key(key,modifiers,repeat=false){
    return handleKey({key,modifiers,isAutoRepeat:repeat})
}
var directoryModel={
    location:"r", canonicalLocation:path=>path,
    treeSelectionLeadUri:()=>lead, treeMoveSelectionCursor:uri=>lead=uri,
    treeRowsJson:()=>JSON.stringify(rows),
    treeExpand(uri){
        const node=rows[indexOfUri(uri)];
        node.expanded=true;
        node.loading=!node.cached;
        return node.loading;
    },
    treeHover(uri){return this.treeExpand(uri)},
    treeCollapse(uri){
        if(uri==="r")rows=rows.filter(x=>x.depth===0);
        for(const node of rows)if(uri==="r"||uri===node.uri)node.expanded=false;
    },
    treeReset(){++resets;for(const node of rows)node.loading=false}
};
function tick(){check(scheduled,"missing next turn");scheduled=false;advance()}
function finish(uri,child){
    const i=indexOfUri(uri);
    check(rows[i].loading && !scheduled,"must wait for worker");
    rows[i].loading=false;
    rows[i].empty=!child;
    if(child)rows.splice(i+1,0,child);
    refresh();
}
rows=[row("r/a"),row("r/b"),{uri:"r/link",directory:false},row("r/bad")];
rows[3].failed=true;
check(!key(11,2),"Alt Right belongs to history");
check(key(11,3,true)&&!plan,"auto repeat");
check(key(11,3)&&!requests.length,"lazy");
tick();
check(requests.join()==="r/a" && !scheduled,"one in flight");
finish("r/a",row("r/a/n",1));tick();
finish("r/a/n");tick();
finish("r/b");tick();
check(!plan&&requests.join()==="r/a,r/a/n,r/b","nested, sibling, link and failure");
currentUri="r/a/n";
check(key(10,3)&&lead==="r/a"&&!rows.some(x=>x.expanded),"collapse to ancestor");
rows=[row("r/a"),row("r/ab")];requests=[];lead="";currentUri="r/a";
key(11,1);tick();finish("r/a");tick();
check(!plan&&requests.join()==="r/a","subtree boundary");
key(11,3);tick();
check(key(12,0)&&!plan&&!scheduled&&resets===1&&!rows[1].expanded,"Escape in flight");
key(11,3);tick();key(10,1);
check(!plan&&!scheduled&&resets===2&&!rows.some(x=>x.expanded),"collapse in flight");
key(11,3);directoryModel.location="other";tick();
check(!plan&&!scheduled,"changed root");directoryModel.location="r";
check(!key(Qt.Key_Asterisk,0)&&!plan,"star outside Vim");
Window.window.vimMode=true;
for (const mod of [Qt.ControlModifier,Qt.AltModifier,Qt.MetaModifier])
    check(!key(Qt.Key_Asterisk,mod)&&!plan,"reserved star modifier");
check(key(Qt.Key_Asterisk,0,true)&&!plan,"Vim star repeat");
check(key(Qt.Key_Asterisk,0)&&plan,"Vim star");key(12,0);
rows=[row("r/a"),row("r/ab"),{uri:"r/link",directory:false}];
requests=[];
check(key(Qt.Key_Asterisk,Qt.ShiftModifier)&&plan,"shifted Vim star");
tick();finish("r/a",row("r/a/n",1));tick();finish("r/a/n");tick();finish("r/ab");tick();
check(!plan&&requests.join()==="r/a,r/a/n,r/ab"&&currentUri==="r/a","Vim whole tree");
for (const node of [row("r/deep",64),row("x".repeat(131073))]){
    rows=[node];key(11,3);tick();
    check(!plan&&notice.length>0&&!node.expanded,"depth or byte limit");
}
rows=Array.from({length:257},(_,i)=>({uri:"r/"+i,depth:0,directory:true,expanded:i<256}));
key(11,3);tick();
check(!plan&&notice.length>0&&!rows[256].expanded,"directory limit");
rows=Array(100000).fill(row("r/cap"));key(11,3);tick();
check(!plan&&notice.length>0&&!rows[0].expanded,"projection limit");
rows=Array.from({length:10},(_,i)=>({uri:"r/"+i,depth:0,directory:true,expanded:true}));
requests=[];refresh();
check(requests.length===4,"bounded restoration");
finish("r/0");check(requests.length===5,"restore another on completion");
""")
if result.isError():
    raise SystemExit(f"{result.toString()} at line {result.property('lineNumber').toInt()}")
print("PASS tree walk QJSEngine model: scope, cancellation, limits, restoration")
