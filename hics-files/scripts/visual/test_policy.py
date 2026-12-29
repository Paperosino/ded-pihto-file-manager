"""Mode contracts, using real PNGs and a disposable trust root."""
from contextlib import redirect_stdout
import io
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

from PIL import Image
from catalog import manifest
from policy import decide, mode, stable


class PolicyTests(unittest.TestCase):
    def test_progress_probe_is_one_complete_line(self):
        from direction import check_progress_probe

        marker = b"PASS: both progress fills rtl=1"
        check_progress_probe(b"start\n" + marker + b"\n", True)
        for data in (b"error: " + marker, marker + b"0", marker + b"\n" + marker,
                     marker + b"\nPASS: both progress fills rtl=0"):
            with self.assertRaisesRegex(ValueError, "progress probe"):
                check_progress_probe(data, True)

    def test_direction_requires_three_distinct_aligned_rows(self):
        from direction import CELLS, HEADERS, check

        def probe(name, x, y):
            box = [x, y, 50, 20]
            return dict(probe=name, opacity=1, box=box, visible=box)

        for rtl in (False, True):
            rows = []
            for i, (header, cell) in enumerate(zip(HEADERS, CELLS)):
                x = (2-i if rtl else i)*60
                rows.append(probe(header, x, 0))
                rows.extend(probe(cell, x, y) for y in (90, 30, 60))
            button = probe("placesButton", 240 if rtl else 0, 130)
            button["box"][3] = 50
            rows.append(dict(button, named=True, role=43))
            image = Image.new("RGB", (300, 200))
            check(rows, rtl, False, image)
            rows[1]["box"][1] = 95
            with self.assertRaisesRegex(ValueError, "row alignment"):
                check(rows, rtl, False, image)
            for item in rows:
                if item["probe"] in CELLS:
                    item["box"][1] = 30
            with self.assertRaisesRegex(ValueError, "overlap"):
                check(rows, rtl, False, image)

    def setUp(self):
        tmp = tempfile.TemporaryDirectory(dir=os.environ.get("TMPDIR", "/var/tmp"))
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        env = patch.dict(os.environ, {k:v for k,v in os.environ.items()
                                      if not k.startswith("HICS_VISUAL_")}, clear=True)
        env.start()
        self.addCleanup(env.stop)
        self.candidate = self.root/"candidate"
        self.ref = self.root/"visual-baselines/product-ru"
        self.file = Path("ACL/one.png")
        self.paint(self.candidate, "black")

    def paint(self, folder, colour):
        (folder/self.file.parent).mkdir(parents=True, exist_ok=True)
        size = {"list": (1100,545), "copy": (708,306)}.get(self.file.parent.name, (64,64))
        Image.new("RGB",size,colour).save(folder/self.file)

    def check_case(self, selected=None, **kw):
        self.out = Path(tempfile.mkdtemp(dir=self.root))
        with redirect_stdout(io.StringIO()):
            return decide("product-ru",self.candidate,self.out,selected=selected,root=self.root,**kw)

    def sign(self):
        key = self.root/"test-only"
        self.paint(self.ref, "black")
        path = self.ref/"manifest.json"
        path.write_bytes(manifest(self.ref))
        subprocess.run(["ssh-keygen","-q","-t","ed25519","-N","","-f",key],check=True)
        subprocess.run(["ssh-keygen","-Y","sign","-n","hics-visual-v1","-f",key,path],
                       check=True,capture_output=True)
        os.environ["HICS_VISUAL_SIGNERS"]="visual-reviewer "+key.with_suffix(".pub").read_text()

    def test_rtl_review_is_locale_bound_and_compares_both_scenes(self):
        from direction import approved_comparison
        def compare(locale, color, selected):
            folder = Path(tempfile.mkdtemp(dir=self.root))
            for scene in ("list","copy"):
                Image.new("RGB",(1100,760),color).save(folder/f"rtl-{scene}.png")
            with redirect_stdout(io.StringIO()):
                return approved_comparison(folder, locale, root=self.root, selected=selected)
        self.assertEqual(compare("ru","black","development")["reference"],"UNREVIEWED")
        os.environ["HICS_VISUAL_STABLE"] = "rtl-ru,rtl-en"
        with self.assertRaisesRegex(ValueError, "signed references"):
            compare("ru","black","release")
        self.ref = self.root/"visual-baselines/rtl-ru"
        self.file = Path("list/frame.png")
        self.paint(self.ref, "black")
        self.file = Path("copy/frame.png")
        self.sign()
        self.assertEqual(compare("ru","black","release")["reference"],"MATCH")
        with self.assertRaisesRegex(ValueError,"signed references"):
            compare("en","black","release")
        self.assertEqual(compare("ru","white","development")["changes"],
                         ["copy/frame.png","list/frame.png"])
        with self.assertRaisesRegex(ValueError,"stable frame differs"):
            compare("ru","white","release")

    def test_default_and_unsigned(self):
        self.assertEqual(mode(),"development")
        for _ in range(2):
            r=self.check_case(differences=["ACL/one.png"])
            self.assertEqual((r["status"],r["reference"],r["review"]),("PASS","UNREVIEWED","not-required"))
            self.assertFalse((self.out/"review-request.json").exists())
            self.paint(self.ref,"white")

    def test_unknown_or_locked(self):
        with self.assertRaises(ValueError):
            mode("relese")
        os.environ.update(HICS_VISUAL_MODE="Release",HICS_VISUAL_LOCK="release")
        self.assertEqual(mode(),"release")
        with self.assertRaises(ValueError):
            mode("development")

    def test_real_failures_always_block(self):
        os.environ["HICS_VISUAL_STABLE"]="components"
        for stage in ("development","review","release"):
            with self.subTest(stage=stage):
                r=self.check_case(stage,errors=["outside popup"])
                self.assertIn("outside popup",r["blockers"])
                self.assertEqual(r["status"],"FAIL")

    def test_review_binds_pixels_and_base(self):
        def review(revision="first"):
            return self.check_case("review",differences=["ACL/one.png"],previous=revision)
        self.assertEqual(review()["review"],"required")
        note=json.loads((self.out/"review-request.json").read_text())
        record=self.root/"docs/implementation/visual-reviews/product-ru.json"
        record.parent.mkdir(parents=True)
        record.write_text(json.dumps(note))
        self.assertEqual(review()["status"],"FAIL")
        note.update(decision="accept",reason="Reflow on narrow screens",inspection="Checked both tab edges",
                    evidence="run-42/ACL/one.png")
        record.write_text(json.dumps(note))
        self.assertEqual(review()["status"],"PASS")
        self.assertEqual(review("second")["status"],"PASS")
        self.paint(self.candidate,"white")
        self.assertEqual(review()["status"],"FAIL")

    def test_review_first_capture_and_no_change(self):
        first = self.check_case("review")
        warm = self.check_case("review",previous="commit")
        self.assertEqual(first["review"],"required")
        self.assertEqual(warm["review"],"required")
        self.assertEqual(first["status"],warm["status"])
        first_note=json.loads((self.out/"review-request.json").read_text())
        warm_note=json.loads((self.out/"review-request.json").read_text())
        self.assertEqual(first_note["fingerprint"], warm_note["fingerprint"])
        self.assertEqual(first_note["targets"], warm_note["targets"])

    def test_signed_cold_warm_cache_independent(self):
        self.sign()
        cold = self.check_case("review", previous=None)
        warm = self.check_case("review", previous="commit", differences=["ACL/one.png"])
        self.assertEqual((cold["status"],cold["review"],cold["changes"]),
                         (warm["status"],warm["review"],warm["changes"]))
        self.assertEqual(cold["changes"], [])

    def test_release_scope(self):
        for invalid in ("","bad","components/../","product-en/"):
            os.environ["HICS_VISUAL_STABLE"]=invalid
            with self.assertRaises(ValueError):
                stable()
        os.environ["HICS_VISUAL_STABLE"]="components"
        self.assertEqual(self.check_case("release")["status"],"PASS")
        os.environ["HICS_VISUAL_STABLE"]="product-ru/ACL"
        self.assertEqual(self.check_case("release")["status"],"FAIL")
        self.sign()
        self.assertEqual(self.check_case("release")["status"],"PASS")
        self.paint(self.candidate,"white")
        self.assertEqual(self.check_case()["status"],"PASS")
        self.assertEqual(self.check_case("review")["status"],"FAIL")
        self.assertEqual(self.check_case("release")["status"],"FAIL")
        os.environ["HICS_VISUAL_STABLE"]="product-ru/NOT_CAPTURED"
        self.assertEqual(self.check_case("release")["status"],"FAIL")

    def test_signed_tampering_is_not_a_pixel_diff(self):
        self.sign()
        self.paint(self.ref,"red")
        with self.assertRaisesRegex(ValueError,"signed contents"):
            self.check_case()


if __name__=="__main__":
    result = unittest.main(exit=False)
    if result.result.wasSuccessful():
        print("PASS visual-policy cold/warm review verdicts")
    raise SystemExit(0 if result.result.wasSuccessful() else 1)
