"""Independent encrypted ZIP interoperability check. Uses synthetic data only."""
import pathlib
import subprocess
import sys
import zipfile

base = pathlib.Path(sys.argv[1])
mode = sys.argv[2]
home = base / "home"
leaf = "Project/" + "a" * 216 + ".txt"
data = bytes(range(256)) * 16
if mode == "setup":
    (home / "Project/empty").mkdir(parents=True)
    (home / leaf).write_bytes(data)
    sys.exit()

archive = home / "Project.zip"
with zipfile.ZipFile(archive) as z:
    if sorted(z.namelist()) != sorted(["Project/", "Project/empty/", leaf]):
        sys.exit("public directory mismatch")
    entry = z.getinfo(leaf)
    method = 0 if mode == "aes-store" else 8
    if not entry.flag_bits & 1 or entry.compress_type != 99 or entry.CRC or (
        b"\x01\x99\x07\0\x02\0AE\x03" + method.to_bytes(2, "little")
    ) not in entry.extra:
        sys.exit("wrong AE-2 method")
if subprocess.run(["7z", "t", "-pwrong", archive], capture_output=True, timeout=15).returncode == 0:
    sys.exit("wrong password accepted")
subprocess.run(["7z", "x", "-pfixture", "-o" + str(base / "out"), archive],
               check=True, timeout=15, stdout=subprocess.DEVNULL)
for root in [home, base / "out"]:
    if (root / leaf).read_bytes() != data or list((root / "Project/empty").iterdir()):
        sys.exit("tree mismatch")
print("PASS independent 7z, long leaf, empty directory, AE-2", method)
