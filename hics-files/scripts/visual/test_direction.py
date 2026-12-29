"""Negative controls use generated fixtures only, never modify accepted images."""
from contextlib import redirect_stdout
from functools import partial
from io import StringIO
import json
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

from PIL import Image, ImageDraw

import direction
import freshness
import nightly_replay
from test_nightly import receipt


class Checks(unittest.TestCase):
    def test_series_builds_once_without_reusing_frames(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root/"app").write_bytes(b"fixture")
            jobs = [(root/locale, locale) for locale in ("ru", "en", "ar")]
            with (patch.object(direction, "sources", return_value={}),
                  patch.object(direction.subprocess, "run") as build,
                  patch.object(direction, "_capture") as capture):
                direction.capture_series(root/"app", jobs)
            build.assert_called_once()
            plugin = build.call_args.args[0][-1]
            self.assertEqual([call.args for call in capture.call_args_list],
                             [(root/"app", out, locale, plugin, {}, direction.sha(root/"app"))
                              for out, locale in jobs])
            self.assertFalse(plugin.exists())

    def setUp(self):
        self.rows = []
        self.image = Image.new("RGB",(600,400),"white")
        def add(key,x,y,w=50,h=44,**extra):
            self.rows.append(dict(probe=key,box=[x,y,w,h],visible=[x,y,w,h],opacity=1,**extra))
        for index,(head,cell) in enumerate(zip(direction.HEADERS,direction.CELLS)):
            x=350-index*100
            add(head,x,0)
            for y in (50,100,150):
                add(cell,x,y)
        for key,x in (("placesButton",500),("copyPause",100),("copyCancel",10)):
            add(key,x,300,role=43,named=True)
        for key,y,w in (("copyBatchFill",210,50),("copyFileFill",250,200)):
            add(key,450-w,y,w,4,track=[50,y,400,4])
            ImageDraw.Draw(self.image).rectangle((450-w,y,449,y+3),fill="black")
        direction.check(self.rows, True, True, self.image)

    def test_direction_evidence(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "manifest.json"
            path.write_text('{"files":{"rtl-list.png":"a","rtl-list.png":"b"}}')
            with self.assertRaisesRegex(ValueError, "duplicate"):
                direction.read_evidence(path)
            path.write_text('{"files":{}}')
            link = path.with_name("link")
            link.symlink_to(path)
            with self.assertRaisesRegex(ValueError, "invalid evidence"):
                direction.read_evidence(link)

    def test_control_and_reversed_columns(self):
        def mirror(box):
            x, y, w, h = box
            return [self.image.width - x - w, y, w, h]

        rows = [r | dict(box=mirror(r["box"]), visible=mirror(r["visible"]))
                for r in self.rows if r["probe"] in (*direction.HEADERS, *direction.CELLS, "placesButton")]
        direction.check(rows, False, False, self.image)
        with self.assertRaisesRegex(ValueError, "column order"):
            direction.check(rows, True, False, self.image)
        for box in ([200, 30, 50, 44], [200, 0, 50, -1], [200, 0, 50, float("nan")]):
            changed = [r | dict(box=box) if r["probe"] == "headerNameSlot" else r for r in rows]
            with self.subTest(box=box), self.assertRaises(ValueError):
                direction.check(changed, False, False, self.image)

    def test_series_rechecks_all_locales_and_does_not_trust_old_policy(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            binary = root / "app"
            binary.write_bytes(b"fixture")
            for locale in ("ru", "en", "ar"):
                folder = root / locale
                (folder / "rtl-review").mkdir(parents=True)
                (folder / "rtl-review/policy.json").write_text('{"reference":"MATCH"}')
                (folder / "manifest.json").touch()
                for side in ("ltr", "rtl"):
                    for scene in ("list", "copy"):
                        for ext in ("json", "png"):
                            (folder / f"{side}-{scene}.{ext}").touch()
                    if locale == "ar":
                        (folder / (side + ".locale")).touch()

            with (patch("builtins.print"), patch.object(direction, "sources", return_value={}),
                  patch.object(direction, "verify") as geometry,
                  patch.object(direction, "approved_comparison") as compare):
                compare.return_value = {"reference": "MATCH"}
                direction.verify_approved_series(root, binary)
                self.assertEqual([c.args[2] for c in geometry.call_args_list], ["ru", "en", "ar"])
                self.assertEqual([c.args[1] for c in compare.call_args_list], ["ru", "en", "ar"])
                for c in compare.call_args_list:
                    self.assertEqual(c.kwargs, {"selected": "release"})
                    self.assertFalse(c.args[0].exists())
                for verdict in ("DIFF", "UNREVIEWED"):
                    compare.return_value = {"reference": verdict}
                    with self.assertRaisesRegex(ValueError, "approved RTL"):
                        direction.verify_approved_series(root, binary)
                compare.return_value = {"reference": "MATCH"}
                (root/"ar/rtl.locale").unlink()
                with self.assertRaisesRegex(ValueError, "ar/rtl.locale"):
                    direction.verify_approved_series(root, binary)

    def test_replay_checkout(self):
        revision = "a"*40
        with tempfile.TemporaryDirectory() as tmp:
            output = Path(tmp)/"out"
            argv = [revision, str(output), "1", "2", "3", "4"]
            for replies, message in [(["b"*40], "checkout"), ([revision, b" M scripts/visual/policy.py"], "modified")]:
                with patch("subprocess.check_output", side_effect=replies), \
                        self.assertRaisesRegex(ValueError, message):
                    nightly_replay.main(argv)
                self.assertFalse(output.exists())

    def test_nightly_replay(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            guest = root / "input"
            guest.mkdir()
            for side in ("ltr", "rtl"):
                (guest / (side+".locale")).write_text(direction.arabic_marker(side)+"\n")
                for scene in ("list", "copy"):
                    rows = []
                    for row in self.rows:
                        if scene == "list" and row["probe"].startswith("copy"):
                            continue
                        item = dict(row)
                        for key in ("box", "visible", "track"):
                            if key in row:
                                x,y,w,h = row[key]
                                item[key] = [x+500 if side == "rtl" else 600-x-w,y,w,h]
                        rows.append(item)
                    image = Image.new("RGB",(1100,760),"white")
                    if side == "rtl":
                        image.paste(self.image,(500,0))
                    else:
                        image.paste(self.image.transpose(Image.Transpose.FLIP_LEFT_RIGHT))
                    image.save(guest / f"{side}-{scene}.png")
                    (guest / f"{side}-{scene}.json").write_text(json.dumps(rows))
            launcher = nightly_replay.SCRIPTS / "nightly_launch.py"
            manifest = dict(binary=direction.sha(launcher), locale="ar", qml={"test":"fixture"},
                            files={p.name:direction.sha(p) for p in guest.iterdir()})
            (guest / "manifest.json").write_text(json.dumps(manifest))
            (guest / "rtl-review").mkdir()
            (guest / "rtl-review/policy.json").write_text(json.dumps(
                dict(suite="rtl-ar", status="PASS", blockers=[], reference="MATCH")))
            evidence = nightly_replay.nightly_rtl.collect(guest, launcher)
            # The guest claims MATCH. Exercise the real policy with no local library.
            output = root / "output"
            revision = "a"*40
            argv = ["--github-context", "--require-match", revision, str(output)]
            compare = partial(direction.approved_comparison, root=root, selected="development")

            def guest_result(number):
                result = receipt(number)
                if number in (5, 12):
                    result["rtl"] = evidence
                return result

            # verify_direction.py runs this suite before the real capture. Keep its
            # one-per-locale acceptance markers exclusive to the application.
            with redirect_stdout(StringIO()), \
                    patch.object(direction, "sources", return_value=manifest["qml"]), \
                    patch.object(direction, "approved_comparison", compare), \
                    patch("subprocess.check_output", side_effect=[revision, b""]), \
                    patch.dict(os.environ, GITHUB_SHA=revision, GITHUB_RUN_ID="42", GITHUB_RUN_ATTEMPT="1",
                               HICS_VISUAL_LOCK="", GITHUB_STEP_SUMMARY=""):
                for agent in range(1, 5):
                    xml = root/f"compatibility-1-{agent}"/f"nightly-42-1-{agent}.xml"
                    xml.parent.mkdir()
                    with patch.dict(os.environ, RUNNER_NAME=f"fixture-{agent}"):
                        self.assertEqual(nightly_replay.nightly.execute(agent, xml, guest_result), 0)
                    argv.append(str(xml))
                with self.assertRaisesRegex(ValueError, "trusted Arabic match"):
                    nightly_replay.main(argv)
                for guest_id in ("05", "12"):
                    policy = json.loads((output/f"guest-{guest_id}/rtl-review/policy.json").read_text())
                    self.assertEqual((policy["suite"], policy["reference"]), ("rtl-ar", "UNREVIEWED"))
                evidence["manifest"]["binary"] = "0"*64
                with self.assertRaisesRegex(ValueError, "stale"):
                    nightly_replay.replay(evidence, root / "stale")

    def test_bad_geometry(self):
        for key,change in (("fileModified",dict(box=[350,0,50,44])),
                           ("headerSizeSlot",dict(box=[351,0,50,44])),
                           ("placesButton",dict(named=False)),("copyCancel",dict(role=0)),
                           ("copyPause",dict(visible=[0,0,43,44])),
                           ("copyBatchFill",dict(box=[50,210,50,4]))):
            with self.subTest(key=key),self.assertRaises(ValueError):
                direction.check([r | change if r["probe"]==key else r for r in self.rows],
                                True,True,self.image)

    def test_bad_pixels(self):
        for y in (210,250):
            bad = self.image.copy()
            ImageDraw.Draw(bad).rectangle((50,y,450,y+3),fill="white")
            with self.assertRaises(ValueError):
                direction.check(self.rows,True,True,bad)

    def test_freshness(self):
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp)
            frames=root/"VIEWS/frames"
            frames.mkdir(parents=True)
            binary=root/"app"
            binary.write_bytes(b"fixture")
            manifest=dict(qml={"Q.qml":"one"},binary=direction.sha(binary),locale="ru",cases={"VIEWS":0})
            (root/"run.json").write_text(json.dumps(manifest))
            png=frames/"10-1.png"
            self.image.save(png)
            with patch.object(freshness,"sources",return_value=manifest["qml"]):
                old=freshness.record(root,binary,"ru")
                self.image.transpose(Image.Transpose.FLIP_LEFT_RIGHT).save(png)
                self.assertNotEqual(old,freshness.record(root,binary,"ru"))
                png.unlink()
                with self.assertRaises(ValueError):
                    freshness.record(root,binary,"ru")
                self.image.save(png)
            with patch.object(freshness,"sources",return_value={"Q.qml":"two"}):
                with self.assertRaises(ValueError):
                    freshness.record(root,binary,"ru")


if __name__ == "__main__":
    unittest.main()
