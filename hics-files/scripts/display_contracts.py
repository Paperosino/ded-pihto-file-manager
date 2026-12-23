"""Render production symbols and thumbnails at native and fractional scales."""
import os
from pathlib import Path
import subprocess as sp
import sys
import tempfile
import time
import xml.etree.ElementTree as ET

from delegate_budget import LIMIT, delegate_bindings, reactive, verify
from presentation_contracts import QML, parse, require, rejects

SCENE = b"""
import QtQuick
import Hics.Files 1.0
Window {
    visible: true
    width: 144
    height: 80
    color: "white"
    property string glyph: "folder"
    property int extent: 32
    property bool cached: icon.layer.enabled
    property int textureWidth: icon.layer.textureSize.width
    property bool ready: picture.status === Image.Ready
    property bool admitted: true
    property bool released: picture.status === Image.Null && !picture.source.toString().length
    property int edge: picture.sourceSize.width
    property int scaleValue: Theme.scaled(20)
    property color primaryValue: Theme.primary
    HeaderCell {
        x: 0; y: 58; width: 144; height: 20.25
        active: false; secondary: false; descending: false
        field: 0; text: ""
    }
    MaterialIcon {
        id: icon
        x: 8; y: 8
        width: extent
        height: extent
        font.pixelSize: extent
        symbol: glyph
        color: Theme.primary
    }
    ViewportImage {
        id: picture
        x: 72; y: 8
        width: extent; height: extent
        inViewport: admitted
        thumbnailSource: pictureUri
    }
}
"""


