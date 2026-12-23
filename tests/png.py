"""Reads with zlib the images that a program writes, in memory and as a binary."""
import os, random, struct, subprocess, sys, tempfile, zlib
LUME = "../target/release/lume"
tmp = tempfile.TemporaryDirectory(prefix="lume-png-")
def path(name): return os.path.join(tmp.name, name)
def read(name):
    with open(path(name), "rb") as f:
        data = f.read()
    assert data[:8] == b"\x89PNG\r\n\x1a\n"
    chunks, i = {}, 8
    while i < len(data):
        size, kind = struct.unpack(">I4s", data[i:i + 8])
        body = data[i + 8:i + 8 + size]
        assert struct.unpack(">I", data[i + 8 + size:i + 12 + size])[0] == zlib.crc32(kind + body), kind
        chunks[kind] = body
        i += 12 + size
    assert list(chunks) == [b"IHDR", b"IDAT", b"IEND"]
    width, height, *kind = struct.unpack(">IIBBBBB", chunks[b"IHDR"])
    assert kind == [8, 2, 0, 0, 0]
    raw, above, pixels = zlib.decompress(chunks[b"IDAT"]), bytes(width * 3), []
    assert len(raw) == height * (width * 3 + 1)
    for y in range(height):
        row = raw[y * (width * 3 + 1):(y + 1) * (width * 3 + 1)]
        assert row[0] == 2
        above = bytes((a + b) % 256 for a, b in zip(row[1:], above))
        pixels += [int.from_bytes(above[x:x + 3], "big") for x in range(0, len(above), 3)]
    return width, pixels, len(data)
random.seed(40)
images = {"one": (1, [0xfffefd]), "noise": (97, [random.randrange(1 << 24) for _ in range(97 * 61)])}
# Runs and repeats of every length and distance.
mixed = []
while len(mixed) < 300 * 400:
    if mixed and random.random() < 0.5:
        start = max(0, len(mixed) - random.choice([1, 2, 7, 90, 1000, 9000, 14000]))
        mixed += mixed[start:start + random.randrange(1, 400)]
    else:
        mixed += [random.randrange(1 << 24)] * random.choice([1, 1, 2, 3, 50, 200])
images["mixed"] = (300, mixed[:300 * 400])
for name, (width, pixels) in images.items():
    with open(path(name + ".txt"), "w") as f:
        f.write(f"{width} " + " ".join(map(str, pixels)))
with open(path("p.lume"), "w") as f:
    f.write("""
import png
["one", "noise", "mixed"].each do |name|
  numbers = File.read("#{name}.txt").split(" ").map { |n| n.to_i || 0 }
  png.write("#{name}.png", numbers[0], numbers[1..-1])
end
png.write("flat.png", 1080, (0...1080 * 1080).map { |i| if i % 1080 < 100 then png.rgb(255, 0, 0) else png.rgb(26, 26, 46) end })
[{0, [1]}, {2, [1, 2, 3]}, {2, []}, {1, [-1]}, {1, [16777216]}].each do |bad|
  begin
    png.write("bad.png", bad[0], bad[1])
  rescue => e
    puts e
  end
end
puts File.exists?("bad.png")
""")
lume = os.path.abspath(LUME)
subprocess.run([lume, "build", "p.lume", "-o", "p"], cwd=tmp.name, check=True)
for command in [[lume, "run", "p.lume"], ["./p"]]:
    out = subprocess.run(command, cwd=tmp.name, check=True, capture_output=True, text=True).stdout
    want = """the width of an image has to be more than 0
3 pixels do not make rows of 2
0 pixels do not make rows of 2
-1 is not a color: they go from 0 to 16777215
16777216 is not a color: they go from 0 to 16777215
false
"""
    if out != want:
        sys.exit(f"errors: {out}")
    for name, (width, pixels) in images.items():
        if read(name + ".png")[:2] != (width, pixels):
            sys.exit(f"{name} is not the same image")
        os.remove(path(name + ".png"))
    width, pixels, size = read("flat.png")
    if (width, set(pixels[:100]), set(pixels[100:1080]), len(pixels)) != (1080, {0xff0000}, {0x1a1a2e}, 1080 * 1080) or size > 40_000:
        sys.exit(f"flat: {width} {len(pixels)} in {size} bytes")
