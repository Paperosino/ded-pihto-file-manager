"""Cancel at 50% of members, then restart with only the mkdir receipt."""
import json
import os
from pathlib import Path
import signal
import subprocess
import sys
import tempfile
from urllib.parse import unquote, urlsplit
import zipfile

cli = Path(sys.argv[1]).resolve(strict=True)
with tempfile.TemporaryDirectory(prefix="extract-undo-") as directory:
    root = Path(directory)
    source = root / "in.zip"
    target = root / "out"
    data = root / "data"
    data.mkdir(mode=0o700)
    env = dict(os.environ, HOME=directory, XDG_STATE_HOME=str(root / "state"), XDG_DATA_HOME=str(data))
    with zipfile.ZipFile(source, "w") as archive:
        for i in range(1000):
            archive.writestr(str(i), f"payload{i}")
    with subprocess.Popen([cli,"--op","extract",source,target,"--json"],env=env,
                          stdout=subprocess.PIPE, stderr=subprocess.PIPE) as proc:
        try:
            rows = [json.loads(proc.stdout.readline()) for _ in range(502)]
            assert rows[-1]["event"] == "created", rows[-1]
            proc.send_signal(signal.SIGINT)
            rest, err = proc.communicate(timeout=20)
        finally:
            if proc.poll() is None:
                proc.kill()
    rows.extend(json.loads(line) for line in rest.splitlines())
    failure = rows[-1]
    op = rows[1]["op"]
    assert proc.returncode == 1 and failure["event"] == "failed", (failure,err)
    stage = Path(unquote(urlsplit(failure["staging"]).path))
    assert not target.exists() and stage.parent == root, stage
    created = {Path(unquote(urlsplit(row["uri"]).path)) for row in rows if row["event"]=="created"}
    assert 500 <= len(created) < 1000 and set(stage.iterdir()) == created, len(created)
    for path in created:
        assert path.read_text()==f"payload{path.name}", path

    def undo(expected):
        result = subprocess.run([cli,"--op","undo-extract",op,"--json"],env=env,
                                capture_output=True,timeout=20)
        assert result.returncode == expected, (result.stdout,result.stderr)
        return json.loads(result.stdout)

    held = root/"held"
    stage.rename(held)
    stage.mkdir()
    (stage/"foreign").write_text("keep")
    undo(1)
    assert (stage/"foreign").read_text()=="keep", stage
    stage.rename(root/"foreign")
    held.rename(stage)
    receipt = undo(0)
    assert receipt["event"]=="rolled_back" and receipt["extraction"]==op, receipt
    assert not stage.exists() and not target.exists(), receipt
    saved, = (data/"Trash/files").iterdir()
    assert {p.name for p in saved.iterdir()}=={p.name for p in created}, saved
    assert (saved/"0").read_bytes()==b"payload0", saved
    undo(1)
    print("PASS cancelled extraction restored namespace, rejected substitution and repeat")