def render(scale, folder):
    from PySide6.QtCore import QPoint, QLibraryInfo, QResource, QUrl
    from PySide6.QtQuick import QQuickWindow
    from PySide6.QtGui import QGuiApplication, QImage, QColor
    from PySide6.QtQml import QQmlApplicationEngine
    from PySide6.QtTest import QTest
    app = QGuiApplication([])
    manifest = ET.Element('RCC')
    assets = ET.SubElement(manifest,'qresource',prefix='/hics/files')
    for font in ['GoogleSansFlex.ttf','MaterialSymbolsRounded.ttf']:
        ET.SubElement(assets,'file',alias='fonts/'+font).text = str(Path('data/fonts',font).resolve())
    ET.ElementTree(manifest).write(folder/'fonts.qrc')
    rcc = Path(QLibraryInfo.path(QLibraryInfo.LibraryExecutablesPath))/'rcc'
    sp.run([rcc,'--binary',folder/'fonts.qrc','-o',folder/'fonts.rcc'],check=True)
    require(QResource.registerResource(str(folder/'fonts.rcc')),'fonts')
    png = QImage(512,512,QImage.Format_RGB32)
    png.fill(QColor('green'))
    require(png.save(str(folder/'tile.png')),'fixture')
    engine = QQmlApplicationEngine()
    issues = []
    engine.warnings.connect(lambda warnings: issues.extend(w.toString() for w in warnings))
    engine.addImportPath(str(QML.parents[1]))
    ctx = engine.rootContext()
    ctx.setContextProperty("pictureUri",QUrl.fromLocalFile(str(folder/'tile.png')))
    ctx.setContextProperty('hicsReducedMotion',True)
    ctx.setContextProperty('hicsPalette',{'colours':{'primary':'#ff0000'}})
    ctx.setContextProperty('hicsPreferences',{'uiScale':150,'themeMode':0,'compactRows':False})
    engine.loadData(SCENE,QUrl('file:///DisplayProbe.qml'))
    require(len(engine.rootObjects())==1,str(issues))
    window = engine.rootObjects()[0]
    require(isinstance(window,QQuickWindow),"expected Qt Quick scene")
    def wait(prop):
        end=time.monotonic()+4
        while not window.property(prop) and time.monotonic()<end:
            QTest.qWait(8)
        require(window.property(prop),f'{prop} {issues}')
    def shape(channel):
        image=window.grabWindow()
        require(image.width()==round(144*scale),f"physical width {image.width()}")
        edge=round(window.property("extent")*scale)
        require(window.property('textureWidth')==edge and window.property('edge')==edge,
                (scale,edge,window.property('textureWidth'),window.property('edge')))
        require(image.pixelColor(round(80*scale),round(16*scale)).name()=='#008000','thumbnail pixels')
        pixels=set()
        for x in range(edge):
            for y in range(edge):
                color=image.pixelColor(round(8*scale)+x,round(8*scale)+y)
                if color.green()<130 and (color.red() if channel=='red' else color.blue())>200:
                    pixels.add((x,y))
        require(len(pixels)>edge, f"missing symbol {channel}")
        return pixels
    wait('ready')
    require(window.property('scaleValue')==30,'scale delegation')
    if scale.is_integer():
        QTest.mouseMove(window,QPoint(16,65))
        frame=window.grabWindow()
        stripe=[y for y in range(int(74*scale),frame.height())
                if frame.pixelColor(int(128*scale),y).name()!='#ffffff']
        require(stripe==list(range(int(77*scale),int(78*scale))),f'underline: {stripe}')
    accelerated = os.environ.get('HICS_TEST_ICON_LAYER') == '1'
    if accelerated:
        wait('cached')
    first=shape('red')
    window.setProperty('glyph','close')
    if accelerated:
        require(not window.property('cached'),'old symbol retained')
        wait('cached')
    require(shape('red')!=first,'stale icon')
    ctx.setContextProperty('hicsPalette',{'colours':{'primary':'#0000ff'}})
    if accelerated:
        require(not window.property('cached'),'old palette retained')
        wait('cached')
        shape('blue')
    window.setProperty('extent',48)
    if accelerated:
        require(not window.property('cached'),'old size retained')
        wait('cached')
    wait('ready')
    require(len(shape('blue'))>len(first)//2,'palette replacement')
    window.setProperty('admitted',False)
    wait('released')
    window.setProperty('admitted',True)
    wait('ready')
    shape('blue')
    # Inject only the screen signal, including a change at the decode ceiling.
    # This exercises the production invalidation handler without two monitors.
    source=(QML/"ViewportImage.qml").read_text()
    require(source.count("previewImage.Screen.devicePixelRatio")==1,"screen dependency")
    source=source.replace("previewImage.Screen.devicePixelRatio","probeRatio")
    ctx.setContextProperty("probeRatio",1.0)
    (folder/"MovingImage.qml").write_text(source)
    moving=SCENE.replace(b"ViewportImage {",b"MovingImage {")
    if accelerated:
        icon=(QML/"MaterialIcon.qml").read_text()
        require(icon.count("glyph.Screen.devicePixelRatio")==1,"icon screen dependency")
        (folder/"MovingIcon.qml").write_text(icon.replace("glyph.Screen.devicePixelRatio","probeRatio"))
        moving=moving.replace(b"MaterialIcon {",b"MovingIcon {")
    engine.loadData(moving,QUrl.fromLocalFile(str(folder/"Moving.qml")))
    require(len(engine.rootObjects())==2,str(issues))
    window.close()
    window=engine.rootObjects()[1]
    wait('ready')
    for size,ratio in ((32,2.0),(300,1.0)):
        window.setProperty('extent',size)
        wait('ready')
        if accelerated:
            wait('cached')
        ctx.setContextProperty('probeRatio',ratio)
        if accelerated:
            require(not window.property('cached'),'old density retained')
            require(window.property('textureWidth')==size*ratio,'old icon texture size')
        require(window.property('released'),'screen change retained previous pixels')
        wait('ready')
        require(window.property('edge')==min(256,size*ratio),'wrong replacement size')
    if accelerated:
        wait('cached')
        print('PASS accelerated icon invalidation')
    require(not issues,str(issues))
    window.close()
    print('PASS display',scale)


def main():
    if sys.argv[1:] == ['--layer']:
        sp.run([sys.executable,'-B',__file__,'1'],check=True,timeout=45,
               env=dict(os.environ,QT_QPA_PLATFORM='offscreen',QT_QUICK_BACKEND='rhi',
                        QSG_RHI_BACKEND='opengl',QT_SCALE_FACTOR='1',HICS_TEST_ICON_LAYER='1'))
        return
    if len(sys.argv)>1:
        with tempfile.TemporaryDirectory() as work:
            render(float(sys.argv[1]),Path(work))
        return
    with tempfile.TemporaryDirectory() as work:
        sample = Path(work)/'Alias.qml'
        sample.write_text('import QtQuick\nItem { id: row; required property string uri; '
                          'readonly property alias reference: row.uri; '
                          'readonly property string copy: row.uri }')
        require(delegate_bindings({},parse(sample)[0])==['copy'],'alias versus expression')
    from qml_inventory import inspect
    for component in ('MenuOption', 'MenuPlate'):
        require(inspect(Path('qml/Hics/Files') / (component + '.qml')) == (0, 0, 0, 0),
                component + ': structural regression')
    rows={'sample':[str(i) for i in range(LIMIT)]}
    verify(rows,{})
    rows['sample'].append('overflow')
    rejects(verify,rows,{})
    require(reactive({'width':[{'value':{'code':'root.width'}}],
                      'enabled':[{'value':{'code':'true'}}]})==['width'],'binding classification')
    sp.run([sys.executable,'-B','scripts/delegate_budget.py','--strict'],check=True)
    for ratio in ('1','1.5','2'):
        sp.run([sys.executable,'-B',__file__,ratio],check=True,timeout=35,
               env=dict(os.environ,QT_QPA_PLATFORM='offscreen',QT_QUICK_BACKEND='software',
                        QT_SCALE_FACTOR=ratio,QT_SCALE_FACTOR_ROUNDING_POLICY='PassThrough'))


if __name__ == '__main__':
    main()
