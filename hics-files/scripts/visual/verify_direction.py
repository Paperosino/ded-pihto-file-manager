"""Exercise both directions and bind two independently captured ordinary scenes."""
from pathlib import Path
import subprocess
import sys

from direction import capture_series, require
from freshness import record

if __name__ == "__main__":
    binary, output = (Path(arg).resolve() for arg in sys.argv[1:])
    output.mkdir()
    folder = Path(__file__).parent
    subprocess.run([sys.executable,"-B",folder/"test_direction.py"],check=True)
    capture_series(binary, [(output/locale, locale) for locale in ("ru","en","ar")])
    run = output/"sample"
    subprocess.run([sys.executable,"-B",folder/"run.py","--binary",binary,"--output",run,
                    "--locale","ru","--cases","VIEWS","COPY"],check=True)
    require(set(record(run,binary,"ru")["frames"]) == {"VIEWS","COPY"}, "missing scene")
    print("PASS fresh VIEWS COPY")
