"""What the package `zlib` writes is read by Python, and the other way round."""
import gzip, os, random, subprocess, sys, tempfile, zlib
LUME = os.path.abspath("../target/release/lume")
tmp = tempfile.TemporaryDirectory(prefix="lume-zlib-")
os.chdir(tmp.name)
random.seed(70)
def raw(data, level):
    c = zlib.compressobj(level, zlib.DEFLATED, -15)
    return c.compress(data) + c.flush()
words = [bytes(random.choice(b"abcdefghij \n") for _ in range(random.randrange(1, 9))) for _ in range(500)]
files = {"empty": b"", "one": b"a", "zeros": bytes(300_000), "noise": random.randbytes(200_000),
         "words": b"".join(random.choice(words) for _ in range(200_000)), "itself": open(LUME, "rb").read()[:3_000_000]}
with open("z.lume", "w") as f:
    f.write('''import zlib
arguments.each do |name|
  data = File.read_bytes(name)
  File.write_bytes("#{name}.zlib", zlib.compress(data))
  File.write_bytes("#{name}.gz", zlib.gzip(data))
  File.write_bytes("#{name}.raw", zlib.deflate(data))
  puts "#{name} #{zlib.crc32(data)}"
  (0..9).each do |level|
    raise "#{name} #{level}" if zlib.inflate(File.read_bytes("#{name}.raw.#{level}")) != data
    raise "#{name} #{level}" if zlib.gunzip(File.read_bytes("#{name}.gz.#{level}")) != data
    raise "#{name} #{level}" if zlib.decompress(File.read_bytes("#{name}.zlib.#{level}")) != data
  end
end
begin
  zlib.decompress(zlib.compress("a".bytes * 1), max: 0)
rescue => e
  puts e
end
begin
  zlib.gunzip("nothing".bytes)
rescue => e
  puts e
end
'''.replace('"a".bytes * 1', '"a".bytes'))
for name, data in files.items():
    open(name, "wb").write(data)
    for level in range(10):
        open(f"{name}.raw.{level}", "wb").write(raw(data, level))
        open(f"{name}.zlib.{level}", "wb").write(zlib.compress(data, level))
        with gzip.GzipFile(f"{name}.gz.{level}", "wb", level) as f:
            f.write(data)
r = subprocess.run([LUME, "run", "z.lume", *files], capture_output=True, text=True, timeout=60)
want = "".join(f"{n} {zlib.crc32(d)}\n" for n, d in files.items()) + "it is larger than the maximum\nthis data is broken or not compressed\n"
bad = r.stdout + r.stderr != want
if bad:
    print("expected", want, "found", r.stdout + r.stderr, sep="\n")
else:
    for name, data in files.items():
        read = lambda end: open(name + end, "rb").read()
        assert zlib.decompress(read(".zlib")) == data and gzip.decompress(read(".gz")) == data and zlib.decompress(read(".raw"), -15) == data, name
        small, other = len(read(".raw")), len(raw(data, 6))
        assert small <= other * 1.1 + 20, f"{name}: {small} and zlib {other}"
        if "-v" in sys.argv:
            print(name, len(data), small, other)
sys.exit(bad)
