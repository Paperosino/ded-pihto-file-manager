"""Build contract for the interaction table, REQ-SEL-991."""
from collections import Counter
import json
from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parents[1]


def verify(spec, mapping, qml):
    section = spec.split("### 3.7.", 1)[1].split("\n## ", 1)[0]
    labels = [line.split("|")[1].strip() for line in section.splitlines()
              if line.startswith("|")][2:]
    if not labels or len(set(labels)) != len(labels) or set(labels) != set(mapping):
        raise ValueError(f"unmapped or stale §3.7 rows: {set(labels) ^ set(mapping)}")
    component = qml.split("component ActionRegistry: QtObject {", 1)[1]
    actions = component.split("readonly property var actions: [", 1)[1].split("].concat(providerActions)", 1)[0]
    # An occurrence in a comment, shortcut, provider or dispatch call is not a registration.
    actions = re.sub(r"/\*.*?\*/", "", actions, flags=re.S)
    actions = re.sub(r"//[^\n]*", "", actions)
    codes = Counter(re.findall(r'action\(\s*"([A-Za-z0-9]+)"\s*,', actions))
    seen = set()
    for label in labels:
        required = mapping[label]
        if not isinstance(required, list) or not required:
            raise ValueError(f"no commands for {label}")
        for code in required:
            if code in seen or codes[code] != 1:
                raise ValueError(f"{label}: {code} must have one unique registry entry, got {codes[code]}")
            seen.add(code)
    return len(labels), len(seen)


def main():
    spec = (ROOT / "docs/spec/13-interaction.md").read_text()
    mapping = json.loads((ROOT / "qa/interaction/actions.json").read_text())
    qml = (ROOT / "qml/Hics/Files/HicsFileManager.qml").read_text()
    rows, commands = verify(spec, mapping, qml)
    if "--self-test" in sys.argv:
        for code in (code for values in mapping.values() for code in values):
            candidate = re.sub(rf'action\(\s*"{re.escape(code)}"\s*,',
                               f'// action("{code}",', qml, count=1)
            try:
                verify(spec, mapping, candidate)
            except ValueError as error:
                if code not in str(error):
                    raise
            else:
                raise ValueError(f"accepted absent command {code}")
    print(f"PASS interaction map rows={rows} commands={commands}")


if __name__ == "__main__":
    try:
        main()
    except (IndexError, ValueError, OSError) as exc:
        sys.exit(f"REQ-SEL-991: {exc}")
