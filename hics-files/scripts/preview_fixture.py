"""Independent original and TMS colors for Quick View acceptance."""
from PIL import Image as FixtureImage


def make_image(private, environment):
    preview_image = private / "preview-image.jpg"
    oversized = environment.get("HICS_FM_SMOKE_OVERSIZED") == "1"
    restricted = environment.get("HICS_FM_SMOKE_RESTRICTED") == "1"
    if oversized:
        # Valid 200 MP monochrome PNG, generated one bit per pixel.
        preview_image = private / "large.png"
        FixtureImage.new("1", (20000, 10000), 0).save(preview_image)
    else:
        FixtureImage.new("RGB",(4000,3000),"red").save(preview_image)
    if restricted:
        config = private / "config/hics-fm/config.toml"
        config.parent.mkdir(parents=True, exist_ok=True)
        config.write_text("version = 1\n[thumbs]\npreview_max_pixels = 10000000\n")
    if oversized or restricted:
        import hashlib
        from PIL.PngImagePlugin import PngInfo
        uri = preview_image.as_uri()
        cached = private / "cache/thumbnails/large" / (hashlib.md5(uri.encode()).hexdigest()+".png")
        cached.parent.mkdir(parents=True,exist_ok=True)
        fields = PngInfo()
        fields.add_text("Thumb::URI",uri)
        fields.add_text("Thumb::MTime",str(int(preview_image.stat().st_mtime)))
        fields.add_text("Thumb::Size",str(preview_image.stat().st_size))
        fields.add_text("Software","External test producer")
        FixtureImage.new("RGB",(128,64),"lime").save(cached,pnginfo=fields)
        cached.chmod(0o600)
    return preview_image


def verify_enlarged(output):
    with FixtureImage.open(str(output) + ".preview-image.jpg") as frame:
        colors = frame.convert("RGB").getcolors(frame.width * frame.height)
        green = sum(n for n, (r, g, b) in colors if r < 35 and g > 220 and b < 35)
        if green <= 2 * 128 * 64:
            raise SystemExit(f"Expected enlarged TMS thumbnail, found {green} green pixels")
        print(f"PASS enlarged TMS thumbnail, {green} green pixels")
