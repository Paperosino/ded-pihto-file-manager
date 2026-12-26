"""Fresh benchmark profile with the first-run question already declined."""
from pathlib import Path


def decline_telemetry(profile):
    # The measurements need keyboard focus on the view from the first frame.
    # Only create a new directory in the caller's disposable XDG root.
    folder = Path(profile) / "CONFIG" / "hics-fm"
    folder.mkdir(mode=0o700, parents=True, exist_ok=False)
    with (folder / "config.toml").open("x", encoding="utf-8") as config:
        config.write("version = 1\n[telemetry]\nenabled = false\n")
