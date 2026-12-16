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
    raw = b"".join(b"\x00" + bytes(LIME) * SIZE for _ in range(SIZE))
    png = (b"\x89PNG\r\n\x1a\n"
           + chunk(b"IHDR", struct.pack(">IIBBBBB", SIZE, SIZE, 8, 2, 0, 0, 0))
           + chunk(b"IDAT", zlib.compress(raw))
           + chunk(b"IEND", b""))
    os.makedirs(os.path.dirname(OUT), exist_ok=True)
    open(OUT, "wb").write(png)

print("wrote", os.path.normpath(OUT))
