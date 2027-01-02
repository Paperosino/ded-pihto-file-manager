import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

from PIL import Image
from perceptual import delta
from catalog import manifest, verify, evaluate
from hierarchy import problems, geometry
from motion import violations


class Extended(unittest.TestCase):
    def test_perception(self):
        self.assertAlmostEqual(float(delta([0]*3,[255]*3)),100,places=3)
        self.assertAlmostEqual(float(delta([255,0,0],[255,0,0])),0)
        self.assertGreater(float(delta([0]*3,[8]*3)),3)

    def test_m3(self):
        for bad in ("spacing: 17","font.pixelSize: 9","radius: 3","padding: -5"):
            with self.subTest(bad=bad):
                self.assertTrue(list(problems("Item { "+bad+" }")))
        self.assertFalse(list(problems('Text { text: "radius: 7"; padding: 12 }')))
        self.assertTrue(geometry(dict(part="ToolbarButton.qml",opacity=1,button=True,
                                     visible=[0,0,25,26],height=26)))

    def test_motion(self):
        frames=[dict(radius=12-i,light=90,x=20,layer=.08) for i in range(5)]
        self.assertEqual(violations(frames,12,8,False),[])
        for prop,val in (("x",100),("light",230),("radius",0),("layer",.7)):
            altered=frames.copy()
            altered[2]=frames[2]|{prop:val}
            self.assertTrue(violations(altered,12,8,False),prop)
        self.assertTrue(violations(frames,12,8,True))

    def test_approval(self):
        with tempfile.TemporaryDirectory(dir=os.environ.get("TMPDIR","/var/tmp")) as tmp:
            root=Path(tmp)
            key=root/"ephemeral"
            ref=root/"ref"
            new=root/"candidate"
            ref.mkdir()
            new.mkdir()
            for folder in (ref,new):
                Image.new("RGB",(80,80),"black").save(folder/"sample.png")
            data=ref/"manifest.json"
            data.write_bytes(manifest(ref))
            subprocess.run(["ssh-keygen","-q","-t","ed25519","-N","","-f",key],check=True)
            subprocess.run(["ssh-keygen","-Y","sign","-n","hics-visual-v1","-f",key,data],check=True)
            with patch.dict(os.environ,HICS_VISUAL_SIGNERS=""):
                with self.assertRaises(ValueError):
                    verify(ref)
            with patch.dict(os.environ,HICS_VISUAL_SIGNERS="visual-reviewer "+key.with_suffix(".pub").read_text()):
                verify(ref)
                self.assertFalse(evaluate(ref,new,root/"same"))
                Image.new("RGB",(80,80),(8,8,8)).save(new/"sample.png")
                self.assertEqual(evaluate(ref,new,root/"changed"),["sample.png"])
                (ref/"sample.png").write_bytes((new/"sample.png").read_bytes())
                with self.assertRaises(ValueError):
                    verify(ref)
                data.write_bytes(manifest(ref))
                with self.assertRaises(subprocess.CalledProcessError):
                    verify(ref)


if __name__=="__main__":
    unittest.main()
