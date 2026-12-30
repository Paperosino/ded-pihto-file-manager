"""Fresh benchmark profile with the first-run question already declined."""
from pathlib import Path


def decline_telemetry(profile):
    prepare_config(Path(profile) / "CONFIG")


def prepare_config(root):
    # The measurements need keyboard focus on the view from the first frame.
    # Only create a new directory in the caller's disposable XDG root.
    folder = root / "hics-fm"
    folder.mkdir(mode=0o700, parents=True, exist_ok=False)
    with (folder / "config.toml").open("x", encoding="utf-8") as config:
        config.write("version = 1\n[telemetry]\nenabled = false\n")

if __name__ == "__main__":
    import sys
    root = Path(sys.argv[1])
    prepare_config(root)
    if sys.argv[2:] == ["--name-order"]:
        # Keyboard fixtures that assert specific Home/End targets must
        # not inherit directory enumeration order for tied timestamps.
        with (root / "hics-fm/views.json").open("x", encoding="utf-8") as views:
            views.write('{"version":1,"global":{"mode":"details","sortField":0,"sortDescending":false},"views":{}}\n')
