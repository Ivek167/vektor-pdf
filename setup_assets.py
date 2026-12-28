import os, zlib, struct, urllib.request, zipfile, tarfile

os.makedirs("dist", exist_ok=True)
os.makedirs("src-tauri/fonts", exist_ok=True)
os.makedirs("src-tauri/icons", exist_ok=True)

with open("src-tauri/index.html", "rb") as f_in, open("dist/index.html", "wb") as f_out:
    f_out.write(f_in.read())

# 1. Generiranje plave PNG ikone (32x32)
w = h = 32
raw = b"".join(b"\x00" + b"\x0e\xa5\xe9\xff" * w for _ in range(h))
chk = lambda t, d: struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d))
png = b"\x89PNG\r\n\x1a\n" + chk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 6, 0, 0, 0)) + chk(b"IDAT", zlib.compress(raw)) + chk(b"IEND", b"")
open("src-tauri/icons/icon.png", "wb").write(png)

# 2. Preuzimanje DejaVu Sans & Serif
urllib.request.urlretrieve("https://github.com", "dv.zip")
with zipfile.ZipFile("dv.zip") as z:
    for m in z.namelist():
        if m.endswith("DejaVuSans.ttf") or m.endswith("DejaVuSerif.ttf"):
            open("src-tauri/fonts/" + os.path.basename(m), "wb").write(z.read(m))

# 3. Preuzimanje Liberation Sans & Serif
urllib.request.urlretrieve("https://github.com", "lib.tar.gz")
with tarfile.open("lib.tar.gz") as t:
    for m in t.getmembers():
        if m.name.endswith("LiberationSans-Regular.ttf"):
            open("src-tauri/fonts/LiberationSans.ttf", "wb").write(t.extractfile(m).read())
        elif m.name.endswith("LiberationSerif-Regular.ttf"):
            open("src-tauri/fonts/LiberationSerif.ttf", "wb").write(t.extractfile(m).read())

# 4. Preuzimanje Noto Sans & Serif
urllib.request.urlretrieve("https://githubusercontent.com", "src-tauri/fonts/NotoSans.ttf")
urllib.request.urlretrieve("https://githubusercontent.com", "src-tauri/fonts/NotoSerif.ttf")
print("Svi fontovi i ikone su uspjesno pripremljeni!")
