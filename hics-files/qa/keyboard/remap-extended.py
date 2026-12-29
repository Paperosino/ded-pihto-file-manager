"""Check the profile independently of QML and preserve each on-disk snapshot."""
from pathlib import Path
import sys
import tomllib


def verify(data, phase):
    if phase not in ("transfer", "reset", "restart"):
        raise ValueError("unknown phase")
    expected = {"fullscreen": ["Ctrl+H"], "hidden": ["Ctrl+Shift+H"]} if phase == "transfer" else {}
    kbd = tomllib.loads(data.decode())["kbd"]
    if (kbd["scheme"] != "default" or kbd.get("bindings", {}) != expected
            or kbd.get("disabled")):
        raise ValueError(f"{phase}: unexpected keyboard profile {kbd}")


if __name__ == "__main__":
    base, phase = Path(sys.argv[1]), sys.argv[2]
    data = (base / "config/hics-fm/config.toml").read_bytes()
    verify(data, phase)
    for name in {"transfer": ("warning", "assigned"), "reset": ("defaults",), "restart": ()}[phase]:
        frame = base / f"{phase}-{name}.png"
        with frame.open("rb") as stream:
            if stream.read(8) != b"\x89PNG\r\n\x1a\n":
                raise ValueError(f"invalid frame {frame}")
    with (base / f"{phase}.toml").open("xb") as snapshot:
        snapshot.write(data)
