"""Check Qt DOM style bindings and the HICS defaults mirrored by Theme."""
import re
from presentation_contracts import require, rejects, objects

STYLE = re.compile(r"(?:[sS]pacing|[rR]adius|[pP]adding|[mM]argins?|[dD]uration|font\.(?:pixel|point)Size)$")
LITERAL = re.compile(r"(?<![\w.])(?:\d+(?:\.\d+)?|\.\d+)\b")
PAINT = re.compile(r"""["'](?!transparent["'])(?:#[0-9a-fA-F]{3,8}|[a-zA-Z]+)["']|Qt\.(?:rgba|hsla|hsva)\(""")
# Config/tokens.hpp: SpacingTokens, RoundingTokens and AnimDurationTokens.
SPACES = dict(XS=4, S=8, M=12, L=16, XL=20, **{"2XL":28, "3XL":32, "4XL":48})
RADII = dict(XS=4, Small=8, Medium=12, Large=16, Anchor=20, Dialog=28)
TIMES = dict(small=200, normal=400, large=600, extraLarge=1000,
             fastEffects=150, effects=200, slowEffects=300,
             fastSpatial=350, defaultSpatial=500, slowSpatial=650)


def check_value(name, code):
    if re.search(r"[cC]olor$",name):
        require(not PAINT.search(re.sub(r"""[!=]==?\s*["']\w+["']""", "", code)), f"literal paint {name}: {code}")
    if not STYLE.search(name):
        return
    # Indices, zero resets, circle geometry and two-sided insets aren't tokens.
    expression = re.sub(r"\[\d+\]|\b(?:height|width)\s*/\s*2\b|Theme\.medium\s*\*\s*2\b", "", code)
    require(not any(float(n) for n in LITERAL.findall(expression)), f"style literal {name}: {code}")


def check_modules(modules):
    root = modules["Theme"][0]["bindings"]
    def verify(key, expected):
        value = root[key][0]["value"]["code"].strip()
        require(value == expected, f"HICS {key}: {value} != {expected}")
    for key, n in SPACES.items():
        verify("space"+key, f"scaled({n})")
    for key, n in RADII.items():
        verify("radius"+key, str(n))
    for key, n in TIMES.items():
        verify(key+"Duration", f"reducedMotion ? 0 : {n}")
    verify("uiScale","uiScalePercent / 100")
    for module, parts in modules.items():
        if module == "Theme":
            continue
        for obj in objects(parts):
            for name, group in obj["bindings"].items():
                for binding in group:
                    try:
                        check_value(name,binding["value"].get("code",""))
                    except ValueError as error:
                        raise ValueError(f"{module}: {error}") from error
    for name,value in (("radius","12"),("padding","Theme.scaled(17)"),
                       ("anchors.leftMargin","parent.width + 2"),("font.pixelSize","14"),
                       ("color",'ok ? Theme.primary : "#123456"'),("duration","fast ? 20 : 80")):
        rejects(check_value,name,value)
    print("PASS HICS style bindings and token defaults")
