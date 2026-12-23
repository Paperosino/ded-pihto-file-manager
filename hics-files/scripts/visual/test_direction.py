"""Negative controls use generated fixtures only, never modify accepted images."""
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

from PIL import Image, ImageDraw

import direction
import freshness


class Checks(unittest.TestCase):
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
