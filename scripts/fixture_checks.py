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


def _fixture_inputs(frame):
    """Describe only names used by this check. Do not execute expressions again."""
    import ast
    import linecache
    filename = frame.f_code.co_filename
    line = frame.f_lineno
    label = f"{Path(filename).name}:{line} {frame.f_code.co_name}"
    try:
        tree = ast.parse("".join(linecache.getlines(filename)))
        call = next(n for n in ast.walk(tree) if isinstance(n, ast.Call)
                    and isinstance(n.func, ast.Name) and n.func.id == "fixture_check"
                    and n.lineno <= line <= n.end_lineno)
    except (SyntaxError, StopIteration, OSError):
        return label
    names = sorted({n.id for n in ast.walk(call) if isinstance(n, ast.Name)
                    and isinstance(n.ctx, ast.Load) and n.id in frame.f_locals})
    inputs = []
    for key in names[:8]:
        value = frame.f_locals[key]
        if any(part in key.lower() for part in ("password", "key", "secret", "token", "pin")):
            summary = "redacted"
        elif type(value) in (bool, int, float, type(None)):
            summary = str(value)
        elif type(value) in (str, bytes, list, tuple, dict, set, frozenset):
            summary = f"{type(value).__name__}[{len(value)}]"
        else:
            summary = type(value).__name__
        inputs.append(f"{key}={summary}")
    # Make the predicate identifiable without copying fixture literals to logs.
    for node in ast.walk(call):
        if isinstance(node, ast.Constant) and isinstance(node.value, (str, bytes)):
            node.value = "<literal>"
    invariant = ast.unparse(call.args[0])[:200]
    return f"{label} invariant {invariant} input ({', '.join(inputs)})"


def fixture_check(actual, relation=None, expected=True, *, invariant=None):
    """A fixture invariant that still runs under python -O. No second read or stat."""
    import operator
    import sys
    if relation is None:
        if actual:
            return
        detail = "expected truthy, actual false"
    else:
        matches = {"==": operator.eq, "!=": operator.ne, ">": operator.gt,
                   ">=": operator.ge, "<": operator.lt, "<=": operator.le,
                   "is": operator.is_, "is not": operator.is_not,
                   "in": lambda a, b: a in b, "not in": lambda a, b: a not in b}
        if matches[relation](actual, expected):
            return
        detail = f"expected {relation} {describe(expected)}, actual {describe(actual)}"
    context = _fixture_inputs(sys._getframe(1))
    if invariant:
        context = f"{invariant} ({context})"
    raise AssertionError(f"{context}: {detail}")


def verify_network_picker(transcript, case):
    """Require the current process to confirm the exact URI and capture the dialog."""
    fixture_check(transcript.splitlines().count(b"PASS: exact network picker URI"), "==", 1)
    with (case / "frame.network.png").open("rb") as frame:
        fixture_check(frame.read(8), "==", b"\x89PNG\r\n\x1a\n")
