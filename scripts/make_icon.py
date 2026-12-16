#!/usr/bin/env python3
"""Generate app/src-tauri/icons/icon.png (lime rounded square, degree mark).
Run before `cargo tauri build`. Uses Pillow if available, else writes a
minimal valid PNG by hand."""
import os, struct, zlib

OUT = os.path.join(os.path.dirname(__file__), "..", "app", "src-tauri", "icons", "icon.png")
SIZE = 512
LIME = (200, 243, 29)
INK = (10, 10, 10)

try:
    from PIL import Image, ImageDraw
    img = Image.new("RGBA", (SIZE, SIZE), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    d.rounded_rectangle([16, 16, SIZE - 16, SIZE - 16], radius=110, fill=LIME)
    # degree ring
    d.ellipse([156, 120, 356, 320], outline=INK, width=44)
    d.ellipse([226, 368, 286, 428], fill=INK)
    os.makedirs(os.path.dirname(OUT), exist_ok=True)
    img.save(OUT)
    img.save(OUT.replace("icon.png", "icon.ico"), sizes=[(16,16),(32,32),(48,48),(64,64),(128,128),(256,256)])
except ImportError:
    # Fallback: solid lime PNG, hand-encoded
    def chunk(tag, data):
        c = struct.pack(">I", len(data)) + tag + data
        return c + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)
    def make_png(size):
        # RGBA (color type 6): Tauri's generate_context! rejects RGB icons
        # at compile time ("icon ... is not RGBA").
        raw = b"".join(b"\x00" + bytes(LIME + (255,)) * size for _ in range(size))
        return (b"\x89PNG\r\n\x1a\n"
                + chunk(b"IHDR", struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0))
                + chunk(b"IDAT", zlib.compress(raw))
                + chunk(b"IEND", b""))
    os.makedirs(os.path.dirname(OUT), exist_ok=True)
    open(OUT, "wb").write(make_png(SIZE))
    # Tauri validates every icon in tauri.conf.json at compile time, so
    # icon.ico must exist even without Pillow. An ICO can embed a PNG:
    # header (reserved, type=1, count=1) + one 16-byte entry + PNG data.
    # Entry width/height bytes are 0 for 256.
    png256 = make_png(256)
    ico = (struct.pack("<HHH", 0, 1, 1)
           + struct.pack("<BBBBHHII", 0, 0, 0, 0, 1, 32, len(png256), 22)
           + png256)
    open(OUT.replace("icon.png", "icon.ico"), "wb").write(ico)

print("wrote", os.path.normpath(OUT))
