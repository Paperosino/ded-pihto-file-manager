"""Diagnostics for synthetic, private GUI fixtures. Never print raw payloads."""
import hashlib
from pathlib import Path


def describe(value):
    if isinstance(value, bytes):
        return f"bytes[{len(value)}] sha256={hashlib.sha256(value).hexdigest()}"
    if isinstance(value, str):
        return describe(value.encode("utf-8", "surrogatepass")).replace("bytes", "string", 1)
    if isinstance(value, Path):
        return describe(str(value))
    if isinstance(value, (tuple, list)):
        sample = ", ".join(describe(item) for item in value[:5])
        return f"{type(value).__name__}[{len(value)}]({sample})"
    if isinstance(value, (dict, set, frozenset)):
        return f"{type(value).__name__}[{len(value)}] {describe(repr(value))}"
    if isinstance(value, (int, float, bool, type(None))):
        return repr(value)
    return type(value).__name__


def expect_equal(actual, expected, *, case):
    """Operands are evaluated exactly once, including stream reads and stat calls."""
    if actual != expected:
        raise AssertionError(f"{case}: expected {describe(expected)}, actual {describe(actual)}")
