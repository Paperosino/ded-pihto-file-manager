"""HICS typography, spacing and shape contract. Never learn thresholds from the candidate."""
import re
from fields import TOKEN, QML

LIMITS = {
    "radius": {0, 2, 4, 8, 12, 16, 24, 28, 999},
    "font.pixelSize": {11,12,13,14,15,16,18,20,22,24,28,32,48,64},
    "spacing": {0,2,4,8,12,16,20,24,28,32,48},
    "padding": {0,2,4,8,12,16,20,24,28,32,48},
}
ROLES = {"fontHeadline":24, "fontNormal":13, "radiusDialog":28, "focusStrokeWidth":2,
         "radiusSmall":8, "radiusMedium":12, "radiusLarge":16, "spaceS":8, "spaceM":12, "spaceL":16}


def problems(text, theme=False):
    clean = TOKEN.sub(lambda m: re.sub(r"[^\n]", " ", m.group()), text)
    if theme:
        for name, value in ROLES.items():
            if not re.search(rf"\b{name}:\s*(?:scaled\()?{value}(?:\))?\s*(?:$|;)", clean, re.M):
                yield f"unexpected Theme.{name} (expected {value})"
    for m in re.finditer(r"\b(font\.pixelSize|radius|spacing|padding)\s*:\s*(-?\d+(?:\.\d+)?)\s*(?=;|\}|$)", clean,re.M):
        if float(m[2]) not in LIMITS[m[1]]:
            yield f"line {clean.count(chr(10),0,m.start())+1} {m[1]}={m[2]} outside HICS scale"


def geometry(row):
    # Only assess untransformed stable states where the role is known.
    if row["opacity"] < .99 or row["visible"][2] < 1:
        return []
    bad = []
    if row.get("part") == "ToolbarButton.qml" and row.get("button"):
        if row.get("height", 40) < 32 or row.get("width", 32) < 24:
            bad.append("toolbar target smaller than 24x32")
    if row.get("label") and row.get("text") and 0 < row.get("px",-1) < 11:
        bad.append("text below HICS 11px minimum")
    return bad


if __name__ == "__main__":
    errors = [f"{p.name}: {issue}" for p in QML.rglob("*.qml")
              for issue in problems(p.read_text(),p.name=="Theme.qml")]
    if errors:
        raise SystemExit("\n".join(errors))
    print("PASS HICS scale and theme roles")
