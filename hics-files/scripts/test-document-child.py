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
    assert bad.returncode != 0 and not bad.stdout, (ext, len(data), bad.returncode, bad.stdout[:50])
print("PASS real document child: DOCX text, 8 MiB + 1 refusal, invalid PDF")
