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
    prepare_config(Path(sys.argv[1]))
