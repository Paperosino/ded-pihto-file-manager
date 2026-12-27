#!/usr/bin/env python3
"""Test the shipped pre-Qt parser entry point, including its byte budget."""
import io
import json
import os
import re
from pathlib import Path
import tempfile
import subprocess
import sys
import zipfile
from index_frames import receive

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


def search(binary, gui, ext, payload, term):
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        src = root / "files"
        src.mkdir()
        target = src / ("sample." + ext)
        target.write_bytes(payload)
        env = dict(HOME=tmp, TMPDIR=tmp, PATH=os.defpath, LANG="C.UTF-8")
        for key in ("STATE", "CONFIG", "DATA", "CACHE"):
            env["XDG_" + key + "_HOME"] = str(root / key)
        trace = ["strace", "-ff", "-s512", "-e", "trace=execve,prctl,prlimit64", "-o", root / "trace", binary]
        query = "content:" + term
        if gui:
            request = json.dumps([src.as_uri(), query, False]).encode()
            # EOF cancels live indexing. Keep stdin open through the first frame.
            with subprocess.Popen(trace + ["--hics-index-worker"], env=env,
                                  stdin=subprocess.PIPE, stdout=subprocess.PIPE) as proc:
                try:
                    proc.stdin.write(len(request).to_bytes(4, "little") + request)
                    proc.stdin.flush()
                    result = {"rows": receive(proc)}
                finally:
                    proc.stdin.close()
                    try:
                        proc.wait(timeout=5)
                    except subprocess.TimeoutExpired:
                        proc.kill()
                        proc.wait()
                        raise
                if proc.returncode:
                    raise RuntimeError(("index worker exit", proc.returncode))
        else:
            result = json.loads(subprocess.run(trace + ["--search", query, "--path", src, "--json"],
                                               env=env, check=True, capture_output=True,
                                               timeout=20).stdout)
        if [row["uri"] for row in result["rows"]] != [target.as_uri()]:
            raise RuntimeError((binary.name, ext, result))
        launches = {p: p.read_text() for p in root.glob("trace.*")}
        parent, = [p for p, text in launches.items() if f'execve("{binary}"' in text]
        # Non-dumpable parents deliberately hide child argv from strace.
        # Require a separate successful exec and the parser's resource limits.
        children = [text for p, text in launches.items() if p != parent and any(
            line.startswith("execve(") and line.endswith("= 0") for line in text.splitlines())]
        if bool(children) != (ext != "txt"):
            raise RuntimeError((binary.name, ext, "unexpected parser process count", len(children)))
        for text in children:
            if ("prctl(PR_SET_DUMPABLE, SUID_DUMP_DISABLE) = 0" not in text
                    or "+++ exited with 0 +++" not in text or not all(
                        re.search(r"prlimit64\(0, RLIMIT_" + key + r", (?!NULL)[^\n]+, NULL\) = 0", text)
                        for key in ("CORE", "DATA"))):
                raise RuntimeError((binary.name, ext, "parser protection or exit missing"))
        print("PASS document search", binary.name, ext)


if len(sys.argv) == 3:
    for binary, gui in ((Path(sys.argv[1]).resolve(), True), (Path(sys.argv[2]).resolve(), False)):
        search(binary, gui, "txt", b"findable", "findable")
        search(binary, gui, "docx", document.getvalue(), "findable")
        search(binary, gui, "pdf", single_page_pdf(), "SearchableText")
