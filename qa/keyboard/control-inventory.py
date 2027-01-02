"""Cross-check control callbacks per QML file against the Qt code model."""
from collections import Counter
from pathlib import Path
import sys

from equivalence import build_info, load_sources, parse_entries

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
from presentation_contracts import objects, parse, require


def main():
    sources = load_sources(ROOT)
    totals = Counter()
    for name, text in sources.items():
        expected = Counter()
        for root in parse(ROOT / name):
            for obj in objects(root):
                for signal, bindings in obj["bindings"].items():
                    if signal == "onActivated" and obj["name"].split(".")[-1] == "Shortcut":
                        continue
                    if signal in ("onActivated", "onValueModified", "onToggled"):
                        expected[signal] += len(bindings)
        actual = Counter(entry.handler for entry in parse_entries(build_info(name, text))
                         if entry.handler in ("onActivated", "onValueModified", "onToggled"))
        require(expected == actual, f"{name}: Qt {expected}, inventory {actual}")
        totals.update(expected)
    require(len(totals) == 3, f"missing control family: {totals}")
    print(f"PASS Qt control inventory across {len(sources)} files: {totals}")


if __name__ == "__main__":
    main()
