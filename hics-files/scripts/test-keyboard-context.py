"""Check FileView menu routing against the actual QML functions without creating windows."""
from pathlib import Path
from PySide6.QtCore import QCoreApplication
from PySide6.QtQml import QJSEngine

qml = Path(__file__).resolve().parents[1] / "qml/Hics/Files"
view = (qml / "FileView.qml").read_text()
tree = (qml / "FolderTree.qml").read_text()


def function(source, name):
    start = source.index(f"    function {name}(")
    return source[start:source.index("\n    }", start) + 6]


app = QCoreApplication([])
engine = QJSEngine()
gallery = view.split("id: galleryViewComponent", 1)[1]
handler = gallery.split("onContextMenuRequested: ", 1)[1].split("\n            }", 1)[0] + "}"
program = function(view, "showKeyboardContext") + "\n" + function(tree, "keyboardContext")
result = engine.evaluate(program + "\nvar galleryMenu = " + handler + ";\n" + """
var root=this, switching=false, externalModalOpen=false, newFolderEditing=false;
var treeActive=true, columnsActive=false, galleryActive=false, loader={item:null};
var renameViewport=null, cursorRow=0, events=[], selected=[];
var rows=[{uri:"root/a"},{uri:"root/a/child"},{uri:"root/b"}];
var currentUri="root/b", selectedUris=["root/a/child"];
var readyTreeItem={rows,keyboardContext};
var activeDirectoryModel={busy:false,count:3,isRowSelected:i=>selected.includes(i),
                          get selectedCount(){return selected.length}};
var Qt={point:(x,y)=>({x,y})};
function indexOfUri(uri){return rows.findIndex(row=>row.uri===uri)}
function itemAtIndex(i){return null}
function mapToItem(parent,x,y){return {x,y}}
function mapFromItem(parent,x,y){return {x,y}}
function requestContext(i,x,y){events.push(rows[i].uri)}
function showContext(i,selected,x,y){events.push([i,selected,x,y])}
function expect(want,label){
    if (JSON.stringify(events)!==JSON.stringify(want))
        throw Error(label+": "+JSON.stringify(events));
    events=[];
}
showKeyboardContext();
expect(["root/a/child"],"nested selection outside cursor");
selectedUris=[];
showKeyboardContext();
expect(["root/b"],"tree cursor");
readyTreeItem=null;
showKeyboardContext();
expect([],"unloaded tree");
readyTreeItem={rows:[]};
showKeyboardContext();
expect([[-1,false,0,0]],"empty tree");
treeActive=false;
galleryActive=true;
showKeyboardContext();
expect([],"unloaded gallery");
loader.item={currentIndex:2};
galleryMenu(2,7,9);
expect([[2,false,0,0]],"select the unselected gallery cursor");
selected=[1];
galleryMenu(2,7,9);
expect([[1,true,0,0]],"preserve gallery selection");
galleryMenu(1,7,9);
expect([[1,true,7,9]],"preserve pointer anchor");
galleryActive=false;
columnsActive=true;
selected=[2];
showKeyboardContext();
expect([[2,true,0,0]],"active column");
externalModalOpen=true;
showKeyboardContext();
expect([],"modal guard");
true
""")
if result.isError() or not result.isBool() or not result.toBool():
    raise AssertionError(f"FileView context line {result.property('lineNumber').toInt()}: {result.toString()}")
print("PASS FileView keyboard context routing")
