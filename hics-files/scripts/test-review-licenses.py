import tempfile
import unittest
from pathlib import Path

from review_licenses import review


class NoticeReview(unittest.TestCase):
    def test_exact_bytes_and_scope(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            stage = root / "pkg"
            stage.mkdir()
            expression = "MIT OR Apache-2.0"
            graph = {"packages": [dict(id="demo", license=expression,
                                       manifest_path=str(root / "Cargo.toml"))]}
            (root / "LICENSE-MIT").write_bytes(b"mit")
            (root / "NOTICE").write_bytes(b"notice")
            (root / "font-LICENSE").write_bytes(b"font")
            (stage / "copy").write_bytes(b"mit")
            (stage / "other").write_bytes(b"notice\n")
            (stage / "link").symlink_to(root / "NOTICE")
            with self.assertRaisesRegex(ValueError, "missing staged"):
                review(graph, stage, root)
            (stage / "hics-fm-app").write_bytes(b"app")
            report = review(graph, stage, root)
            notices = report["cargo_declarations"][expression][0]["notices"]
            self.assertEqual([(n["file"], n["exact_matches"]) for n in notices],
                             [("LICENSE-MIT", ["copy"]), ("NOTICE", [])])
            self.assertEqual(report["fonts"][0]["exact_matches"], [])


if __name__ == "__main__":
    unittest.main()
