"""Carry Arabic direction evidence through the existing SSH and JUnit transport."""
import base64
import hashlib
import json
import re

FILES = {f"{side}-{scene}.{suffix}" for side in ("ltr", "rtl")
         for scene in ("list", "copy") for suffix in ("png", "json")} | {"ltr.locale", "rtl.locale"}


def collect(folder, binary):
    manifest = json.loads((folder / "manifest.json").read_text())
    policy = json.loads((folder / "rtl-review/policy.json").read_text())
    if policy["suite"] != "rtl-ar" or policy["status"] != "PASS" or policy["blockers"]:
        raise ValueError("unsuccessful Arabic comparison")
    with binary.open("rb") as stream:
        manifest["application"] = hashlib.file_digest(stream, "sha256").hexdigest()
    return dict(manifest=manifest, reference=policy["reference"],
                data={name: base64.b64encode((folder / name).read_bytes()).decode() for name in sorted(FILES)})


def unpack(evidence):
    try:
        manifest = evidence["manifest"]
        if (manifest["locale"] != "ar" or not manifest["qml"]
                or not all(re.fullmatch("[0-9a-f]{64}", manifest[k]) for k in ("binary", "application"))
                or evidence["reference"] not in ("MATCH", "DIFF", "UNREVIEWED")
                or set(manifest["files"]) != FILES or set(evidence["data"]) != FILES):
            raise ValueError("incomplete Arabic direction evidence")
        frames = {}
        for name in FILES:
            encoded = evidence["data"][name]
            if not encoded or len(encoded) > 8 * 1024 * 1024:
                raise ValueError("invalid direction file size")
            raw = base64.b64decode(encoded, validate=True)
            if hashlib.sha256(raw).hexdigest() != manifest["files"][name]:
                raise ValueError(f"changed direction evidence: {name}")
            frames[name] = raw
        return frames
    except (KeyError, TypeError) as error:
        raise ValueError("invalid Arabic direction evidence") from error
