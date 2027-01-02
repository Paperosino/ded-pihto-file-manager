"""Generate large fixtures on disk only inside the caller's temporary directory."""
import io
import subprocess
import zipfile

from PIL import Image


def exercise(root, helper, require):
    def decode(path):
        with path.open("rb") as source:
            result = subprocess.run([helper, "--thumbnail-source"], stdin=source, timeout=5, stdout=subprocess.PIPE)
        reply = result.stdout
        isolation, payload = reply.split(b"\n", 1)
        require(result.returncode == int(payload.startswith(b"E:")), result.returncode)
        require(b"seccomp" in isolation and b"landlock" in isolation, isolation)
        return payload

    for fmt in ("JPEG", "PNG", "WEBP"):
        path = root / ("large." + fmt.lower())
        Image.new("RGB", (4000, 3000), "lime").save(path, fmt)
        dimensions, tag, png = decode(path).split(b"\n", 2)
        require(tag == b"P" and b"4000" in dimensions and b"3000" in dimensions, dimensions)
        with Image.open(io.BytesIO(png)) as thumb:
            require(thumb.size == (256, 192) and thumb.convert("RGB").getpixel((30, 30))[1] > 240, fmt)

    bomb = root / "bomb.png"
    Image.new("1", (20000, 10000)).save(bomb)
    require(decode(bomb) == b"E:image_too_large\n", "PNG bomb")

    svg = root / "external.svg"
    svg.write_text('<svg xmlns="http://www.w3.org/2000/svg"><image href="https://example.invalid/a"/></svg>')
    archive = root / "many.zip"
    with zipfile.ZipFile(archive, "w") as z:
        for index in range(10000):
            z.writestr(str(index), b"")
    document = root / "plain.docx"
    with zipfile.ZipFile(document, "w") as z:
        z.writestr("[Content_Types].xml",
                   '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
                   '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
                   '<Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>')
        z.writestr("_rels/.rels",
                   '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
                   '<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>')
        z.writestr("word/document.xml",
                   '<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">'
                   '<w:body><w:p><w:r><w:t>Fixture</w:t></w:r></w:p></w:body></w:document>')
    first = root / "first.png"
    second = root / "second.png"
    first.symlink_to(second)
    second.symlink_to(first)
    import errno
    try:
        first.stat()
    except OSError as error:
        require(error.errno == errno.ELOOP, "unexpected symlink failure")
    else:
        raise ValueError("cycle missing")
    for path in (svg, archive, document):
        require(decode(path) == b"E:unsupported\n", path.name)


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


def media_cases(root, decode, check, ff):
    raw = root/"camera.nef"
    with raw.open("wb") as stream:
        stream.write(nef())
        row = b"\x00\x08"*8256
        for _ in range(5504):
            stream.write(row)
    im,dims,_ = decode(raw)
    check(dims==b"D:4128:2752" and im.width>im.height,dims)
    print("PASS NEF")
    ff("-f","lavfi","-i","sine=frequency=440:duration=1","tone.mp3")
    source = root / "lime.png"
    Image.new("RGB", (160, 96), "lime").save(source)
    heic = root / "lime.heic"
    subprocess.run(["heif-enc", "-o", heic, source], check=True, timeout=15, capture_output=True)
    check(heic.read_bytes()[4:12] == b"ftypheic", "expected HEIC")
    image, _, _ = decode(heic)
    check(image.width > image.height and image.getpixel((30, 30))[1] > 220, "HEIC pixels")
    print("PASS HEIC")
    locked = root / "locked.pdf"
    subprocess.run(["gs", "-q", "-dBATCH", "-dNOPAUSE", "-sDEVICE=pdfwrite",
                    "-sOwnerPassword=fixture-owner", "-sUserPassword=fixture-reader",
                    "-sOutputFile=" + str(locked), "-c", "showpage"], check=True, timeout=12)
    check(b"/Encrypt" in locked.read_bytes(), "expected encrypted PDF")
    decode(locked, rejected=True)
    print("PASS locked PDF")
