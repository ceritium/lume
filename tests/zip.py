"""The package `zip` with files of Python and of the program `unzip`, and back."""
import os, shutil, subprocess, sys, tempfile, zipfile
root = os.path.abspath("..")
lume = root + "/target/release/lume"
tmp = tempfile.TemporaryDirectory(prefix="lume-zip-")
os.chdir(tmp.name)
os.makedirs("src")
with open("lume.toml", "w") as f:
    f.write(f'[package]\nname = "app"\nversion = "0.1.0"\n\n[dependencies]\nzip = {{ path = "{root}/packages/zip" }}\n')
with open("src/main.lume", "w") as f:
    f.write('''import zip
z = zip.open("python.zip")
z.extract("out")
puts z.items.map { |i| "#{i.name} #{i.size} #{i.time.iso}" }.join("\\n")
zip.save("lume.zip", z.items.map { |i| zip.Entry.new(i.name, z.content(i), i.time) })
begin
  zip.open("locked.zip").extract("locked")
rescue => e
  puts e
end
''')
files = {"readme.txt": b"hello\n" * 1000, "a/b/ñandú.bin": bytes(range(256)) * 40, "a/empty": b"", "folder/": b"", "stored": b"abc"}
when = (2026, 12, 24, 10, 30, 8)
with zipfile.ZipFile("python.zip", "w") as z:
    for name, data in files.items():
        z.writestr(zipfile.ZipInfo(name, when), data, zipfile.ZIP_STORED if name == "stored" else zipfile.ZIP_DEFLATED)
    z.comment = b"a comment " * 50
data = bytearray(open("python.zip", "rb").read())
at = data.index(b"PK\x01\x02")
data[at + 8] |= 1
open("locked.zip", "wb").write(data)
r = subprocess.run([lume, "run"], capture_output=True, text=True, timeout=60)
want = "".join(f"{n} {len(d)} 2026-12-24T10:30:08Z\n" for n, d in files.items()) + "readme.txt has a password\n"
if r.stdout + r.stderr != want:
    sys.exit(f"expected\n{want}\nfound\n{r.stdout + r.stderr}")
for name, data in files.items():
    if name.endswith("/"):
        assert os.path.isdir("out/" + name)
    else:
        assert open("out/" + name, "rb").read() == data, name
with zipfile.ZipFile("lume.zip") as z:
    assert z.testzip() is None
    assert {i.filename: z.read(i) for i in z.infolist()} == files
    assert all(i.date_time == when for i in z.infolist())
if shutil.which("unzip"):
    subprocess.run(["unzip", "-q", "lume.zip", "-d", "unzipped"], check=True)
    assert open("unzipped/readme.txt", "rb").read() == files["readme.txt"]
    assert os.stat("unzipped/readme.txt").st_mode & 0o777 == 0o644
