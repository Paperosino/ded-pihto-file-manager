"""Diagnostic tests must run on the requested build, even with old targets around."""
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import acceptance as check


class BinarySelection(unittest.TestCase):
    def test_missing_target_does_not_fall_back_to_another_build(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp).resolve()
            for mode in ("app", "cli"):
                name = "hics-fm-" + mode
                env = "HICS_FM_" + mode.upper() + "_BINARY"
                for folder in ("target/debug", "alternate/release"):
                    old = root / folder / name
                    old.parent.mkdir(parents=True, exist_ok=True)
                    old.touch()
                with patch.dict("os.environ", {"CARGO_TARGET_DIR": "alternate"}, clear=True):
                    path = check.find_binary(root, None, env, name)
                    self.assertEqual(path, root / "alternate/debug" / name)
                    self.assertTrue(check.binary_problems(path, mode))
                    self.assertEqual(check.find_binary(root, old, env, name), old)


if __name__ == "__main__":
    unittest.main()
