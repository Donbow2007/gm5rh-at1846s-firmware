"""Convert any image to the 160x128 start-up logo (little-endian RGB565).

  python3 tools/image_to_logo.py IMAGE OUT_PREFIX   -> OUT_PREFIX.rgb565, OUT_PREFIX_preview.png

The image is scaled to fit and centred on black (5:4 images fill the screen).
"""
import struct, sys
from PIL import Image

W, H = 160, 128
src, out = sys.argv[1], sys.argv[2]
img = Image.open(src).convert("RGB")
scale = min(W / img.width, H / img.height)
size = (max(1, round(img.width * scale)), max(1, round(img.height * scale)))
canvas = Image.new("RGB", (W, H))
canvas.paste(img.resize(size, Image.LANCZOS), ((W - size[0]) // 2, (H - size[1]) // 2))
raw = bytearray()
for y in range(H):
    for x in range(W):
        r, g, b = canvas.getpixel((x, y))
        raw += struct.pack("<H", (r >> 3) << 11 | (g >> 2) << 5 | b >> 3)
open(out + ".rgb565", "wb").write(raw)
# preview shows the RGB565 colour loss too
prev = Image.new("RGB", (W, H))
prev.putdata([(((v >> 11) & 31) << 3, ((v >> 5) & 63) << 2, (v & 31) << 3)
              for v in struct.unpack("<%dH" % (W * H), raw)])
prev.resize((W * 4, H * 4), Image.NEAREST).save(out + "_preview.png")
print("source", img.size, "->", size, "wrote", len(raw), "bytes")
