"""Fresh benchmark profile with the first-run question already declined."""
import os
from pathlib import Path


def motion_environment():
    mode = os.environ.get("HICS_BENCH_MOTION")
    if mode is None:
        return {}
    if mode not in ("Full", "Off"):
        raise ValueError("expected Full or Off")
    return {"HICS_BENCH_MOTION": mode, "HICS_FM_REDUCED_MOTION": str(int(mode == "Off"))}


def decline_telemetry(profile):
    prepare_config(Path(profile) / "CONFIG")


def prepare_config(root):
    # The measurements need keyboard focus on the view from the first frame.
    # Only create a new directory in the caller's disposable XDG root.
    folder = root / "hics-fm"
    folder.mkdir(mode=0o700, parents=True, exist_ok=False)
    with (folder / "config.toml").open("x", encoding="utf-8") as config:
        config.write("version = 1\n[telemetry]\nenabled = false\n")


def prepare_name_order(root):
    # Keyboard fixtures that assert specific Home/End targets must
    # not inherit directory enumeration order for tied timestamps.
    with (root / "hics-fm/views.json").open("x", encoding="utf-8") as views:
        views.write('{"version":1,"global":{"mode":"details","sortField":0,"sortDescending":false},"views":{}}\n')


if __name__ == "__main__":
    import sys
    root = Path(sys.argv[1])
    prepare_config(root)
    if sys.argv[2:] == ["--name-order"]:
        prepare_name_order(root)
