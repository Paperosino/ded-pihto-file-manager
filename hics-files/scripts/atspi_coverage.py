"""In-process §9 coverage. A log message from a child cannot satisfy a case."""
KEYBOARD = frozenset(f"K-{i:02}" for i in range(1, 16))
MOUSE = frozenset(f"M-{i:02}" for i in range(1, 16))
# These journeys run with the pointer suite's fresh profile and focused table.
STARTUP = frozenset(("K-01", "K-11", "K-12"))


class Coverage:
    def __init__(self):
        self.done = set()

    def mark(self, rtl, *cases):
        for case in cases:
            if type(rtl) is not int or rtl not in (0, 1) or case not in KEYBOARD | MOUSE:
                raise ValueError("invalid AT-SPI scenario")
            if (rtl, case) in self.done:
                raise ValueError(f"duplicate AT-SPI scenario {case} direction {rtl}")
            self.done.add((rtl, case))

    def verify(self, keys_only, *, directions=(0, 1)):
        cases = KEYBOARD - STARTUP if keys_only else MOUSE | STARTUP
        expected = {(rtl, case) for rtl in directions for case in cases}
        if self.done != expected:
            raise RuntimeError(f"AT-SPI coverage mismatch {sorted(self.done ^ expected)}")


coverage = Coverage()
