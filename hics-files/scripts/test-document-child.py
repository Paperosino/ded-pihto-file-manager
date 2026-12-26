#!/usr/bin/env python3
"""Test the shipped pre-Qt parser entry point, including its byte budget."""
import io
import subprocess
import sys
import zipfile

def parse(ext, data):
    return subprocess.run([sys.argv[1], "--hics-document-text", ext],
                          input=data, capture_output=True, timeout=2)

document = io.BytesIO()
with zipfile.ZipFile(document, 'w') as archive:
    archive.writestr("word/document.xml", "<w:p><w:t>find</w:t><w:t>able</w:t></w:p>")
ok = parse("docx", document.getvalue())
assert ok.returncode == 0 and b"findable" in ok.stdout, (ok.returncode, ok.stdout[:50], ok.stderr[:120])
for ext, data in [("docx", b"x" * (8 * 1024 * 1024 + 1)), ("pdf", b"broken")]:
    bad = parse(ext, data)
    assert bad.returncode == 1 and not bad.stdout, (ext, len(data), bad.returncode, bad.stdout[:50])

def single_page_pdf():
    """Independent PDF producer. Offsets and stream length are exact byte counts."""
    stream = b"BT /F1 12 Tf 25 100 Td (SearchableText) Tj ET"
    objects = [
        b"<< /Type /Catalog /Pages 2 0 R >>",
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 300] "
        b"/Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>",
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica "
        b"/Encoding << /Type /Encoding /BaseEncoding /WinAnsiEncoding /Differences [65 /A] >> >>",
        b"<< /Length %d >>\nstream\n%s\nendstream" % (len(stream), stream),
    ]
    doc = bytearray(b"%PDF-1.4\n")
    offsets = []
    for index, obj in enumerate(objects, 1):
        offsets.append(len(doc))
        doc.extend(b"%d 0 obj\n%s\nendobj\n" % (index, obj))
    xref = len(doc)
    doc.extend(b"xref\n0 6\n0000000000 65535 f \n")
    for offset in offsets:
        doc.extend(b"%010d 00000 n \n" % offset)
    doc.extend(b"trailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n%d\n%%%%EOF\n" % xref)
    return bytes(doc)


pdf = parse("pdf", single_page_pdf())
assert pdf.returncode == 0 and b"SearchableText" in pdf.stdout, (pdf.returncode, pdf.stdout[:50])
print("PASS document child: DOCX, PDF font encoding, oversized DOCX and malformed PDF rejected normally")
