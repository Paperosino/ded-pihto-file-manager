"""Check the complete application utterance sequence, including late speech."""
import json
import sys
import xml.etree.ElementTree as ET
from pathlib import Path

speech = []
for line in Path(sys.argv[1]).read_text(encoding="utf-8").splitlines():
    event = json.loads(line)
    if event["kind"] == "speak":
        phrase = "".join(ET.fromstring(event["text"]).itertext())
        speech.append(" ".join(phrase.split()))

expected = ["Open preview button", "Your preview note text",
            "Show details button", "Back to preview button"]
if speech[:1] == ["Screen reader on."]:
    speech.pop(0)
if speech[:1] == ["Nested preview · HICS MotionLab"]:
    speech.pop(0)
if speech[-1:] == ["Screen reader off."]:
    speech.pop()
if speech != expected:
    raise SystemExit(f"Unexpected Orca speech: {speech!r}")
print("PASS Orca", speech)
