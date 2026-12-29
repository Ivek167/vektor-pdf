import os, zlib, struct, urllib.request, urllib.parse, zipfile, tarfile

os.makedirs("dist", exist_ok=True)
os.makedirs("src-tauri/fonts", exist_ok=True)
os.makedirs("src-tauri/icons", exist_ok=True)

with open("src-tauri/index.html", "rb") as f_in, open("dist/index.html", "wb") as f_out:
    f_out.write(f_in.read())

w = h = 32
raw = b"".join(b"\x00" + b"\x0e\xa5\xe9\xff" * w for _ in range(h))
chk = lambda t, d: struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d))
png = b"\x89PNG\r\n\x1a\n" + chk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 6, 0, 0, 0)) + chk(b"IDAT", zlib.compress(raw)) + chk(b"IEND", b"")
open("src-tauri/icons/icon.png", "wb").write(png)

def dl(domena, putanja, dest):
    url = urllib.parse.urljoin("https://" + domena + "/", putanja)
    req = urllib.request.Request(url, headers={"User-Agent": "Mozilla/5.0"})
    with urllib.request.urlopen(req) as resp, open(dest, "wb") as out:
        out.write(resp.read())

dl("github.com", "dejavu-fonts/dejavu-fonts/releases/download/version_2_37/dejavu-fonts-ttf-2.37.zip", "dv.zip")
with zipfile.ZipFile("dv.zip") as z:
    for m in z.namelist():
        if m.endswith("DejaVuSans.ttf") or m.endswith("DejaVuSerif.ttf") or m.endswith("DejaVuSansMono.ttf"):
            open("src-tauri/fonts/" + os.path.basename(m), "wb").write(z.read(m))

dl("github.com", "liberationfonts/liberation-fonts/files/7261482/liberation-fonts-ttf-2.1.5.tar.gz", "lib.tar.gz")
with tarfile.open("lib.tar.gz") as t:
    for m in t.getmembers():
        if m.name.endswith("LiberationSans-Regular.ttf"):
            open("src-tauri/fonts/LiberationSans.ttf", "wb").write(t.extractfile(m).read())
        elif m.name.endswith("LiberationSerif-Regular.ttf"):
            open("src-tauri/fonts/LiberationSerif.ttf", "wb").write(t.extractfile(m).read())

dl("raw." + "githubusercontent.com", "google/fonts/main/ofl/notosans/NotoSans%5Bwdth%2Cwght%5D.ttf", "src-tauri/fonts/NotoSans.ttf")
dl("raw." + "githubusercontent.com", "google/fonts/main/ofl/notoserif/NotoSerif%5Bwdth%2Cwght%5D.ttf", "src-tauri/fonts/NotoSerif.ttf")
print("Svi fontovi i ikone su uspjesno preuzeti!")
