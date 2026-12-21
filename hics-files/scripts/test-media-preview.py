"""Generate local, deterministic media. Check the installed sibling inside bwrap."""
import io
from pathlib import Path
import re
import resource
import subprocess
import sys
import tempfile
import time

from PIL import Image, ImageStat


def check(ok, detail):
    if not ok:
        raise RuntimeError(detail)


def pdf():
    objects = [b"<< /Type /Catalog /Pages 2 0 R >>",
               b"<< /Type /Pages /Count 500 /Kids [" +
               b" ".join(f"{n} 0 R".encode() for n in range(4,504)) + b"] >>"]
    stream = b"1 0 0 rg 0 0 595 842 re f"
    objects.append(b"<< /Length %d >>\nstream\n"%len(stream)+stream+b"\nendstream")
    objects.extend([b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << >> /Contents 3 0 R >>"]*500)
    buf = bytearray(b"%PDF-1.4\n")
    offsets = []
    for i, obj in enumerate(objects,1):
        offsets.append(len(buf))
        buf.extend(f"{i} 0 obj\n".encode()+obj+b"\nendobj\n")
    start = len(buf)
    buf.extend(b"xref\n0 504\n0000000000 65535 f \n")
    for offset in offsets:
        buf.extend(f"{offset:010d} 00000 n \n".encode())
    buf.extend(f"trailer\n<< /Size 504 /Root 1 0 R >>\nstartxref\n{start}\n%%EOF\n".encode())
    return buf


def decode(path):
    helper = Path(sys.argv[1]).resolve().with_name("hics-fm-media")
    args = ["bwrap","--unshare-all","--die-with-parent","--new-session",
            "--ro-bind","/usr","/usr","--ro-bind-try","/lib","/lib","--ro-bind-try","/lib64","/lib64",
            "--proc","/proc","--dev","/dev","--ro-bind",helper,"/helper",
            "--clearenv","--setenv","HICS_FM_PREVIEW_BWRAP","1","--","/helper","--thumbnail-source"]
    with path.open("rb") as source:
        run = subprocess.run(args, stdin=source, capture_output=True, timeout=8)
    check(run.returncode==0,(path,run.returncode,run.stdout[:64],run.stderr[:300]))
    level, dims, kind, png = run.stdout.split(b"\n",3)
    check(level==b"S:bwrap+seccomp+landlock" and kind==b"P" and len(png)<524288,(level,kind))
    im = Image.open(io.BytesIO(png))
    check(im.format=="PNG" and max(im.size)<=256,im.size)
    return im.convert("RGB"), dims, run.stderr


def nef():
    # Uncompressed Nikon TIFF/EP, 45 MP Bayer plane, without any preview IFD.
    import struct
    pack = lambda fmt,*vals: struct.pack("<"+fmt,*vals)
    w,h=8256,5504
    tags={256:(4,w),257:(4,h),258:(3,16),259:(3,1),262:(3,32803),
          271:(2,b"NIKON CORPORATION\0"),272:(2,b"NIKON D850\0"),
          273:(4,4096),277:(3,1),278:(4,h),279:(4,2*w*h),284:(3,1),
          33421:(3,pack("HH",2,2)),33422:(1,bytes([0,1,1,2]))}
    header=bytearray(b"II*\0"+pack("IH",8,len(tags)))
    extra=bytearray()
    for tag,(kind,val) in sorted(tags.items()):
        if isinstance(val,int):
            val=pack("H" if kind==3 else "I",val)
        header.extend(pack("HHI",tag,kind,len(val)//{1:1,2:1,3:2,4:4}[kind]))
        if len(val)>4:
            header.extend(pack("I",1024+len(extra)))
            extra.extend(val)
        else:
            header.extend(val.ljust(4,b"\0"))
    return (header.ljust(1024,b"\0")+extra).ljust(4096,b"\0")

def run_cases(root):
    p = root/"a.pdf"
    p.write_bytes(pdf())
    start = time.monotonic()
    im,dims,log = decode(p)
    elapsed = time.monotonic()-start
    dpi = float(re.search(rb"first page ([0-9.]+) dpi",log)[1])
    check(abs(dpi-72*256/842)<0.001 and dims==b"D:181:256" and im.getpixel((90,125))==(255,0,0),(dims,dpi))
    print("PDF",elapsed,"s",resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss,"KiB",dpi,"dpi")
    print("PASS PDF500")

    raw = root/"camera.nef"
    with raw.open("wb") as stream:
        stream.write(nef())
        row = b"\x00\x08"*8256
        for _ in range(5504):
            stream.write(row)
    im,dims,_ = decode(raw)
    print("RAW",dims,resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss,"KiB")
    check(dims==b"D:4128:2752" and im.width>im.height,dims)
    print("PASS NEF")

    def ff(*args):
        subprocess.run(["ffmpeg","-nostdin","-v","error",*args],cwd=root,check=True,timeout=15)

    def video(name, duration, color, *args):
        ff("-f","lavfi","-i",f"color={color}:s=320x180:d={duration}:r=25",
           *args,"-threads","1","-c:v","libx264",name)

    filters = ["-vf","drawbox=color=red:t=fill:enable='lt(t,0.2)'"]
    video("short.mp4",1,"blue",*filters)
    video("long.mp4",4,"blue",*filters)
    ff("-display_rotation","90","-i","long.mp4","-c","copy","rotate.mp4")
    short = decode(root/"short.mp4")[0]
    long = decode(root/"rotate.mp4")[0]
    check(short.width>short.height and short.getpixel((50,50))[0]>225,short.size)
    check(long.height>long.width and long.getpixel((50,50))[2]>225,long.size)
    print("PASS rotation")
    video("pq.mp4",1,"0x707070","-x264-params","transfer=smpte2084:colorprim=bt2020:colormatrix=bt2020nc")
    video("sdr.mp4",1,"0x707070")
    pq,sdr = [ImageStat.Stat(decode(root/name)[0]).mean[0]/255 for name in ("pq.mp4","sdr.mp4")]
    print("PQ",pq,"SDR",sdr)
    check(.35<=pq<=.65 and abs(pq-sdr)>.03,pq)
    print("PASS PQ")
    ff("-f","lavfi","-i","sine=frequency=440:duration=1","tone.mp3")
    Image.new("RGB",(120,120),"lime").save(root/"cover.jpg")
    ff("-i","tone.mp3","-i","cover.jpg","-map","0:a","-map","1","-c","copy",
       "-disposition:v","attached_pic","covered.mp3")
    cover = decode(root/"covered.mp3")[0]
    spectrum = decode(root/"tone.mp3")[0]
    check(cover.getpixel((60,60))[1]>240 and max(ImageStat.Stat(spectrum).var)>1,cover.size)
    print("PASS APIC")


def viewport(root):
    import os
    os.environ.update(QT_QPA_PLATFORM="offscreen", QT_QUICK_BACKEND="software")
    from PySide6.QtCore import QUrl, QEventLoop, QDeadlineTimer, QEvent
    from PySide6.QtGui import QGuiApplication
    from PySide6.QtQml import QQmlApplicationEngine

    app = QGuiApplication([])
    engine = QQmlApplicationEngine()
    for i in range(10):
        Image.new("RGB",(256,256),(i*25,100,200)).save(root/f"{i}.png")
    component = Path("qml/Hics/Files/ViewportImage.qml").resolve()
    (root/component.name).write_bytes(component.read_bytes())
    main = root/"Run.qml"
    main.write_text("""import QtQuick
Window {
    visible: true
    width: 640
    height: 64
    ListView {
        id: list
        anchors.fill: parent
        orientation: ListView.Horizontal
        model: 5000
        cacheBuffer: 1280
        delegate: ViewportImage {
            required property int index
            width: 64
            height: 64
            inViewport: x + width > list.contentX && x < list.contentX + list.width
            thumbnailSource: Qt.resolvedUrl((index % 10) + ".png?row=" + index)
        }
    }
    function step(n) {
        list.contentX = n * 64
        list.forceLayout()
    }
    function settled(n) {
        for (let i=n; i<n+10; i++) {
            const item = list.itemAtIndex(i)
            if (!item || item.status !== Image.Ready) return false
        }
        for (let i=n-10; i<n; i++) {
            const old = list.itemAtIndex(i)
            if (old && (old.status !== Image.Null || old.source.toString() !== "")) return false
        }
        return true
    }
}""")
    engine.load(QUrl.fromLocalFile(str(main)))
    window = engine.rootObjects()[0]
    def rss():
        return int(Path("/proc/self/statm").read_text().split()[1])*os.sysconf("SC_PAGE_SIZE")
    maximum = 0
    for start in range(0,5000,10):
        before = time.monotonic()
        window.step(start)
        until = QDeadlineTimer(500)
        while not window.settled(start):
            check(not until.hasExpired(),f"timeout at {start}")
            app.processEvents(QEventLoop.ProcessEventsFlag.WaitForMoreEvents,10)
        app.sendPostedEvents(None, QEvent.Type.DeferredDelete)
        maximum = max(maximum,time.monotonic()-before)
        if start==1000:
            baseline=rss()
    growth=rss()-baseline
    print("5000 rows, max seconds",maximum,"RSS delta",growth)
    check(maximum<=.5 and growth<16*1024*1024,growth)
    window.close()
    print("PASS viewport")


if __name__=="__main__":
    with tempfile.TemporaryDirectory() as directory:
        run_cases(Path(directory))
        viewport(Path(directory))
